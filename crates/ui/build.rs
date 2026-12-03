fn main() {
    let cfg = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into());
    slint_build::compile_with_config("ui/main.slint", cfg).expect("Slint 编译失败");
}
