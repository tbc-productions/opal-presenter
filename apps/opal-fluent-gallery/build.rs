//! Compiles the gallery's window, with the shared Fluent controls as the
//! `opal-fluent` library.

fn main() {
    let config =
        slint_build::CompilerConfiguration::new().with_library_paths(opal_fluent::library_paths());
    slint_build::compile_with_config("ui/gallery.slint", config)
        .expect("the gallery's Slint files should compile");
}
