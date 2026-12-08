fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations("lang");
    slint_build::compile_with_config("ui/app.slint", config).expect("compile ui/app.slint");
    println!("cargo:rerun-if-changed=lang");
}
