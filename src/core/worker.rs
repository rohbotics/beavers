use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    thread,
};

use super::{
    storage::{self, Store},
    *,
};

/// A completion that can be polled by a UI adapter without blocking its event loop.
pub struct Pending<T> {
    receiver: mpsc::Receiver<Result<T>>,
}
impl<T> Pending<T> {
    pub fn wait(self) -> Result<T> {
        self.receiver.recv().map_err(|_| CoreError::WorkerStopped)?
    }
    pub fn try_result(&self) -> Option<Result<T>> {
        match self.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(CoreError::WorkerStopped)),
        }
    }
}

pub(crate) struct DesktopWriteCompletion {
    pub checkpoint: Option<Workspace>,
    pub result: Result<WriteResult>,
}

type Job = Box<dyn FnOnce(&mut Store) + Send>;
enum Message {
    Run(Job),
    Shutdown,
}

/// One owner of one SQLite worker. Database work stays off the caller's thread.
/// Do not independently open the same database as another active station.
pub struct LoggingCore {
    sender: mpsc::SyncSender<Message>,
    completion_notifier: Option<Arc<dyn Fn() + Send + Sync>>,
    thread: Option<thread::JoinHandle<()>>,
}
impl LoggingCore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let (sender, receiver) = mpsc::sync_channel(64);
        let (ready, initialized) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("logger-sqlite".into())
            .spawn(move || {
                let mut store = match Store::open(&path) {
                    Ok(store) => {
                        let _ = ready.send(Ok(()));
                        store
                    }
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                while let Ok(message) = receiver.recv() {
                    match message {
                        Message::Run(job) => job(&mut store),
                        Message::Shutdown => break,
                    }
                }
            })?;
        if let Err(error) = initialized
            .recv()
            .map_err(|_| CoreError::WorkerStopped)
            .and_then(|r| r)
        {
            let _ = thread.join();
            return Err(error);
        }
        Ok(Self {
            sender,
            completion_notifier: None,
            thread: Some(thread),
        })
    }
    pub(crate) fn set_completion_notifier(&mut self, notify: impl Fn() + Send + Sync + 'static) {
        self.completion_notifier = Some(Arc::new(notify));
    }

    fn submit<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut Store) -> Result<T> + Send + 'static,
    ) -> Result<Pending<T>> {
        let (sender, receiver) = mpsc::channel();
        let notify = self.completion_notifier.clone();
        self.sender
            .try_send(Message::Run(Box::new(move |store| {
                if sender.send(operation(store)).is_ok() {
                    if let Some(notify) = notify {
                        notify();
                    }
                }
            })))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => CoreError::QueueFull,
                mpsc::TrySendError::Disconnected(_) => CoreError::WorkerStopped,
            })?;
        Ok(Pending { receiver })
    }
    pub fn create_desktop_session(
        &self,
        definition: SessionDefinition,
        names: Vec<String>,
    ) -> Result<Pending<SessionDefinition>> {
        self.submit(move |s| s.create_desktop_session(definition, names))
    }
    pub fn write_artifacts(
        &self,
        directory: PathBuf,
        files: Vec<(String, Vec<u8>)>,
    ) -> Result<Pending<PathBuf>> {
        self.submit(move |_| {
            use std::io::Write;
            for (name, _) in &files {
                if name.is_empty()
                    || name == "."
                    || name == ".."
                    || name.contains(['/', '\\'])
                    || (cfg!(windows) && name.contains(':'))
                {
                    return Err(CoreError::Invalid("invalid export filename".into()));
                }
            }
            let staging = storage::staging_path(&directory);
            std::fs::create_dir(&staging)?;
            let result = (|| {
                for (name, bytes) in files {
                    let mut file = std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(staging.join(name))?;
                    file.write_all(&bytes)?;
                    file.sync_all()?;
                }
                storage::sync_directory(&staging)?;
                storage::publish_staged(&staging, &directory)?;
                storage::sync_parent(&directory)?;
                Ok(directory.clone())
            })();
            if result.is_err() {
                let _ = std::fs::remove_dir_all(&staging);
            }
            result
        })
    }
    pub fn active_session(&self) -> Result<Pending<Option<SessionId>>> {
        self.submit(|s| s.active_session())
    }
    pub fn session_data(&self, id: SessionId) -> Result<Pending<SessionData>> {
        self.submit(move |s| s.session_data(id))
    }
    pub fn set_active_session(&self, id: SessionId) -> Result<Pending<()>> {
        self.submit(move |s| s.set_active_session(id))
    }
    pub fn reserve_serial(
        &self,
        id: AllocationId,
        update: WorkspaceUpdate,
    ) -> Result<Pending<SerialReservation>> {
        self.submit(move |s| s.reserve_serial(id, update))
    }
    pub fn abandon_serial(
        &self,
        id: AllocationId,
        update: WorkspaceUpdate,
    ) -> Result<Pending<Workspace>> {
        self.submit(move |s| s.abandon_serial(id, update))
    }
    pub fn save_report(
        &self,
        session: SessionId,
        id: RevisionId,
        bytes: Vec<u8>,
    ) -> Result<Pending<Vec<u8>>> {
        self.submit(move |s| s.save_report(session, id, bytes))
    }
    pub fn identity(&self) -> Result<Pending<LocalIdentity>> {
        self.submit(|s| s.identity())
    }
    pub fn create_session(&self, session: SessionDefinition) -> Result<Pending<SessionDefinition>> {
        self.submit(move |s| s.create_session(session))
    }
    pub fn sessions(&self) -> Result<Pending<Vec<SessionDefinition>>> {
        self.submit(|s| s.sessions())
    }
    pub fn write(&self, request: WriteRequest) -> Result<Pending<WriteResult>> {
        self.submit(move |s| s.write(request))
    }
    pub(crate) fn write_desktop(
        &self,
        request: WriteRequest,
        checkpoint: Option<WorkspaceUpdate>,
    ) -> Result<Pending<DesktopWriteCompletion>> {
        self.submit(move |store| {
            // Keep the attempted exchange durable even if the contact write
            // rolls back. The worker advances straight to the second transaction.
            let checkpoint = checkpoint
                .map(|update| store.checkpoint(update))
                .transpose()?;
            Ok(DesktopWriteCompletion {
                checkpoint,
                result: store.write(request),
            })
        })
    }

    pub fn contact(&self, contact: ContactId) -> Result<Pending<EffectiveContact>> {
        self.submit(move |s| s.contact(contact))
    }
    pub fn contacts(
        &self,
        session: SessionId,
        include_deleted: bool,
    ) -> Result<Pending<Vec<EffectiveContact>>> {
        self.submit(move |s| s.contacts(session, include_deleted))
    }
    pub fn history(&self, contact: ContactId) -> Result<Pending<Vec<ContactRevision>>> {
        self.submit(move |s| s.history(contact))
    }
    pub fn checkpoint(&self, update: WorkspaceUpdate) -> Result<Pending<Workspace>> {
        self.submit(move |s| s.checkpoint(update))
    }
    pub fn workspaces(&self, session: SessionId) -> Result<Pending<Vec<Workspace>>> {
        self.submit(move |s| s.workspaces(session))
    }
    pub fn verify(&self) -> Result<Pending<usize>> {
        self.submit(|s| s.verify())
    }
    pub fn rebuild_projections(&self) -> Result<Pending<usize>> {
        self.submit(|s| s.rebuild())
    }
    pub fn backup(&self, destination: impl Into<PathBuf>) -> Result<Pending<()>> {
        let destination = destination.into();
        self.submit(move |s| s.backup(&destination))
    }
    /// Replacement recovery only. Neither database may be in active use. The new
    /// database retains station authorship but gets a fresh replica/incarnation.
    /// This is not an enrollment API for a second, concurrently active station.
    pub fn restore_backup(
        source: impl AsRef<Path>,
        destination: impl AsRef<Path>,
    ) -> Result<LocalIdentity> {
        storage::restore_backup(source.as_ref(), destination.as_ref())
    }
    pub fn shutdown(mut self) -> Result<()> {
        self.stop()
    }
    fn stop(&mut self) -> Result<()> {
        if let Some(thread) = self.thread.take() {
            // FIFO: accepted jobs complete before shutdown. No new calls can be
            // made through this owner while shutdown consumes it.
            let sent = self.sender.send(Message::Shutdown);
            thread.join().map_err(|_| CoreError::WorkerPanicked)?;
            sent.map_err(|_| CoreError::WorkerStopped)?;
        }
        Ok(())
    }
}
impl Drop for LoggingCore {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn worker_panic_disconnects_pending_reply_and_is_reported_on_shutdown() {
        let path =
            std::env::temp_dir().join(format!("logger-worker-{}.sqlite", uuid::Uuid::new_v4()));
        let core = LoggingCore::open(&path).unwrap();
        let pending: Pending<()> = core.submit(|_| panic!("injected worker failure")).unwrap();
        assert!(matches!(pending.wait(), Err(CoreError::WorkerStopped)));
        assert!(matches!(core.shutdown(), Err(CoreError::WorkerPanicked)));
        let _ = std::fs::remove_file(path);
    }
}
