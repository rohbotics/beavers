"""Insert timing points into the temporary benchmark build."""
from pathlib import Path
import re
import sys

base = Path(sys.argv[1]) / "src"


def append(filename, text):
    with (base / filename).open("a") as file:
        file.write(text)


def insert(filename, anchor, text, *, within=None, before=False):
    path = base / filename
    source = path.read_text()
    start = source.index(within) if within else 0
    marker = source.index(anchor, start)
    offset = marker if before else marker + len(anchor)
    path.write_text(source[:offset] + text + source[offset:])


def replace(filename, old, new, *, within=None):
    path = base / filename
    source = path.read_text()
    start = source.index(within) if within else 0
    offset = source.index(old, start)
    path.write_text(source[:offset] + new + source[offset + len(old):])


def timing(filename, anchor, phase, *, within=None):
    module = "logger" if filename == "ui_adapter.rs" else "crate"
    insert(filename, anchor, f"\n    let _latency_span = {module}::benchmark_trace::span({module}::benchmark_trace::{phase});\n", within=within)


append("lib.rs", "\npub mod benchmark_trace;\n")
append("tests.rs", "\nmod contact_latency;\n")
timing("ui_adapter.rs", "fn capture(ui: &AppWindow, state: &mut DesktopSession) {", "CAPTURE")
timing("ui_adapter.rs", ") {", "UI", within="fn render(")
timing("ui_adapter.rs", "if model_state.version != Some(state.log_version) {", "ROWS")
timing("application/entry.rs", "-> Vec<(&'static str, &'static str)> {", "SUGGEST", within="pub fn exchange_suggestions")
replace("application/entry.rs",
        "match contest::lua::duplicate_keys(config, &snapshot)",
        "let keys = { let _span = crate::benchmark_trace::span(crate::benchmark_trace::LUA); "
        "contest::lua::duplicate_keys(config, &snapshot) }; match keys")
insert("application/entry.rs", "        !keys.is_empty()", "        let _span = crate::benchmark_trace::span(crate::benchmark_trace::LOOKUP);\n", within="pub fn duplicate_preview", before=True)
replace("application/scoring.rs",
        "let score = contest::score(&request.config, &request.contacts, &request.report);",
        "let score = crate::benchmark_trace::score_job(|| "
        "contest::score(&request.config, &request.contacts, &request.report));")
insert("core/storage.rs", "pub fn write(&mut self, request: WriteRequest) -> Result<WriteResult> {",
       "\n        crate::benchmark_trace::contact_start();")
replace("core/storage.rs", "        tx.commit()?;\n        Ok(result)",
        "        tx.commit()?;\n        crate::benchmark_trace::contact_commit();\n        Ok(result)",
        within="pub fn write(")
for operation, phases in [
    ("pub fn checkpoint(", [
        ("checkpoint_lock", "        let tx = self", "        checkpoint(&tx"),
        ("checkpoint_work", "        checkpoint(&tx", "        tx.commit()?;"),
        ("checkpoint_commit", "        tx.commit()?;", "        Ok(update.workspace)"),
    ]),
    ("pub fn write(", [
        ("write_lock", "        let tx = self", "        let receipt:"),
        ("write_commit", "        tx.commit()?;", "        crate::benchmark_trace::contact_commit();"),
    ]),
]:
    for phase, first, last in phases:
        started = phase + "_start"
        insert("core/storage.rs", first, f"let {started} = std::time::Instant::now();\n",
               within=operation, before=True)
        insert("core/storage.rs", last,
               f'crate::benchmark_trace::sqlite_phase("{phase}", {started});\n',
               within=operation, before=True)
insert("core/session.rs", "    ) -> Result<SerialReservation> {", "\n        crate::benchmark_trace::serial_start();", within="pub fn reserve_serial(")
insert("core/session.rs", "        tx.commit()?;", "\n        crate::benchmark_trace::serial_commit();", within="pub fn reserve_serial(")
# Worker phases cover statement preparation and execution, plus transaction sync.
session = (base / "core/session.rs").read_text()
history_line = re.search(r"(?ms)^            let historical:\s*i64\s*=.*?;", session).group()
historical_sql = history_line.split('"', 2)[1]
append("benchmark_trace.rs", f'\npub const SERIAL_HISTORY_SQL: &str = {chr(34)}{historical_sql}{chr(34)};\n')
for phase, anchor in [
    ("ledger", next(line for line in session.splitlines() if "SELECT COALESCE(MAX(number),0)+1" in line)),
    ("history", history_line),
    ("sync", "        tx.commit()?;"),
]:
    replace("core/session.rs", anchor,
            f"let phase_start = std::time::Instant::now();\n{anchor}"
            f'\ncrate::benchmark_trace::serial_phase("{phase}", phase_start);',
            within="pub fn reserve_serial(")


def stage(filename, first, last, phase, *, within):
    """Time the contiguous block beginning with first and ending before last."""
    tag = phase.lower() + "_span"
    insert(filename, first,
           f"let {tag} = crate::benchmark_trace::span(crate::benchmark_trace::{phase});\n",
           within=within, before=True)
    insert(filename, last, f"drop({tag});\n", within=within, before=True)


stage("contest/lua.rs", "    let mut report_value", "    LuaEngine::default()", "FACTS", within="pub fn evaluate(")
timing("contest/lua.rs", ") -> Result<Score> {", "SCORE_MAP", within="pub fn score_from_evaluation(")
runtime = "activity/runtime.rs"
stage(runtime, "        let input_size", "        if input_size", "SIZE_CHECK", within="fn invoke_with_strategy")
stage(runtime, "                let reference = lua.to_value", "                let module =", "REFERENCE", within="fn invoke_with_strategy")
stage(runtime, "                let module =", "                let Some(function)", "MODULE", within="fn invoke_with_strategy")
replace(runtime, "let value = function.call::<mlua::Value>((lua.to_value(input)?, reference))?;",
        "let marshal_span = crate::benchmark_trace::span(crate::benchmark_trace::MARSHAL);"
        "let call_input = lua.to_value(input)?; drop(marshal_span);"
        "let eval_span = crate::benchmark_trace::span(crate::benchmark_trace::EVALUATE);"
        "let value = function.call::<mlua::Value>((call_input, reference))?; drop(eval_span);",
        within="fn invoke_with_strategy")
stage(runtime, "                validate_value(&value", "                let output: T", "VALIDATE", within="fn invoke_with_strategy")
stage(runtime, "                let output: T", "                Ok(output)", "DECODE", within="fn invoke_with_strategy")
stage(runtime, "        let input = input.ordered()", "        let result: Evaluation", "ORDER", within="fn evaluate(&self")
stage(runtime, "        result.validate(&input)?;", "        Ok(result)", "RESULT_CHECK", within="fn evaluate(&self")
stage("activity/runtime/reuse.rs", "    vm.lua.gc_collect()", "    SPARE_VM.with_borrow_mut", "GC", within="pub(super) fn run")

append("application.rs", """
impl DesktopSession {
    pub fn benchmark_expire_checkpoint_debounce(&mut self) {
        self.last_change = Instant::now() - CHECKPOINT_DELAY;
    }

    pub fn benchmark_checkpoint_pending(&self) -> bool {
        matches!(self.task, Some(Task::Checkpoint { .. }))
    }
}
""")

append("core/worker.rs", """
impl LoggingCore {
    pub(crate) fn benchmark_configure_wal(&self, pages: u32) -> Result<Pending<(i64, u32)>> {
        self.submit(move |store| {
            let connection = &store.connection;
            connection.pragma_update(None, "wal_autocheckpoint", pages)?;
            Ok((
                connection.pragma_query_value(None, "synchronous", |row| row.get(0))?,
                connection.pragma_query_value(None, "wal_autocheckpoint", |row| row.get(0))?,
            ))
        })
    }

    pub(crate) fn benchmark_checkpoint_wal(&self, truncate: bool) -> Result<Pending<(i64, i64, i64)>> {
        self.submit(move |store| {
            let sql = if truncate { "PRAGMA wal_checkpoint(TRUNCATE)" } else { "PRAGMA wal_checkpoint(PASSIVE)" };
            Ok(store.connection.query_row(sql, [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?)
        })
    }
}
""")
append("application.rs", """
impl DesktopSession {
    pub fn benchmark_configure_wal(&self, pages: u32) -> Result<(i64, u32)> {
        self.core.benchmark_configure_wal(pages)?.wait()
    }

    pub fn benchmark_checkpoint_wal(&self, truncate: bool) -> Result<(i64, i64, i64)> {
        self.core.benchmark_checkpoint_wal(truncate)?.wait()
    }
}
""")
