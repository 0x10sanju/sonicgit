use std::{env, process};

use crate::commands;

pub fn dispatch() {
    let arg = env::args_os().nth(1).unwrap_or_default();

    match arg.to_str() {
        Some("init") => commands::init::run(),
        Some("--version") => println!("sonicgit version {}", env!("CARGO_PKG_VERSION")),
        _ => {
            eprintln!("sonicgit: '{}' is not supported yet", arg.to_string_lossy());
            process::exit(1);
        }
    }
}
