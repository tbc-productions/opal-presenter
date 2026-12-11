//! Headless Opal tools: validate, import, reindex, export, render and the
//! soak test.

use std::process::ExitCode;

mod budgets;
mod import;
mod library;
mod render;
mod soak;

fn help() -> String {
    format!(
        "\
opal-cli: headless Opal tools

Usage:
  opal-cli render ITEM.opal --out DIR [options]   render an item's slides to PNGs
  opal-cli render --text TEXT OUT.png [options]   render one slide of text
  opal-cli import SOURCE --out DIR [options]      import songs and slides from
                                                  another program or format
{}{}{}  opal-cli --version                              print the version

{}
{}",
        library::HELP,
        budgets::HELP,
        soak::HELP,
        render::HELP,
        import::HELP
    )
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("render") => render::run(&args[1..]),
        Some("import") => import::run(&args[1..]),
        Some("validate") => library::validate(&args[1..]),
        Some("reindex") => library::reindex(&args[1..]),
        Some("budgets") => budgets::run(&args[1..]),
        Some("soak") => soak::run(&args[1..]),
        Some("--version" | "-V") => {
            println!("opal-cli {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--help" | "-h" | "help") | None => {
            print!("{}", help());
            Ok(())
        }
        Some(other) => Err(format!("unknown command `{other}`\n\n{}", help())),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("opal-cli: {error}");
            ExitCode::FAILURE
        }
    }
}
