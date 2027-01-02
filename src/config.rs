//! Reads the system and user Git configuration.
//!
//! Supports `include.path`, but not `includeIf` or repository configuration.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_INCLUDE_DEPTH: u8 = 10;

#[derive(Default)]
pub struct Config(Vec<(String, String)>);

impl Config {
    /// Loads the system and user configuration in Git's order of precedence.
    pub fn load_global() -> Self {
        let mut config = Config::default();

        if env::var_os("GIT_CONFIG_NOSYSTEM").is_none() {
            let system = env::var_os("GIT_CONFIG_SYSTEM")
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from);
            config.read(
                system
                    .as_deref()
                    .unwrap_or_else(|| Path::new("/etc/gitconfig")),
                0,
            );
        }

        if let Some(path) = env::var_os("GIT_CONFIG_GLOBAL") {
            if !path.is_empty() {
                config.read(Path::new(&path), 0);
            }
        } else {
            let home_dir = home();
            let xdg = env::var_os("XDG_CONFIG_HOME")
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from)
                .or_else(|| home_dir.as_ref().map(|dir| dir.join(".config")));

            if let Some(dir) = xdg {
                config.read(&dir.join("git/config"), 0);
            }
            if let Some(dir) = home_dir {
                config.read(&dir.join(".gitconfig"), 0);
            }
        }

        config
    }

    /// Returns the last value set for `key`, given as lowercase `section.name`.
    #[inline]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .rev()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    fn read(&mut self, path: &Path, depth: u8) {
        let Ok(text) = fs::read_to_string(path) else {
            return;
        };
        let mut section = String::new();
        let mut lines = text.lines();

        while let Some(line) = lines.next() {
            let mut line = line.trim_start_matches('\u{feff}').trim_start();

            if let Some(rest) = line.strip_prefix('[') {
                let Some((header, after)) = rest.split_once(']') else {
                    continue;
                };
                section = header.trim().to_ascii_lowercase();
                line = after.trim_start();
            }
            if line.is_empty() || line.starts_with(['#', ';']) || section.is_empty() {
                continue;
            }

            let (raw_name, raw_val) = match line.split_once('=') {
                Some(pair) => pair,
                None => {
                    let bare = line.split(['#', ';']).next().unwrap_or(line);
                    (bare, "true")
                }
            };
            let name = raw_name.trim().to_ascii_lowercase();
            let value = parse_value(raw_val, &mut lines);

            if section == "include" && name == "path" && depth < MAX_INCLUDE_DEPTH {
                let target = expand_home(&value);
                let base = path.parent().unwrap_or(Path::new("."));
                self.read(&base.join(target), depth + 1);
            }

            let mut key = String::with_capacity(section.len() + 1 + name.len());
            key.push_str(&section);
            key.push('.');
            key.push_str(&name);
            self.0.push((key, value));
        }
    }
}

/// Parses a value with quotes, escapes, comments, and line continuations.
fn parse_value<'a>(first: &'a str, rest: &mut impl Iterator<Item = &'a str>) -> String {
    let mut value = String::new();
    let mut spaces = String::new();
    let mut quoted = false;
    let mut line = first.trim_start();

    loop {
        let mut chars = line.chars();
        let mut continued = false;

        while let Some(c) = chars.next() {
            let c = match c {
                '"' => {
                    value.push_str(&spaces);
                    spaces.clear();
                    quoted = !quoted;
                    continue;
                }
                '#' | ';' if !quoted => break,
                '\\' => match chars.next() {
                    None => {
                        continued = true;
                        break;
                    }
                    Some('n') => '\n',
                    Some('t') => '\t',
                    Some('b') => '\u{8}',
                    Some(other) => other,
                },
                c if c.is_whitespace() && !quoted => {
                    spaces.push(c);
                    continue;
                }
                c => c,
            };
            value.push_str(&spaces);
            spaces.clear();
            value.push(c);
        }

        match continued.then(|| rest.next()).flatten() {
            Some(next) => line = next,
            None => return value,
        }
    }
}

#[inline]
fn home() -> Option<PathBuf> {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Expands a leading `~/` (or `~\` on Windows) to the home directory.
pub fn expand_home(path: &str) -> PathBuf {
    let rest = path
        .strip_prefix("~/")
        .or_else(|| cfg!(windows).then(|| path.strip_prefix("~\\")).flatten());

    match (rest, home()) {
        (Some(rest), Some(dir)) => dir.join(rest),
        _ => PathBuf::from(path),
    }
}
