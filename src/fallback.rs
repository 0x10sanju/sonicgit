use std::{env, process::Command};

pub fn run() -> ! {
    let real = "git";

    match Command::new(real).args(env::args_os().skip(1)).status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(128)),
        Err(error) => {
            eprintln!("fatal: could not run git: {}", error);
            std::process::exit(128);
        }
    }
}
