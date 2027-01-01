use std::{env, process::{self, Command}};

/// Runs the system `git` with the same arguments and exits with its result.
///
/// `git` is found through `PATH`, so this binary (sonicgit) must not be installed
/// or linked under the name `git`.
pub fn run() -> ! {
    let mut command = Command::new("git");
    command.args(env::args_os().skip(1));

    // On Unix, `git` takes over this process, so exit codes and signals stay the same.
    #[cfg(unix)]
    let error = {
        use std::os::unix::process::CommandExt;
        command.exec()
    };

    // Other systems run `git` as a child process and pass on its exit code.
    #[cfg(not(unix))]
    let error = match command.status() {
        Ok(status) => process::exit(status.code().unwrap_or(128)),
        Err(error) => error,
    };

    eprintln!("fatal: could not run git: {error}");
    process::exit(128);
}
