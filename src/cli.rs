use std::env;

use crate::{commands, fallback};

pub fn dispatch() {
    let arg = env::args_os().nth(1).unwrap_or_default();

    match arg.to_str() {
        Some("init") => commands::init::run(),
        Some("status") => commands::status::run(),
        Some("add") => commands::add::run(),
        Some("commit") => commands::commit::run(),
        Some("log") => commands::log::run(),
        Some("branch") => commands::branch::run(),
        Some("remote") => commands::remote::run(),
        Some("push") => commands::push::run(),
        Some("pull") => commands::pull::run(),
        _ => fallback::run(),
    }
}
