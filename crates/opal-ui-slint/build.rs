//! Compiles the interface's Slint files, with the shared Fluent controls
//! as the `opal-fluent` library.
//!
//! Debug builds, the tests' included, also get Slint's debug information:
//! the interface tests find elements by their accessible labels, which
//! Slint can do only with it (without it, Slint logs a warning for every
//! element it looks through). Release builds go without.
//!
//! With the `live-preview` feature, Slint generates code that loads the
//! `.slint` files when the app starts and reloads them as they change,
//! instead of compiling them in (see CONTRIBUTING.md).

fn main() {
    if std::env::var_os("CARGO_FEATURE_LIVE_PREVIEW").is_some() {
        // Slint's compiler takes this switch only from the environment.
        // SAFETY: the build script is single-threaded, and nothing reads the
        // environment while it is set.
        #[allow(unsafe_code)]
        unsafe {
            std::env::set_var("SLINT_LIVE_PREVIEW", "1");
        }
    }
    let debug = std::env::var("PROFILE").is_ok_and(|profile| profile == "debug");
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(opal_fluent::library_paths())
        .with_debug_info(debug);
    slint_build::compile_with_config("ui/opal-ui.slint", config)
        .expect("the Slint interface files should compile");
}
