use super::*;
use std::cell::RefCell;

thread_local! {
    static SPARE_VM: RefCell<Option<ReusableVm>> = const { RefCell::new(None) };
}

pub(super) struct ReusableVm {
    environment_meta: Table,
    pub(super) protect_reference: Function,
    pub(super) lua: Lua,
}

impl ReusableVm {
    fn new() -> mlua::Result<Self> {
        let lua = LuaEngine::create_vm()?;
        let protect_reference = lua.load(READ_ONLY).set_mode(ChunkMode::Text).eval()?;
        let string_meta: Table = lua.load("return getmetatable('')").eval()?;
        let deny_write: Function = lua
            .load("local fail = error; return function() fail('read-only sandbox library', 2) end")
            .eval()?;

        lua.load(SANDBOX).set_mode(ChunkMode::Text).exec()?;
        let globals = lua.globals();
        for name in ["table", "string", "math", "utf8"] {
            let library: Table = globals.raw_get(name)?;
            let proxy_meta = lua.create_table()?;
            proxy_meta.raw_set("__index", library)?;
            proxy_meta.raw_set("__newindex", deny_write.clone())?;
            proxy_meta.raw_set("__metatable", false)?;
            let proxy = lua.create_table()?;
            proxy.set_metatable(Some(proxy_meta))?;
            globals.raw_set(name, proxy)?;
        }
        string_meta.raw_set("__index", globals.raw_get::<Table>("string")?)?;

        let environment_meta = lua.create_table()?;
        environment_meta.raw_set("__index", globals)?;
        environment_meta.raw_set("__metatable", false)?;
        Ok(Self {
            environment_meta,
            protect_reference,
            lua,
        })
    }

    pub(super) fn fresh_environment(&self) -> mlua::Result<Table> {
        let environment = self.lua.create_table()?;
        environment.set_metatable(Some(self.environment_meta.clone()))?;
        Ok(environment)
    }
}

pub(super) fn run<T>(
    engine: &LuaEngine,
    call: impl FnOnce(&ReusableVm) -> mlua::Result<T>,
) -> mlua::Result<T> {
    // Keep ownership outside the slot while Lua runs. Errors and unwinding
    // drop the interpreter. Lua itself stays on the thread that created it.
    let vm = SPARE_VM
        .with_borrow_mut(Option::take)
        .map_or_else(ReusableVm::new, Ok)?;
    engine.install_limits(&vm.lua)?;
    let output = call(&vm)?;
    vm.lua.remove_hook();
    // The call's Lua handles are gone. Collect before making it available again.
    vm.lua.gc_collect()?;
    SPARE_VM.with_borrow_mut(|spare| *spare = Some(vm));
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earlier_api_two_snapshots_use_their_recorded_runtime() {
        let previous = PackageSnapshot::build(
            SETUP_API_VERSION,
            FRESH_SETUP_RUNTIME_VERSION,
            "previous-runtime".into(),
            "return { id='previous-runtime', api_version=2, setup=function() return {default={}} end, keys=function() math.abs=false; return {} end }".into(),
            serde_json::json!({}),
        ).unwrap();
        let serialized = serde_json::to_vec(&previous).unwrap();
        let loaded = serde_json::from_slice(&serialized).unwrap();
        let output: Vec<Vec<String>> = LuaEngine::default().invoke(&loaded, "keys", &()).unwrap();
        assert!(output.is_empty());
        assert!(SPARE_VM.with_borrow(Option::is_none));
    }

    #[test]
    fn limit_failures_discard_the_vm_and_the_next_call_recovers() {
        let limits = LuaEngine {
            memory_limit: 256 * 1024,
            instruction_limit: 3000,
        };
        let run_source = |source: &str| {
            run(&limits, |vm| {
                vm.lua
                    .load(source)
                    .set_mode(ChunkMode::Text)
                    .set_environment(vm.fresh_environment()?)
                    .eval::<i32>()
            })
        };
        for _ in 0..100 {
            assert_eq!(
                run_source("local n=0; for i=1,700 do n=n+1 end; return n").unwrap(),
                700
            );
            assert!(SPARE_VM.with_borrow(|cache| cache.is_some()));
        }
        for (source, message) in [
            ("while true do end", "instruction limit exceeded"),
            ("return #string.rep('x', 512*1024)", "memory error"),
        ] {
            let error = run_source(source).unwrap_err();
            assert!(error.to_string().contains(message), "{error}");
            assert!(SPARE_VM.with_borrow(Option::is_none));
            assert_eq!(run_source("return 42").unwrap(), 42);
        }
    }
}
