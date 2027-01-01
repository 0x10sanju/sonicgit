mod cli;
mod commands;
mod fallback;

fn main() {
    cli::dispatch();
}
