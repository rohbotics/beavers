mod reuse;

use super::*;
use mlua::{
    ChunkMode, Function, HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, VmState,
};
use serde::de::DeserializeOwned;
use std::{
    cell::Cell,
    collections::VecDeque,
    rc::Rc,
    sync::{Arc, Mutex},
};

const MAX_CACHED_CHUNKS: usize = 16;

type CachedChunk = (String, Arc<[u8]>);

// Only this runtime can populate the cache, after verifying the package and
// compiling its source in text mode. The digest includes the runtime and API.
static BYTECODE_CACHE: Mutex<VecDeque<CachedChunk>> = Mutex::new(VecDeque::new());

fn load_package(lua: &Lua, package: &PackageSnapshot) -> mlua::Result<Function> {
    let cached = {
        let mut cache = BYTECODE_CACHE
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        cache
            .iter()
            .position(|(digest, _)| digest == &package.sha256)
            .and_then(|index| cache.remove(index))
            .map(|entry| {
                let bytecode = entry.1.clone();
                cache.push_back(entry);
                bytecode
            })
    };
    if let Some(bytecode) = cached {
        return lua
            .load(bytecode.as_ref())
            .set_name(&package.id)
            .set_mode(ChunkMode::Binary)
            .into_function();
    }

    let function = lua
        .load(&package.source)
        .set_name(&package.id)
        .set_mode(ChunkMode::Text)
        .into_function()?;
    let bytecode = function.dump(false);
    if bytecode.len() <= MAX_PACKAGE_BYTES {
        let mut cache = BYTECODE_CACHE
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        // Another thread may have compiled this package while the mutex was free.
        if !cache.iter().any(|(digest, _)| digest == &package.sha256) {
            if cache.len() >= MAX_CACHED_CHUNKS {
                cache.pop_front();
            }
            cache.push_back((package.sha256.clone(), bytecode.into()));
        }
    }
    Ok(function)
}

/// Each call uses a fresh environment and module. The current runtime keeps one
/// sandboxed interpreter per thread and discards it after a failed invocation.
#[derive(Clone, Copy, Debug)]
pub struct LuaEngine {
    pub memory_limit: usize,
    pub instruction_limit: u64,
}
impl Default for LuaEngine {
    fn default() -> Self {
        Self {
            memory_limit: 32 * 1024 * 1024,
            instruction_limit: 5_000_000,
        }
    }
}
impl LuaEngine {
    /// Optional package hook for immediate duplicate hints without replaying a log.
    pub fn duplicate_keys(
        &self,
        definition: &ActivityDefinition,
        contact: &ContactFacts,
    ) -> Result<Option<Vec<Vec<String>>>> {
        self.invoke(
            &definition.package,
            "keys",
            &serde_json::json!({"settings":definition.settings,"contact":contact}),
        )
    }

    fn invoke<T: DeserializeOwned>(
        &self,
        package: &PackageSnapshot,
        method: &str,
        input: &impl Serialize,
    ) -> Result<T> {
        self.invoke_with_strategy(
            package,
            method,
            input,
            package.runtime_version == SETUP_RUNTIME_VERSION,
        )
    }

    fn invoke_with_strategy<T: DeserializeOwned>(
        &self,
        package: &PackageSnapshot,
        method: &str,
        input: &impl Serialize,
        reuse_vm: bool,
    ) -> Result<T> {
        if self.memory_limit < 256 * 1024 || self.instruction_limit < 1000 {
            return Err(EngineError::Invalid(
                "runtime limits are too small or disabled".into(),
            ));
        }
        let input_size = serde_json::to_vec(input)
            .map_err(|e| EngineError::Invalid(e.to_string()))?
            .len();
        if input_size > MAX_INPUT_BYTES {
            return Err(EngineError::Invalid("input exceeds 8 MiB".into()));
        }
        let setup = Self::reference_for_call(package, method)?;
        let execute =
            |lua: &Lua, environment: Table, protect: Option<&Function>| -> mlua::Result<T> {
                let reference = lua.to_value(setup.unwrap_or(&package.data))?;
                let reference = if let Some(protect) = protect {
                    protect.call::<mlua::Value>((reference, environment.clone()))?
                } else {
                    reference
                };
                let module = Self::load_module(lua, package, environment)?;
                let function: Option<Function> = module.get(method)?;
                let Some(function) = function else {
                    return if method == "keys" {
                        lua.from_value(mlua::Value::Nil)
                    } else {
                        Err(mlua::Error::RuntimeError(format!(
                            "module has no {method} function"
                        )))
                    };
                };
                let value = function.call::<mlua::Value>((lua.to_value(input)?, reference))?;
                validate_value(&value, &mut std::collections::BTreeSet::new(), 0)?;
                let output: T = lua.from_value(value)?;
                Ok(output)
            };
        let result = if reuse_vm {
            reuse::run(self, |vm| {
                execute(
                    &vm.lua,
                    vm.fresh_environment()?,
                    Some(&vm.protect_reference),
                )
            })
        } else {
            (|| {
                let lua = self.new_vm()?;
                let protect: Option<Function> = if setup.is_some() {
                    Some(lua.load(READ_ONLY).set_mode(ChunkMode::Text).eval()?)
                } else {
                    None
                };
                lua.load(SANDBOX).set_mode(ChunkMode::Text).exec()?;
                execute(&lua, lua.globals(), protect.as_ref())
            })()
        };
        result.map_err(|e| EngineError::Evaluation(format!("{} ({method}): {e}", package.id)))
    }

    fn create_vm() -> mlua::Result<Lua> {
        Lua::new_with(
            StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8,
            LuaOptions::default(),
        )
    }

    fn new_vm(&self) -> mlua::Result<Lua> {
        let lua = Self::create_vm()?;
        self.install_limits(&lua)?;
        Ok(lua)
    }

    fn install_limits(&self, lua: &Lua) -> mlua::Result<()> {
        lua.set_memory_limit(self.memory_limit)?;
        let remaining = Rc::new(Cell::new(self.instruction_limit));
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
        )
    }

    fn load_module(
        lua: &Lua,
        package: &PackageSnapshot,
        environment: Table,
    ) -> mlua::Result<Table> {
        let chunk = load_package(lua, package)?;
        chunk.set_environment(environment)?;
        let module: Table = chunk.call(())?;
        if module.get::<u32>("api_version")? != package.api_version
            || module.get::<String>("id")? != package.id
        {
            return Err(mlua::Error::RuntimeError(
                "module identity/API does not match package snapshot".into(),
            ));
        }
        Ok(module)
    }

    fn reference_for_call<'a>(
        package: &'a PackageSnapshot,
        method: &str,
    ) -> Result<Option<&'a Value>> {
        if package.api_version != SETUP_API_VERSION {
            return Ok(None);
        }
        let tables = package
            .0
            .setup
            .get_or_init(|| Self::prepare_package(package));
        let tables = tables.as_ref().map_err(Clone::clone)?;
        Ok(Some(
            tables.per_handler.get(method).unwrap_or(&tables.default),
        ))
    }

    fn prepare_package(package: &PackageSnapshot) -> Result<SetupTables> {
        let run = |lua: &Lua, environment| -> mlua::Result<SetupTables> {
            let module = Self::load_module(lua, package, environment)?;
            let setup: Function = module.get("setup")?;
            let output = setup.call::<mlua::Value>(lua.to_value(&package.data)?)?;
            validate_value(&output, &mut BTreeSet::new(), 0)?;
            lua.from_value(output)
        };
        let engine = Self::default();
        let result = if package.runtime_version == SETUP_RUNTIME_VERSION {
            reuse::run(&engine, |vm| run(&vm.lua, vm.fresh_environment()?))
        } else {
            (|| {
                let lua = engine.new_vm()?;
                lua.load(SANDBOX).set_mode(ChunkMode::Text).exec()?;
                run(&lua, lua.globals())
            })()
        };
        let tables =
            result.map_err(|e| EngineError::Evaluation(format!("{} (setup): {e}", package.id)))?;
        let is_table = |value: &Value| value.is_object() || value.is_array();
        if !is_table(&tables.default) || !tables.per_handler.values().all(is_table) {
            return Err(EngineError::Invalid(
                "setup must return reference tables".into(),
            ));
        }
        if tables.per_handler.keys().any(|method| {
            !matches!(
                method.as_str(),
                "describe" | "validate" | "contact" | "evaluate" | "keys"
            )
        }) {
            return Err(EngineError::Invalid("unknown handler in setup data".into()));
        }
        let limit = crate::core::canonical_bytes(&(&tables.default, &tables.per_handler))
            .map_err(|e| EngineError::Invalid(e.to_string()))?;
        if limit.len() > MAX_PACKAGE_BYTES {
            return Err(EngineError::Invalid("setup data exceeds 512 KiB".into()));
        }
        Ok(tables)
    }
}
impl ActivityEngine for LuaEngine {
    fn describe(&self, package: &PackageSnapshot) -> Result<Description> {
        self.invoke(package, "describe", &())
    }
    fn validate_settings(&self, definition: &ActivityDefinition) -> Result<Vec<Issue>> {
        let issues: Vec<Issue> =
            self.invoke(&definition.package, "validate", &definition.settings)?;
        if issues
            .iter()
            .any(|i| i.code.is_empty() || i.contact_id.is_some())
        {
            return Err(EngineError::Evaluation(
                "invalid settings issue identities".into(),
            ));
        }
        Ok(issues)
    }
    fn inspect_contact(
        &self,
        definition: &ActivityDefinition,
        contact: &ContactFacts,
    ) -> Result<Vec<Issue>> {
        let input = serde_json::json!({"settings":definition.settings,"contact":contact});
        let issues: Vec<Issue> = self.invoke(&definition.package, "contact", &input)?;
        if issues
            .iter()
            .any(|i| i.contact_id != Some(contact.id) || i.code.is_empty())
        {
            return Err(EngineError::Evaluation(
                "invalid contact issue identities".into(),
            ));
        }
        Ok(issues)
    }
    fn evaluate(&self, package: &PackageSnapshot, input: &EvaluationInput) -> Result<Evaluation> {
        let input = input.ordered()?;
        let result: Evaluation = self.invoke(package, "evaluate", &input)?;
        result.validate(&input)?;
        Ok(result)
    }
}

// Validate before deserializing: integer-only results, finite depth, no cycles,
// functions or process-dependent userdata. Avoid lossy float-to-integer coercion.
fn validate_value(
    value: &mlua::Value,
    active: &mut std::collections::BTreeSet<usize>,
    depth: usize,
) -> mlua::Result<()> {
    if depth > 64 {
        return Err(mlua::Error::RuntimeError(
            "output exceeds nesting limit".into(),
        ));
    }
    match value {
        mlua::Value::Nil
        | mlua::Value::Boolean(_)
        | mlua::Value::Integer(_)
        | mlua::Value::String(_) => Ok(()),
        mlua::Value::Table(table) => {
            let identity = table.to_pointer() as usize;
            if !active.insert(identity) {
                return Err(mlua::Error::RuntimeError("cyclic output".into()));
            }
            for entry in table.clone().pairs::<mlua::Value, mlua::Value>() {
                let (key, value) = entry?;
                if !matches!(key, mlua::Value::String(_) | mlua::Value::Integer(_)) {
                    return Err(mlua::Error::RuntimeError("invalid output map key".into()));
                }
                validate_value(&value, active, depth + 1)?;
            }
            active.remove(&identity);
            Ok(())
        }
        _ => Err(mlua::Error::RuntimeError(
            "output must contain only tables, strings, booleans and integers".into(),
        )),
    }
}

// Capture host primitives before sandbox setup removes them. Proxies keep
// reference values read-only, including writes through aliases or table helpers.
const READ_ONLY: &str = r#"
local meta, kind, fail = setmetatable, type, error
return function(reference, env)
    local backing = {}
    local wrapped = {}
    local pairs = env.pairs
    local function view(value)
        if kind(value) ~= 'table' then return value end
        if wrapped[value] then return wrapped[value] end
        local proxy = meta({}, {
            __index = function(_, key) return view(value[key]) end,
            __len = function() return #value end,
            __newindex = function() fail('read-only setup data', 2) end,
            __metatable = false,
        })
        wrapped[value] = proxy
        backing[proxy] = value
        return proxy
    end
    env.pairs = function(value)
        if not backing[value] then return pairs(value) end
        local advance = pairs(backing[value])
        return function()
            local key, item = advance()
            if key ~= nil then return key, view(item) end
        end
    end
    return view(reference)
end
"#;

// Whitelist instead of chasing newly added unsafe globals. Stable pairs is the
// only exposed map iterator. Scripts use ipairs for sequences; no native next,
// clock/randomness, imports, bytecode loader, filesystem, or protected calls.
const SANDBOX: &str = r#"
local env = _G
local original_next, original_type, original_tostring = next, type, tostring
local sort, original_error = table.sort, error
local keep = { assert=true, error=true, ipairs=true, select=true, tonumber=true,
    type=true, tostring=true, pairs=true, table=true, string=true, math=true, utf8=true }
local remove = {}
for key in original_next, env do
    if not keep[key] then remove[#remove+1] = key end
end
for _, key in ipairs(remove) do env[key] = nil end
local math_keep = { abs=true, min=true, max=true, floor=true, ceil=true,
    tointeger=true, type=true, mininteger=true, maxinteger=true }
remove = {}
for key in original_next, math do
    if not math_keep[key] then remove[#remove+1] = key end
end
for _, key in ipairs(remove) do math[key] = nil end
string.dump = nil
string.format = nil
function pairs(value)
    local keys = {}
    for key in original_next, value do
        local kind = original_type(key)
        if kind ~= "string" and kind ~= "number" then
            original_error("map keys must be strings or integers")
        end
        if kind == "number" and math.type(key) ~= "integer" then
            original_error("map keys must be integers")
        end
        keys[#keys+1] = key
    end
    sort(keys, function(a,b)
        if original_type(a) ~= original_type(b) then return original_type(a) < original_type(b) end
        return a < b
    end)
    local index = 0
    return function()
        index = index + 1
        local key = keys[index]
        if key ~= nil then return key, value[key] end
    end
end
function tostring(value)
    local kind = original_type(value)
    if kind == "table" or kind == "function" or kind == "userdata" or kind == "thread" then
        original_error("address-dependent string conversion is unavailable")
    end
    return original_tostring(value)
end
"#;

#[cfg(test)]
mod setup_tests {
    use super::*;

    #[test]
    fn clones_share_prepared_setup_tables() {
        let package = PackageSnapshot::new_with_setup(
            "setup-cache",
            "return { id='setup-cache', api_version=2, setup=function(d) return {default=d} end }",
            serde_json::json!({"value": 42}),
        )
        .unwrap();
        let clone = package.clone();
        assert!(package.0.setup.get().is_none());
        let first = LuaEngine::reference_for_call(&package, "describe")
            .unwrap()
            .unwrap();
        let second = LuaEngine::reference_for_call(&clone, "evaluate")
            .unwrap()
            .unwrap();
        assert!(std::ptr::eq(first, second));
        assert_eq!(first["value"], 42);
    }
}
