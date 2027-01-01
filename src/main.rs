mod cli;
mod commands;
mod core;
mod fallback;

fn main() {
    cli::dispatch();
}
