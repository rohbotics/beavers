use super::*;
use crate::{
    contest::{self, ContestConfig},
    core::{Attribution, Band, ContactSnapshot, FrequencyHz, RadioMode},
};
use serde_json::{json, Value};
use std::{hint::black_box, time::Instant};

thread_local! {
    pub(super) static LOAD_SOURCE: Cell<bool> = const { Cell::new(false) };
}

const GLOBALS: &[&str] = &[
    "assert", "error", "ipairs", "select", "tonumber", "type", "tostring", "pairs", "next",
];
const LIBRARIES: &[&str] = &["table", "string", "math", "utf8"];

#[derive(Clone, Copy, Default)]
enum Environment {
    #[default]
    CopyLibraries,
    ReadOnlyLibraries,
}

struct Interpreter {
    lua: Lua,
    primitive_string_meta: Table,
    base_string: Table,
    shared_environment_meta: Option<Table>,
}

impl Interpreter {
    fn new(mode: Environment) -> mlua::Result<Self> {
        let lua = Lua::new_with(
            StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8,
            LuaOptions::default(),
        )?;
        let primitive_string_meta: Table = lua.load("return getmetatable('')").eval()?;
        let base_string = primitive_string_meta.raw_get("__index")?;
        let mut interpreter = Self {
            lua,
            primitive_string_meta,
            base_string,
            shared_environment_meta: None,
        };
        if matches!(mode, Environment::ReadOnlyLibraries) {
            let allowed = interpreter.copy_environment()?;
            interpreter.initialize_sandbox(allowed.clone())?;
            let read_only_write: Function = interpreter
                .lua
                .load("return function() error('read-only sandbox library', 2) end")
                .set_mode(ChunkMode::Text)
                .eval()?;
            for &name in LIBRARIES {
                let library: Table = allowed.raw_get(name)?;
                let proxy = interpreter.lua.create_table()?;
                let proxy_meta = interpreter.lua.create_table()?;
                proxy_meta.raw_set("__index", library)?;
                proxy_meta.raw_set("__newindex", read_only_write.clone())?;
                proxy_meta.raw_set("__metatable", false)?;
                proxy.set_metatable(Some(proxy_meta))?;
                allowed.raw_set(name, proxy)?;
            }
            interpreter
                .primitive_string_meta
                .raw_set("__index", allowed.raw_get::<Table>("string")?)?;

            // A call may shadow allowed names locally. The host keeps the
            // allowlist behind this protected metatable, unreachable to scripts.
            let environment_meta = interpreter.lua.create_table()?;
            environment_meta.raw_set("__index", allowed)?;
            environment_meta.raw_set("__metatable", false)?;
            interpreter.shared_environment_meta = Some(environment_meta);
        }
        Ok(interpreter)
    }

    fn copy_environment(&self) -> mlua::Result<Table> {
        let base = self.lua.globals();
        let environment = self.lua.create_table_with_capacity(0, 16)?;
        for &name in GLOBALS {
            environment.raw_set(name, base.raw_get::<mlua::Value>(name)?)?;
        }
        for &name in LIBRARIES {
            let stock: Table = base.raw_get(name)?;
            let copy = self.lua.create_table_with_capacity(0, 32)?;
            for entry in stock.pairs::<mlua::Value, mlua::Value>() {
                let (key, value) = entry?;
                copy.raw_set(key, value)?;
            }
            environment.raw_set(name, copy)?;
        }
        environment.raw_set("_G", environment.clone())?;
        self.primitive_string_meta
            .raw_set("__index", environment.raw_get::<Table>("string")?)?;
        Ok(environment)
    }

    fn initialize_sandbox(&self, environment: Table) -> mlua::Result<()> {
        self.lua
            .load(SANDBOX)
            .set_mode(ChunkMode::Text)
            .set_environment(environment)
            .exec()
    }

    fn make_environment(&self) -> mlua::Result<Table> {
        if let Some(meta) = &self.shared_environment_meta {
            let environment = self.lua.create_table()?;
            environment.set_metatable(Some(meta.clone()))?;
            return Ok(environment);
        }

        let environment = self.copy_environment()?;
        self.initialize_sandbox(environment.clone())?;
        Ok(environment)
    }

    fn clean(&self) -> mlua::Result<()> {
        self.lua.remove_hook();
        self.lua.set_memory_limit(0)?;
        if self.shared_environment_meta.is_none() {
            self.primitive_string_meta
                .raw_set("__index", self.base_string.clone())?;
        }
        self.lua.gc_collect()?;
        Ok(())
    }
}

/// A returned interpreter has completed successfully, restored its primitive
/// string dispatch table, and undergone full collection. Errors discard it.
/// Taking the interpreter out of the slot also prevents retaining it on panic.
#[derive(Default)]
struct Trial {
    interpreter: Option<Interpreter>,
    mode: Environment,
}

impl Trial {
    fn with_shared_libraries() -> Self {
        Self {
            interpreter: None,
            mode: Environment::ReadOnlyLibraries,
        }
    }

    fn invoke<T: DeserializeOwned>(
        &mut self,
        limits: LuaEngine,
        package: &PackageSnapshot,
        method: &str,
        input: &impl Serialize,
    ) -> Result<T> {
        let setup = LuaEngine::reference_for_call(package, method)?;
        let input_size = serde_json::to_vec(input)
            .map_err(|e| EngineError::Invalid(e.to_string()))?
            .len();
        if input_size > MAX_INPUT_BYTES {
            return Err(EngineError::Invalid("input exceeds 8 MiB".into()));
        }
        if limits.memory_limit < 256 * 1024 || limits.instruction_limit < 1000 {
            return Err(EngineError::Invalid(
                "runtime limits are too small or disabled".into(),
            ));
        }

        let result = (|| {
            let interpreter = match self.interpreter.take() {
                Some(interpreter) => interpreter,
                None => Interpreter::new(self.mode)?,
            };
            let lua = &interpreter.lua;
            lua.set_memory_limit(limits.memory_limit)?;
            let remaining = Cell::new(limits.instruction_limit);
            lua.set_hook(
                HookTriggers::new().every_nth_instruction(1000),
                move |_, _| {
                    let budget = remaining.get();
                    if budget < 1000 {
                        return Err(mlua::Error::RuntimeError(
                            "instruction limit exceeded".into(),
                        ));
                    }
                    remaining.set(budget - 1000);
                    Ok(VmState::Continue)
                },
            )?;

            let output = {
                let protect: Option<Function> = if setup.is_some() {
                    Some(lua.load(READ_ONLY).set_mode(ChunkMode::Text).eval()?)
                } else {
                    None
                };
                let environment = interpreter.make_environment()?;
                let reference = lua.to_value(setup.unwrap_or(&package.data))?;
                let reference = if let Some(protect) = protect {
                    protect.call::<mlua::Value>((reference, environment.clone()))?
                } else {
                    reference
                };
                let chunk = load_package(lua, package)?;
                let _has_environment = chunk.set_environment(environment)?;
                let module: Table = chunk.call(())?;
                if module.get::<u32>("api_version")? != package.api_version
                    || module.get::<String>("id")? != package.id
                {
                    return Err(mlua::Error::RuntimeError(
                        "module identity/API does not match package snapshot".into(),
                    ));
                }
                match module.get::<Option<Function>>(method)? {
                    None if method == "keys" => lua.from_value(mlua::Value::Nil)?,
                    None => {
                        return Err(mlua::Error::RuntimeError(format!(
                            "module has no {method} function"
                        )))
                    }
                    Some(function) => {
                        let value =
                            function.call::<mlua::Value>((lua.to_value(input)?, reference))?;
                        validate_value(&value, &mut std::collections::BTreeSet::new(), 0)?;
                        lua.from_value(value)?
                    }
                }
            };

            interpreter.clean()?;
            self.interpreter = Some(interpreter);
            Ok(output)
        })();
        result.map_err(|e| EngineError::Evaluation(format!("{} ({method}): {e}", package.id)))
    }
}

fn package(id: &str, body: &str) -> PackageSnapshot {
    PackageSnapshot::new(
        id,
        format!("return {{api_version={API_VERSION}, id={id:?}, keys=function(input, data) {body} end}}"),
        json!({}),
    )
    .unwrap()
}

#[test]
#[ignore = "interpreter reuse experiment"]
fn isolation_and_failure_recovery() {
    let mut trial = Trial::default();
    let limits = LuaEngine::default();
    let mutation = package(
        "mutation",
        r#"
            local original = ('good'):upper()
            assert(string.format == nil and ('').dump == nil and ('').format == nil)
            assert(previous == nil and _G == nil and debug == nil and getmetatable == nil)
            previous = 1
            table.concat = false
            math.abs = false
            string.upper = function() return 'changed' end
            assert(('good'):upper() == 'changed')
            input.x = 'changed'
            data.x = 'changed'
            return {original}
        "#,
    );
    let check = package(
        "check",
        r#"
            assert(previous == nil and table.concat({'a', 'b'}) == 'ab' and math.abs(-1) == 1)
            assert(string.format == nil and ('').dump == nil and ('').format == nil)
            assert(input.x == 'original' and data.x == nil)
            return {('good'):upper()}
        "#,
    );

    for candidate in [&mutation, &check, &mutation, &check] {
        let input = json!({"x": "original"});
        let fresh = limits
            .invoke::<Vec<String>>(candidate, "keys", &input)
            .unwrap();
        let reused = trial
            .invoke::<Vec<String>>(limits, candidate, "keys", &input)
            .unwrap();
        assert_eq!(fresh, reused);
    }

    let tight = LuaEngine {
        instruction_limit: 3000,
        memory_limit: 262_144,
    };
    let loop_once = package(
        "loop-once",
        "local n = 0; for i = 1, 700 do n = n + i end; return {tostring(n)}",
    );
    let expected = tight
        .invoke::<Vec<String>>(&loop_once, "keys", &())
        .unwrap();
    for _ in 0..100 {
        assert_eq!(
            trial
                .invoke::<Vec<String>>(tight, &loop_once, "keys", &())
                .unwrap(),
            expected
        );
    }

    let runaway = package("runaway", "while true do end");
    let error = trial
        .invoke::<Vec<String>>(tight, &runaway, "keys", &())
        .unwrap_err();
    assert!(
        error.to_string().contains("instruction limit exceeded"),
        "{error}"
    );
    assert!(trial.interpreter.is_none());

    for _ in 0..2 {
        assert_eq!(
            trial
                .invoke::<Vec<String>>(limits, &check, "keys", &json!({"x": "original"}))
                .unwrap(),
            ["GOOD"]
        );
        assert!(trial.interpreter.is_some());
    }

    let too_large = package("too-large", "return {string.rep('x', 512 * 1024)}");
    let error = trial
        .invoke::<Vec<String>>(tight, &too_large, "keys", &())
        .unwrap_err();
    assert!(error.to_string().contains("memory error"), "{error}");
    assert!(trial.interpreter.is_none());
    assert_eq!(
        trial
            .invoke::<Vec<String>>(limits, &check, "keys", &json!({"x":"original"}))
            .unwrap(),
        ["GOOD"]
    );
}

#[test]
#[ignore = "interpreter reuse experiment"]
fn proxy_isolation_and_failure_recovery() {
    let limits = LuaEngine::default();
    let mut trial = Trial::with_shared_libraries();
    let shadow = PackageSnapshot::new(
        "proxy-shadow",
        r#"
        local calls = 0
        return {api_version=1, id="proxy-shadow", keys=function()
            assert(_G == nil and getmetatable == nil and rawset == nil and debug == nil)
            assert(string.format == nil and ("").format == nil and ("").dump == nil)
            assert(previous == nil and math.random == nil)
            calls = calls + 1
            previous = true
            string = {upper=function() return "shadow" end}
            assert(string.upper() == "shadow")
            return {("good"):upper(), tostring(calls)}
        end}
        "#,
        json!({}),
    )
    .unwrap();

    for _ in 0..3 {
        assert_eq!(
            trial
                .invoke::<Vec<String>>(limits, &shadow, "keys", &())
                .unwrap(),
            ["GOOD", "1"]
        );
    }

    for code in [
        "math.abs = false",
        "local library = string; library.upper = false",
        "table.insert(string, 'new')",
        "table.move({'new'}, 1, 1, 1, string)",
    ] {
        let mutation = package("proxy-mutation", code);
        let error = trial
            .invoke::<Vec<String>>(limits, &mutation, "keys", &())
            .unwrap_err();
        assert!(
            error.to_string().contains("read-only sandbox library"),
            "{error}"
        );
        assert!(trial.interpreter.is_none());
        assert_eq!(
            trial
                .invoke::<Vec<String>>(limits, &shadow, "keys", &())
                .unwrap(),
            ["GOOD", "1"]
        );
    }

    let tight = LuaEngine {
        instruction_limit: 3000,
        memory_limit: 262_144,
    };
    for (body, expected_error) in [
        ("while true do end", "instruction limit exceeded"),
        ("return {string.rep('x', 512 * 1024)}", "memory error"),
    ] {
        let failure = package("proxy-limit", body);
        let error = trial
            .invoke::<Vec<String>>(tight, &failure, "keys", &())
            .unwrap_err();
        assert!(error.to_string().contains(expected_error), "{error}");
        assert!(trial.interpreter.is_none());
        assert_eq!(
            trial
                .invoke::<Vec<String>>(limits, &shadow, "keys", &())
                .unwrap(),
            ["GOOD", "1"]
        );
    }
}

#[test]
#[ignore = "interpreter reuse benchmark"]
fn duplicate_previews() {
    const N: usize = 5_000;
    const WARMUP: usize = 300;
    let limits = LuaEngine::default();
    for (config, received, sent) in [
        (
            ContestConfig::field_day("K6TEST", "1D", "SCV"),
            vec![("class", "2A"), ("section", "CT")],
            vec![],
        ),
        (
            ContestConfig::cqp("K6TEST", "SCLA"),
            vec![("serial", "7"), ("location", "SCLA/SMAT")],
            vec![],
        ),
        (
            ContestConfig::pota("K6TEST", "US-0005"),
            vec![("rst_received", "57"), ("their_park", "US-0006, US-0007")],
            vec![("park", "US-0005")],
        ),
    ] {
        let q = ContactSnapshot {
            occurred_at: chrono::Utc::now(),
            callsign: "W1AW".into(),
            sent: sent
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
            received: received
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
            frequency: FrequencyHz::parse_mhz("14.250").unwrap(),
            band: Band::new("20m").unwrap(),
            radio_mode: RadioMode::Usb,
            attribution: Attribution {
                radio_operator: None,
                logger: None,
            },
            notes: String::new(),
            uncertain: false,
            excluded: false,
        };
        let package = config.package.as_ref().unwrap();
        let input = json!({"settings": contest::lua::settings(&config).unwrap(), "contact": contest::lua::facts(&q)});
        let expected: Value = limits
            .invoke_with_strategy(package, "keys", &input, false)
            .unwrap();
        assert!(!expected.as_array().unwrap().is_empty());
        let mut trials = [Trial::default(), Trial::with_shared_libraries()];
        let mut samples = [const { Vec::new() }; 4];
        for i in 0..N + WARMUP {
            // Rotate the starting path and alternate the direction.
            for offset in 0..4 {
                let mode = (i / 2 + if i % 2 == 0 { offset } else { 4 - offset }) % 4;
                LOAD_SOURCE.set(mode == 0);
                let start = Instant::now();
                let output: Option<Vec<Vec<String>>> = match mode {
                    0 | 1 => limits.invoke_with_strategy(
                        black_box(package),
                        "keys",
                        black_box(&input),
                        false,
                    ),
                    2 => trials[0].invoke(limits, black_box(package), "keys", black_box(&input)),
                    _ => limits.invoke(black_box(package), "keys", black_box(&input)),
                }
                .unwrap();
                let elapsed = start.elapsed();
                assert_eq!(serde_json::to_value(output).unwrap(), expected);
                if i >= WARMUP {
                    samples[mode].push(elapsed.as_nanos());
                }
            }
        }
        LOAD_SOURCE.set(false);
        eprintln!(
            "{:?}, {N} samples per path after {WARMUP} warmups",
            config.contest
        );
        for (mode, timings) in [
            "fresh + source",
            "fresh + cache",
            "reuse + copy",
            "production reuse",
        ]
        .into_iter()
        .zip(&mut samples)
        {
            timings.sort_unstable();
            let micros = |index: usize| timings[index] as f64 / 1000.0;
            eprintln!(
                "  {mode:14} p50={:8.2} µs p95={:8.2} µs p99={:8.2} µs",
                micros(N / 2),
                micros(N * 95 / 100),
                micros(N * 99 / 100)
            );
        }
        let mut fact = contest::lua::facts(&q);
        fact.sent.insert("operator".into(), config.logger.clone());
        fact.sent.insert("logger".into(), config.logger.clone());
        fact.sent.insert("class".into(), config.category.clone());
        fact.sent.insert("section".into(), config.location.clone());
        fact.sent.insert("location".into(), config.location.clone());
        fact.sent.insert("serial".into(), "7".into());
        let facts = (0..100)
            .map(|index| {
                let mut fact = fact.clone();
                fact.id = crate::core::ContactId::from_uuid(uuid::Uuid::from_u128(index + 1));
                fact.callsign = format!("W{index}AW");
                fact.normalized_callsign = fact.callsign.clone();
                fact
            })
            .collect();
        let mut report = serde_json::to_value(contest::SubmissionReport::default()).unwrap();
        report["as_of_utc"] = json!(q.occurred_at.format("%Y-%m-%d").to_string());
        let input = EvaluationInput {
            settings: contest::lua::settings(&config).unwrap(),
            contacts: facts,
            report,
        }
        .ordered()
        .unwrap();
        let expected: Evaluation = limits
            .invoke_with_strategy(package, "evaluate", &input, false)
            .unwrap();
        for _ in 0..3 {
            assert_eq!(limits.evaluate(package, &input).unwrap(), expected);
        }
        for trial in &mut trials {
            for _ in 0..3 {
                let actual: Evaluation = trial.invoke(limits, package, "evaluate", &input).unwrap();
                actual.validate(&input).unwrap();
                assert_eq!(actual, expected);
            }
        }
        eprintln!("  100-contact replay matches across 3 evaluations per reuse path");
    }
}
