use super::*;
use chrono::Utc;
use logger::{
    benchmark_trace as trace,
    contest::{self, ContestConfig},
    core::*,
};
use slint::platform::PointerEventButton;
use std::{
    collections::BTreeMap,
    io::Write,
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_millis(10);
const SAVE_SAMPLES: usize = 100;

fn seed(directory: &UiDirectory, size: usize, issue_heavy: bool) {
    let path = directory.database();
    let core = LoggingCore::open(&path).unwrap();
    let station = core.identity().unwrap().wait().unwrap().station_id;
    let definition = ContestConfig::cqp("K6TEST", "SCLA").session().unwrap();
    let definition = core
        .create_desktop_session(definition, vec!["K6TEST".into()])
        .unwrap()
        .wait()
        .unwrap();
    let operator = definition.station["operator:K6TEST"]
        .parse::<uuid::Uuid>()
        .map(OperatorId::from_uuid)
        .unwrap();
    let mut workspace = Workspace {
        format_version: FORMAT_VERSION,
        id: WorkspaceId::new(),
        session_id: definition.id,
        generation: 0,
        state: WorkspaceState::New {
            draft: Draft::default(),
        },
    };
    let mut expected_generation = None;
    for index in 0..size {
        let reservation = core
            .reserve_serial(
                AllocationId::new(),
                WorkspaceUpdate {
                    expected_generation,
                    workspace,
                },
            )
            .unwrap()
            .wait()
            .unwrap();
        workspace = reservation.workspace;
        let WorkspaceState::New { draft } = &workspace.state else {
            unreachable!()
        };
        let mut sent = draft.sent.clone();
        sent.extend(Exchange::from([
            ("location".into(), "SCLA".into()),
            ("operator".into(), "K6TEST".into()),
            ("logger".into(), "K6TEST".into()),
        ]));
        let callsign = if index + 1 == size {
            "W1AW".into()
        } else {
            fixture_call(index, 'N')
        };
        let revision_id = RevisionId::new();
        let previous = workspace.generation;
        workspace.generation += 1;
        workspace.state = WorkspaceState::New {
            draft: Draft::default(),
        };
        core.write(WriteRequest {
            request_id: RequestId::new(),
            revision_id,
            created_at: Utc::now(),
            author_operator_id: Some(operator),
            change: ContactChange::Create {
                identity: ContactIdentity {
                    id: ContactId::new(),
                    session_id: definition.id,
                    owner_station_id: station,
                    initial_revision_id: revision_id,
                },
                snapshot: ContactSnapshot {
                    occurred_at: contest::cqp_start() + chrono::Duration::seconds(index as i64),
                    callsign,
                    sent,
                    received: Exchange::from([
                        (
                            "serial".into(),
                            if issue_heavy && index + 1 != size {
                                "".into()
                            } else {
                                "7".into()
                            },
                        ),
                        ("location".into(), "CT".into()),
                    ]),
                    frequency: FrequencyHz::new(14_250_000).unwrap(),
                    band: Band::new("20m").unwrap(),
                    radio_mode: RadioMode::Usb,
                    attribution: Attribution {
                        radio_operator: Some(operator),
                        logger: Some(operator),
                    },
                    notes: String::new(),
                    uncertain: false,
                    excluded: false,
                },
            },
            workspace: Some(WorkspaceUpdate {
                expected_generation: Some(previous),
                workspace: workspace.clone(),
            }),
        })
        .unwrap()
        .wait()
        .unwrap();
        expected_generation = Some(workspace.generation);
        workspace.generation += 1;
    }
    core.shutdown().unwrap();
}

fn fixture_call(index: usize, prefix: char) -> String {
    let letter = |digit| char::from(b'A' + (digit % 26usize) as u8);
    format!(
        "{prefix}1{}{}{}",
        letter(index / 676),
        letter(index / 26),
        letter(index)
    )
}

fn press(ui: &AppWindow, text: impl Into<slint::SharedString>) {
    let text = text.into();
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}

fn frame(ui: &AppWindow) {
    let pixels = ui
        .window()
        .take_snapshot()
        .expect("rendered software frame");
    assert!(pixels.width() > 0);
}

fn focus(ui: &AppWindow, label: &str) {
    ElementHandle::find_by_accessible_label(ui, label)
        .next()
        .unwrap_or_else(|| panic!("missing {label}"))
        .mock_single_click(PointerEventButton::Left);
    press(ui, Key::End);
}

fn poll_until(mut ready: impl FnMut() -> bool) -> Duration {
    let mut longest = Duration::ZERO;
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut last_poll = Instant::now();
    while !ready() {
        assert!(Instant::now() < deadline, "storage did not settle");
        std::thread::sleep(Duration::from_millis(1));
        let start = Instant::now();
        // Drain the queued worker completions before the queued quit event.
        // Mock time keeps the production fallback timer on its normal cadence.
        slint::quit_event_loop().unwrap();
        slint::run_event_loop().unwrap();
        if last_poll.elapsed() >= POLL {
            i_slint_backend_testing::mock_elapsed_time(POLL);
            last_poll = Instant::now();
        }
        longest = longest.max(start.elapsed());
    }
    longest
}

struct Samples {
    csv: Option<std::fs::File>,
    values: BTreeMap<(&'static str, &'static str), Vec<f64>>,
    size: usize,
}

impl Samples {
    fn add(&mut self, scenario: &'static str, phase: &'static str, elapsed: Duration) {
        let ms = elapsed.as_secs_f64() * 1000.0;
        self.values.entry((scenario, phase)).or_default().push(ms);
        if let Some(csv) = &mut self.csv {
            writeln!(csv, "{},{scenario},{phase},{ms:.6}", self.size).unwrap();
        }
    }

    fn phases(&mut self, scenario: &'static str, times: [Duration; trace::COUNT]) {
        for (name, elapsed) in trace::PHASE_NAMES.into_iter().zip(times) {
            self.add(scenario, name, elapsed);
        }
    }

    fn print(&mut self) {
        for ((scenario, phase), values) in &mut self.values {
            values.sort_by(f64::total_cmp);
            let percentile = |p: f64| values[(p * values.len() as f64).ceil() as usize - 1];
            eprintln!(
                "{:5} {scenario:<20} {phase:<21} {:3} {:9.4} {:9.4} {:9.4} {:9.4}",
                self.size,
                values.len(),
                percentile(0.50),
                percentile(0.95),
                percentile(0.99),
                values.last().unwrap()
            );
        }
    }
}

fn timed_key(
    samples: &mut Samples,
    scenario: &'static str,
    ui: &AppWindow,
    text: impl Into<slint::SharedString>,
) {
    trace::begin();
    let start = Instant::now();
    press(ui, text);
    let dispatch = start.elapsed();
    frame(ui);
    let painted = start.elapsed();
    let (phases, _) = trace::finish();
    samples.add(scenario, "input_to_paint", painted);
    samples.add(scenario, "dispatch", dispatch);
    samples.add(scenario, "paint_snapshot", painted - dispatch);
    samples.phases(scenario, phases);
}

fn ready_for_entry(ui: &AppWindow) -> bool {
    assert!(!ui.get_retry_available(), "{}", ui.get_status());
    ui.get_entry_enabled() && !ui.get_storage_busy()
}

fn measure_typing(ui: &AppWindow, samples: &mut Samples) {
    // W1AW/CT was worked in the fixture. The fourth keystroke activates DUPE.
    ui.set_received(0, "7".into());
    ui.set_received(1, "CT".into());
    focus(ui, "Callsign");
    for _ in 0..32 {
        ui.set_callsign("".into());
        ui.invoke_draft_changed();
        for ch in ["W", "1", "A", "W"] {
            timed_key(samples, "callsign_duplicate", ui, ch);
        }
        assert_eq!(ui.get_callsign(), "W1AW");
        assert!(ui.get_duplicate());
    }

    for _ in 0..24 {
        ui.set_received(1, "".into());
        ui.invoke_draft_changed();
        focus(ui, "Location");
        for ch in ["s", "a", "n", "t", "a"] {
            timed_key(samples, "county_search", ui, ch);
        }
        assert_eq!(ui.received(1), "santa");
        assert!(
            ElementHandle::find_by_accessible_label(ui, "Location suggestions")
                .next()
                .is_some()
        );
        press(ui, Key::Escape);
    }
    // Leave the parked (new-contact) workspace empty before editing.
    ui.set_callsign("".into());
    ui.set_received(0, "".into());
    ui.set_received(1, "".into());
    ui.invoke_draft_changed();
    ui.invoke_edit_contact(0);
    assert!(ui.get_editing());
    focus(ui, "Callsign");
    for _ in 0..64 {
        timed_key(samples, "correction", ui, Key::Backspace);
        timed_key(samples, "correction", ui, "W");
    }
    assert_eq!(ui.get_callsign(), "W1AW");
    assert!(!ui.get_duplicate(), "a correction must ignore its own ID");
    ui.invoke_clear_draft();
}

fn measure_checkpoint(
    ui: &AppWindow,
    runtime: &ui_adapter::AppRuntime,
    directory: &UiDirectory,
    samples: &mut Samples,
) {
    focus(ui, "Callsign");
    let blocker = rusqlite::Connection::open(directory.database()).unwrap();
    blocker.busy_timeout(Duration::from_secs(2)).unwrap();
    for index in 0..32 {
        poll_until(|| {
            !runtime.state.borrow().benchmark_checkpoint_pending() && ready_for_entry(ui)
        });
        blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
        let prefix = if index % 2 == 0 { "K" } else { "N" };
        ui.set_callsign(prefix.into());
        ui.invoke_draft_changed();
        runtime
            .state
            .borrow_mut()
            .benchmark_expire_checkpoint_debounce();
        i_slint_backend_testing::mock_elapsed_time(POLL);
        assert!(runtime.state.borrow().benchmark_checkpoint_pending());
        press(ui, Key::End);
        for ch in ["1", "A", "B", "C"] {
            timed_key(samples, "checkpoint_pending", ui, ch);
        }
        assert_eq!(ui.get_callsign(), format!("{prefix}1ABC"));
        blocker.execute_batch("COMMIT").unwrap();
        poll_until(|| {
            !runtime.state.borrow().benchmark_checkpoint_pending() && ready_for_entry(ui)
        });
    }
}

fn measure_saves(
    ui: &AppWindow,
    runtime: &ui_adapter::AppRuntime,
    samples: &mut Samples,
    count: usize,
    wal: Option<(&'static str, &UiDirectory)>,
) {
    let compare_atomic = std::env::var_os("LOGGER_CONTACT_SQLITE_EXPERIMENT").is_some();
    let warmups = if compare_atomic { 6 } else { 5 };
    let mut max_wal_bytes = 0;
    for index in 0..count + warmups {
        let atomic = compare_atomic && index % 2 != 0;
        trace::ATOMIC_SERIAL.set(atomic);
        let before = ui.get_count();
        let serial = ui
            .get_sent_exchange()
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<u32>()
            .unwrap();
        ui.set_callsign(fixture_call(index, 'K').into());
        ui.set_received(0, "7".into());
        ui.set_received(1, "CT".into());
        ui.invoke_draft_changed();
        focus(ui, "Location");
        frame(ui);
        trace::begin();
        let start = Instant::now();
        press(ui, Key::Return);
        assert!(!ui.get_entry_enabled());
        assert!(ui.get_draft_enabled());
        press(ui, "Z");
        let first_keystroke = start.elapsed();
        assert_eq!(ui.get_callsign(), "Z");
        let longest_tick = poll_until(|| ready_for_entry(ui) && ui.get_count() == before + 1);
        let ready = Instant::now();
        frame(ui);
        let painted = Instant::now();
        poll_until(|| !ui.get_score_pending());
        let score_ready = Instant::now();
        let (phases, worker) = trace::finish();
        assert_eq!(ui.get_callsign(), "Z");
        let next = ui
            .get_sent_exchange()
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<u32>()
            .unwrap();
        assert_eq!(next, serial + 1);
        assert!(
            runtime.state.borrow().score.evaluation_error.is_none(),
            "score failed: {:?}",
            runtime.state.borrow().score.evaluation_error
        );
        if index < warmups {
            continue;
        }
        let write_start = worker.contact_start.expect("contact write started");
        let commit = worker.contact.expect("durable contact commit");
        let serial_start = worker.serial_start.expect("next serial started");
        let serial_commit = worker.serial_commit.expect("next serial committed");
        let scenario = if let Some((policy, _)) = wal {
            policy
        } else if atomic {
            "atomic_serial"
        } else {
            "save_contact"
        };
        samples.add(scenario, "enter_to_next_keystroke", first_keystroke);
        samples.add(scenario, "sqlite_contact_write", commit - write_start);
        samples.add(scenario, "longest_save_tick", longest_tick);
        samples.add(scenario, "enter_to_commit", commit - start);
        samples.add(scenario, "commit_to_ready", ready - commit);
        samples.add(scenario, "enter_to_score_ready", score_ready - start);
        samples.add(scenario, "enter_to_ready", ready - start);
        samples.add(scenario, "enter_to_ready_paint", painted - start);
        samples.add(
            scenario,
            "reserve_next_serial",
            serial_commit - serial_start,
        );
        samples.add(scenario, "enter_to_serial_commit", serial_commit - start);
        samples.add(scenario, "serial_ledger_lookup", worker.ledger_lookup);
        samples.add(scenario, "serial_history_lookup", worker.historical_lookup);
        samples.add(scenario, "serial_transaction_sync", worker.serial_sync);
        samples.add(scenario, "checkpoint_lock", worker.checkpoint_lock);
        samples.add(scenario, "checkpoint_work", worker.checkpoint_work);
        samples.add(scenario, "checkpoint_commit", worker.checkpoint_commit);
        samples.add(scenario, "contact_lock", worker.write_lock);
        samples.add(scenario, "contact_commit", worker.write_commit);
        samples.phases(scenario, phases);
        if let Some((policy, directory)) = wal {
            let wal_path = directory.database().with_extension("sqlite-wal");
            max_wal_bytes = max_wal_bytes.max(std::fs::metadata(wal_path).unwrap().len());
            if policy == "wal_between_bursts" && (index + 1 - warmups) % 10 == 0 {
                let start = Instant::now();
                let (busy, frames, written) = runtime
                    .state
                    .borrow()
                    .benchmark_checkpoint_wal(false)
                    .unwrap();
                samples.add(policy, "passive_checkpoint", start.elapsed());
                assert_eq!((busy, frames), (0, written));
            }
        }
    }
    if let Some((policy, _)) = wal {
        eprintln!("{policy} max WAL bytes: {max_wal_bytes}");
    }
}

fn print_serial_query_plan(directory: &UiDirectory, session: &DesktopSession) {
    let db = rusqlite::Connection::open(directory.database()).unwrap();
    let mut statement = db
        .prepare(&format!("EXPLAIN QUERY PLAN {}", trace::SERIAL_HISTORY_SQL))
        .unwrap();
    let params = [
        session.definition.id.to_string(),
        session.station_id.to_string(),
    ];
    let details = statement
        .query_map(params, |row| row.get::<_, String>(3))
        .unwrap();
    eprintln!("Serial history query plan:");
    for detail in details {
        eprintln!("  {}", detail.unwrap());
    }
}

#[test]
#[ignore = "release software-rendered interaction benchmark"]
fn contact_latency() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: true,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let mut csv = std::env::var_os("LOGGER_CONTACT_LATENCY_CSV")
        .map(|path| std::fs::File::create(path).unwrap());
    if let Some(csv) = &mut csv {
        writeln!(csv, "seeded_contacts,scenario,phase,ms").unwrap();
    }
    let profile_only = std::env::var_os("LOGGER_CONTACT_PROFILE_ONLY").is_some();
    let issue_heavy = std::env::var_os("LOGGER_CONTACT_ISSUE_TYPING").is_some();
    let compare_atomic = std::env::var_os("LOGGER_CONTACT_SQLITE_EXPERIMENT").is_some();
    let compare_wal = std::env::var_os("LOGGER_CONTACT_WAL_EXPERIMENT").is_some();
    assert!(!(compare_wal && (compare_atomic || issue_heavy)));
    let sizes: &[usize] = if issue_heavy || compare_atomic || compare_wal {
        &[5000]
    } else {
        &[60, 5000]
    };
    for &size in sizes {
        eprintln!("Seeding {size} contacts");
        let database_root = std::env::var_os("LOGGER_CONTACT_LATENCY_DB_ROOT")
            .expect("benchmark database directory");
        let path = std::path::PathBuf::from(database_root).join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&path).unwrap();
        let directory = UiDirectory(path);
        seed(&directory, size, issue_heavy);
        if compare_wal {
            for (policy, pages) in [("wal_auto", 1000), ("wal_between_bursts", 0)] {
                let path = directory.0.join(policy);
                std::fs::create_dir_all(&path).unwrap();
                let copy = UiDirectory(path);
                std::fs::copy(directory.database(), copy.database()).unwrap();
                let session =
                    DesktopSession::open(&copy.database(), SessionOptions::default()).unwrap();
                assert_eq!(session.benchmark_configure_wal(pages).unwrap(), (2, pages));
                assert_eq!(session.benchmark_checkpoint_wal(true).unwrap(), (0, 0, 0));
                let (ui, _operator, runtime) = ui_adapter::create_app(session).unwrap();
                ui.show().unwrap();
                ui.window().set_size(slint::LogicalSize::new(1320.0, 850.0));
                poll_until(|| ready_for_entry(&ui));
                let mut samples = Samples {
                    csv: csv.take(),
                    values: BTreeMap::new(),
                    size,
                };
                measure_saves(
                    &ui,
                    &runtime,
                    &mut samples,
                    SAVE_SAMPLES,
                    Some((policy, &copy)),
                );
                ui.hide().unwrap();
                drop(runtime);
                drop(ui);
                let start = Instant::now();
                let reopened =
                    DesktopSession::open(&copy.database(), SessionOptions::default()).unwrap();
                samples.add(policy, "clean_reopen", start.elapsed());
                assert_eq!(reopened.contacts.len(), size + 5 + SAVE_SAMPLES);
                samples.print();
                csv = samples.csv.take();
            }
            continue;
        }
        let session =
            DesktopSession::open(&directory.database(), SessionOptions::default()).unwrap();
        print_serial_query_plan(&directory, &session);
        let (ui, _operator, runtime) = ui_adapter::create_app(session).unwrap();
        ui.show().unwrap();
        ui.window().set_size(slint::LogicalSize::new(1320.0, 850.0));
        poll_until(|| ready_for_entry(&ui));
        assert_eq!(ui.get_count(), size as i32);
        assert!(runtime.state.borrow().score.evaluation_error.is_none());
        frame(&ui);
        let mut samples = Samples {
            csv: csv.take(),
            values: BTreeMap::new(),
            size,
        };
        if issue_heavy {
            assert!(runtime.state.borrow().score.issues.len() >= size - 1);
            measure_typing(&ui, &mut samples);
        } else {
            if !profile_only && !compare_atomic {
                measure_typing(&ui, &mut samples);
                measure_checkpoint(&ui, &runtime, &directory, &mut samples);
            }
            measure_saves(
                &ui,
                &runtime,
                &mut samples,
                if compare_atomic {
                    80
                } else if profile_only {
                    40
                } else {
                    SAVE_SAMPLES
                },
                None,
            );
        }
        eprintln!(
            " seed scenario             phase                   n    p50 ms    p95 ms    p99 ms    max ms"
        );
        samples.print();
        csv = samples.csv.take();
        ui.hide().unwrap();
    }
}
