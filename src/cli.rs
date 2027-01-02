use std::{env, process};

use crate::commands;

const USAGE: &str = "\
usage: sonicgit [-v | --version] [-h | --help] <command> [<args>]

These are common sonicgit commands used in various situations:

start a working area
   clone      Clone a repository into a new directory
   init       Create an empty Git repository or reinitialize an existing one

work on the current change
   add        Add file contents to the index

examine the history and state
   diff       Show changes between commits, commit and working tree, etc
   log        Show commit logs
   status     Show the working tree status

grow, mark and tweak your common history
   branch     List, create, delete, or rename branches
   checkout   Switch branches or restore working tree files
   commit     Record changes to the repository
   merge      Join two or more development histories together
   switch     Switch branches

collaborate
   fetch      Download objects and refs from another repository
   pull       Fetch from and integrate with another repository or a local branch
   push       Update remote refs along with associated objects
   remote     Manage set of tracked repositories

Run 'sonicgit <command> --help' for details on a specific command.";

pub fn dispatch() {
    let Some(arg) = env::args_os().nth(1) else {
        println!("{USAGE}");
        return;
    };

    match arg.to_str() {
        Some("init") => commands::init::run(),
        Some("-h" | "--help") => println!("{USAGE}"),
        Some("-v" | "--version") => println!("sonicgit version {}", env!("CARGO_PKG_VERSION")),
        _ => {
            eprintln!("sonicgit: '{}' is not supported yet", arg.to_string_lossy());
            process::exit(1);
        }
    }
}
