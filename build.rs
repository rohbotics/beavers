fn main() {
    // The runtime ID is persisted in log definitions. Refuse an unnoticed Lua
    // implementation upgrade; review semantics and change the ID deliberately.
    println!("cargo:rerun-if-changed=Cargo.lock");
    let lock = std::fs::read_to_string("Cargo.lock").expect("read locked runtime dependencies");
    for (name, version) in [
        ("mlua", "0.11.4"),
        ("mlua-sys", "0.8.3"),
        ("lua-src", "548.1.2"),
    ] {
        let expected = format!("name = \"{name}\"\nversion = \"{version}\"");
        assert!(
            lock.split("[[package]]")
                .any(|p| p.trim_start().starts_with(&expected)),
            "Lua runtime changed: review {name} and update the persisted runtime ID"
        );
    }
    // Headless UI tests use Slint element metadata in debug builds.
    let config = slint_build::CompilerConfiguration::new().with_debug_info(cfg!(debug_assertions));
    slint_build::compile_with_config("ui/app.slint", config).expect("compile Slint interface");
}
