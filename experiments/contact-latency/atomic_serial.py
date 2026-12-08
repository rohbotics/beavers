"""Build the opt-in contact-plus-next-serial prototype in the disposable tree."""
from pathlib import Path
import sys

base = Path(sys.argv[1]) / "src"


def edit(filename, transform):
    path = base / filename
    path.write_text(transform(path.read_text()))


def replace(text, old, new):
    assert text.count(old) == 1, old
    return text.replace(old, new, 1)


def transaction_scoped_reservation(text):
    start = text.index("        let existing:", text.index("    pub fn reserve_serial("))
    end = text.index("    pub fn abandon_serial(", start)
    body = text[start:end]
    a = body.index("let phase_start = std::time::Instant::now();", body.index("checkpoint(&tx, &update)?;"))
    b = body.index("        Ok(SerialReservation {", a)
    commit = body[a:b]
    body = body[:a] + body[b:]
    prefix = text[:start].replace("        mut update: WorkspaceUpdate,", "        update: WorkspaceUpdate,", 1)
    prefix += f"""        let reservation = Self::reserve_serial_in_transaction(&tx, station, id, update)?;
        {commit}
        Ok(reservation)
    }}
    pub(super) fn reserve_serial_in_transaction(
        tx: &Connection,
        station: String,
        id: AllocationId,
        mut update: WorkspaceUpdate,
    ) -> Result<SerialReservation> {{
        crate::benchmark_trace::serial_start();
"""
    return prefix + body + text[end:]


def combined_write(text):
    text = replace(text,
        "    pub fn write(&mut self, request: WriteRequest) -> Result<WriteResult> {",
        """    pub fn write(&mut self, request: WriteRequest) -> Result<WriteResult> {
        self.write_with_next_serial(request, None).map(|(result, _)| result)
    }

    pub(super) fn write_with_next_serial(
        &mut self,
        request: WriteRequest,
        next: Option<(AllocationId, String)>,
    ) -> Result<(WriteResult, Option<SerialReservation>)> {""")
    text = replace(text, "        let command = encode(&request)?;",
        """        let command = if next.is_some() { encode(&(&request, &next))? } else { encode(&request)? };""")
    a = text.index("pub(super) fn write_with_next_serial")
    b = text.index("    pub fn rebuild(", a)
    body = text[a:b]
    body = replace(body, "            return decode(&result);",
        """            return if next.is_some() { decode(&result) } else { Ok((decode(&result)?, None)) };""")
    body = replace(body, "        let result = WriteResult {", """        let reservation = if let Some((id, location)) = next {
            let mut update = request.workspace.clone().ok_or_else(|| CoreError::Invalid("next serial requires a workspace".into()))?;
            update.expected_generation = Some(update.workspace.generation);
            update.workspace.generation += 1;
            if let WorkspaceState::New { draft } = &mut update.workspace.state {
                draft.sent.insert("location".into(), location);
            }
            Some(Self::reserve_serial_in_transaction(&tx, author.to_string(), id, update)?)
        } else {
            None
        };
        let result = WriteResult {""")
    body = replace(body, "        tx.execute(\n            \"INSERT INTO request_receipts",
        """        let result = (result, reservation);
        let receipt = if result.1.is_some() { encode(&result)? } else { encode(&result.0)? };
        tx.execute(
            "INSERT INTO request_receipts""")
    body = replace(body, "command, encode(&result)?", "command, receipt")
    body = replace(body, "        crate::benchmark_trace::contact_commit();",
        """        crate::benchmark_trace::contact_commit();
        if result.1.is_some() { crate::benchmark_trace::serial_commit(); }""")
    return text[:a] + body + text[b:]


def desktop_job(text):
    text = replace(text, "    pub result: Result<WriteResult>,",
        "    pub result: Result<(WriteResult, Option<SerialReservation>)>,")
    text = replace(text, "        checkpoint: Option<WorkspaceUpdate>,\n    )",
        "        checkpoint: Option<WorkspaceUpdate>,\n        next_serial: Option<(AllocationId, String)>,\n    )")
    return replace(text, "result: store.write(request),", "result: store.write_with_next_serial(request, next_serial),")


def desktop_session(text):
    text = replace(text, "    checkpoint: Option<WorkspaceUpdate>,", "    checkpoint: Option<WorkspaceUpdate>,\n    next_serial: Option<(AllocationId, String)>,")
    text = replace(text, "            checkpoint: None,", "            checkpoint: None,\n            next_serial: None,")
    text = replace(text, "                            Ok(result) => self.applied(result, *prepared),",
        """                            Ok((result, next)) => {
                                self.applied(result, *prepared);
                                if let Some(next) = next { self.accept_workspace(next.workspace); }
                            },""")
    text = replace(text, "                prepared.request.workspace = Some(after);",
        """                prepared.request.workspace = Some(after);
                if crate::benchmark_trace::ATOMIC_SERIAL.get()
                    && matches!(&prepared.request.change, ContactChange::Create { .. })
                {
                    prepared.next_serial = self.config.as_ref().filter(|config| config.contest == Contest::Cqp)
                        .map(|config| (AllocationId::new(), config.location.clone()));
                }""")
    return replace(text,
        ".write_desktop(prepared.request.clone(), prepared.checkpoint.clone())",
        ".write_desktop(prepared.request.clone(), prepared.checkpoint.clone(), prepared.next_serial.clone())")


edit("core/session.rs", transaction_scoped_reservation)
edit("core/storage.rs", combined_write)
edit("core/worker.rs", desktop_job)
edit("application.rs", desktop_session)
edit("core/domain.rs", lambda text: replace(text,
    "#[derive(Clone, Debug)]\npub struct SerialReservation",
    "#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]\npub struct SerialReservation"))

def expose_replay_probe(text):
    return replace(text, "    pub fn contact(&self,", """    pub fn benchmark_write_with_next(
        &self, request: WriteRequest, id: AllocationId, location: String,
    ) -> Result<Pending<(WriteResult, Option<SerialReservation>)>> {
        self.submit(move |store| store.write_with_next_serial(request, Some((id, location))))
    }

    pub fn contact(&self,""")

edit("core/worker.rs", expose_replay_probe)
with (base / "tests/contact_latency.rs").open("a") as file:
    file.write(r'''

#[test]
#[ignore = "combined transaction prototype"]
fn contact_latency_atomic_retry() {
    let root = std::env::var_os("LOGGER_CONTACT_LATENCY_DB_ROOT").unwrap();
    let path = std::path::PathBuf::from(root).join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&path).unwrap();
    let directory = UiDirectory(path);
    seed(&directory, 1, false);
    let core = LoggingCore::open(directory.database()).unwrap();
    let session = core.sessions().unwrap().wait().unwrap().pop().unwrap();
    let identity = core.identity().unwrap().wait().unwrap();
    let mut workspace = core.workspaces(session.id).unwrap().wait().unwrap().pop().unwrap();
    let advance = |workspace: &Workspace, state| WorkspaceUpdate {
        expected_generation: Some(workspace.generation),
        workspace: Workspace { generation: workspace.generation + 1, state, ..workspace.clone() },
    };
    let reserved = core.reserve_serial(
        AllocationId::new(), advance(&workspace, workspace.state.clone())
    ).unwrap().wait().unwrap();
    assert_eq!(reserved.number, 2);
    workspace = reserved.workspace;
    let WorkspaceState::New { draft } = &workspace.state else { panic!("expected draft") };
    let mut sent = draft.sent.clone();
    sent.insert("location".into(), "SCLA".into());
    let revision = RevisionId::new();
    let request = WriteRequest {
        request_id: RequestId::new(), revision_id: revision,
        created_at: Utc::now(), author_operator_id: None,
        change: ContactChange::Create {
            identity: ContactIdentity {
                id: ContactId::new(), session_id: session.id, owner_station_id: identity.station_id,
                initial_revision_id: revision,
            },
            snapshot: ContactSnapshot {
                occurred_at: contest::cqp_start(),
                callsign: "K6FIX".into(), sent, received: Exchange::new(),
                frequency: FrequencyHz::new(14_250_000).unwrap(),
                band: Band::new("20m").unwrap(), radio_mode: RadioMode::Usb,
                attribution: Attribution { radio_operator: None, logger: None },
                notes: String::new(), uncertain: false, excluded: false,
            },
        },
        workspace: Some(advance(&workspace, WorkspaceState::New { draft: Draft::default() })),
    };
    let next = AllocationId::new();
    let db = rusqlite::Connection::open(directory.database()).unwrap();
    db.execute_batch("CREATE TRIGGER reject_next BEFORE INSERT ON serial_allocations BEGIN SELECT RAISE(ABORT,'injected next serial failure'); END;").unwrap();
    assert!(core.benchmark_write_with_next(request.clone(), next, "SCLA".into()).unwrap().wait().is_err());
    assert_eq!(core.contacts(session.id, false).unwrap().wait().unwrap().len(), 1);
    assert_eq!(core.workspaces(session.id).unwrap().wait().unwrap(), [workspace]);
    assert_eq!(core.verify().unwrap().wait().unwrap(), 1);
    db.execute_batch("DROP TRIGGER reject_next;").unwrap();

    let saved = core.benchmark_write_with_next(request.clone(), next, "SCLA".into()).unwrap().wait().unwrap();
    assert_eq!(saved.1.as_ref().unwrap().number, 3);
    core.shutdown().unwrap();
    let core = LoggingCore::open(directory.database()).unwrap();
    assert_eq!(core.workspaces(session.id).unwrap().wait().unwrap(), [saved.1.as_ref().unwrap().workspace.clone()]);
    let replay = core.benchmark_write_with_next(request.clone(), next, "SCLA".into()).unwrap().wait().unwrap();
    assert_eq!(saved, replay);
    assert!(matches!(
        core.benchmark_write_with_next(request, AllocationId::new(), "SCLA".into()).unwrap().wait(),
        Err(CoreError::RequestCollision)
    ));
    assert_eq!(core.verify().unwrap().wait().unwrap(), 2);
}
''')
