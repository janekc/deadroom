fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // quad-snd 0.2.8 declares its Web Audio FFI imports (`audio_init`, `audio_add_buffer`, ...)
    // without `#[link(wasm_import_module = "env")]`, so modern wasm-ld needs `--allow-undefined`
    // to emit them as `env.*` imports provided by `mq_js_bundle.js`.
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        println!("cargo::rustc-link-arg=--allow-undefined");
    }
}
