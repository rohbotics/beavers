use super::*;
use std::{
    collections::BTreeSet,
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
};

type DuplicateKeys = BTreeSet<Vec<String>>;

struct ScoreRequest {
    revision: u64,
    config: ContestConfig,
    contacts: Vec<EffectiveContact>,
    report: SubmissionReport,
}

struct ScoreWorker {
    requests: Sender<ScoreRequest>,
    results: Receiver<(u64, Score)>,
}

impl ScoreWorker {
    fn start() -> std::io::Result<Self> {
        let (requests, work) = mpsc::channel::<ScoreRequest>();
        let (results, output) = mpsc::channel();
        std::thread::Builder::new()
            .name("logger-scoring".into())
            .spawn(move || {
                while let Ok(request) = work.recv() {
                    let score = contest::score(&request.config, &request.contacts, &request.report);
                    if results.send((request.revision, score)).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            requests,
            results: output,
        })
    }
}

#[derive(Default)]
pub(super) struct ScoreRefresh {
    revision: u64,
    published: u64,
    running: bool,
    worker: Option<ScoreWorker>,
    // A contact's old entries are masked until the full result catches up.
    changed: BTreeMap<ContactId, DuplicateKeys>,
}

impl DesktopSession {
    pub fn score_pending(&self) -> bool {
        self.scoring.revision != self.scoring.published
    }

    pub(super) fn worked_key(&self, key: &[String], editing: Option<ContactId>) -> bool {
        self.score.worked.get(key).is_some_and(|ids| {
            ids.iter()
                .any(|id| Some(*id) != editing && !self.scoring.changed.contains_key(id))
        }) || self
            .scoring
            .changed
            .iter()
            .any(|(id, keys)| Some(*id) != editing && keys.contains(key))
    }

    pub(super) fn refresh_after_contact(&mut self, contact: &EffectiveContact) {
        let Some(config) = &self.config else { return };
        let mut keys = BTreeSet::new();
        if contact.snapshot.is_some() {
            // The bundled activities derive key eligibility from the individual
            // contact and its pinned rules. Duplicate credit itself is log-wide.
            let single = contest::score(config, std::slice::from_ref(contact), &self.report);
            keys.extend(single.worked.into_keys());
            if let Some(issue) = single
                .issues
                .iter()
                .find(|issue| issue.contact_id == Some(contact.identity.id) && issue.blocking)
            {
                self.notice.push(' ');
                self.notice.push_str(&issue.message);
            }
        }
        self.scoring.changed.insert(contact.identity.id, keys);
        self.invalidate_score();
    }

    pub(super) fn invalidate_score(&mut self) {
        self.scoring.revision += 1;
    }

    pub(super) fn reset_score(&mut self) {
        // Keep any in-flight worker busy, and invalidate its completed reply.
        self.invalidate_score();
        self.scoring.published = self.scoring.revision;
        self.scoring.changed.clear();
        self.score = self
            .config
            .as_ref()
            .map(|config| contest::score(config, &self.contacts, &self.report))
            .unwrap_or_default();
    }

    pub(super) fn advance_score(&mut self) {
        if self.scoring.running {
            let worker = self.scoring.worker.as_ref().expect("running score worker");
            match worker.results.try_recv() {
                Ok((revision, score)) => {
                    self.scoring.running = false;
                    if revision == self.scoring.revision {
                        self.publish_score(score);
                    }
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.scoring.running = false;
                    self.scoring.worker = None;
                    if self.score_pending() {
                        self.score_failed("Scoring worker stopped.");
                    }
                    return;
                }
            }
        }
        if !self.score_pending() {
            return;
        }
        let Some(config) = self.config.clone() else {
            return;
        };
        let scoring = &mut self.scoring;
        if scoring.worker.is_none() {
            match ScoreWorker::start() {
                Ok(worker) => scoring.worker = Some(worker),
                Err(error) => {
                    self.score_failed(&error.to_string());
                    return;
                }
            }
        }
        let request = ScoreRequest {
            revision: scoring.revision,
            config,
            contacts: self.contacts.clone(),
            report: self.report.clone(),
        };
        let worker = scoring.worker.as_ref().expect("score worker initialized");
        if worker.requests.send(request).is_ok() {
            scoring.running = true;
        } else {
            scoring.worker = None;
            self.score_failed("Scoring worker stopped.");
        }
    }

    fn score_failed(&mut self, message: &str) {
        self.publish_score(Score {
            evaluation_error: Some(message.into()),
            ..Score::default()
        });
    }

    fn publish_score(&mut self, score: Score) {
        self.score = score;
        self.scoring.published = self.scoring.revision;
        self.scoring.changed.clear();
        self.log_version += 1;
        self.workflow_version += 1;
    }
}
