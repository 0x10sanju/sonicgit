use std::{
    borrow::Cow,
    env,
    ffi::{OsStr, OsString},
    fmt::Write as _,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process,
};

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink};

use crate::config::{self, Config};

const TEMPLATE_DESCRIPTION: &str = include_str!("../../templates/description");
const TEMPLATE_INFO_EXCLUDE: &str = include_str!("../../templates/info/exclude");
const SYSTEM_TEMPLATE_DIR: &str = "/usr/share/sonicgit-core/templates";
const DEFAULT_BRANCH: &str = "main";
const USAGE: &str = "\
usage: sonicgit init [-q | --quiet] [--bare] [--template=<dir>]
                     [--separate-git-dir <dir>] [-b <name> | --initial-branch=<name>]
                     [--shared[=<permissions>]] [--object-format=sha1]
                     [--ref-format=files] [<directory>]";

const UNSUPPORTED_ENV: [&str; 4] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
];

const HOOK_TEMPLATES: &[(&str, &str)] = &[
    (
        "commit-msg.sample",
        include_str!("../../templates/hooks/commit-msg.sample"),
    ),
    (
        "pre-push.sample",
        include_str!("../../templates/hooks/pre-push.sample"),
    ),
    (
        "pre-receive.sample",
        include_str!("../../templates/hooks/pre-receive.sample"),
    ),
    (
        "sendemail-validate.sample",
        include_str!("../../templates/hooks/sendemail-validate.sample"),
    ),
    (
        "update.sample",
        include_str!("../../templates/hooks/update.sample"),
    ),
];

#[derive(Default)]
struct Options {
    quiet: bool,
    bare: bool,
    help: bool,
    branch: Option<String>,
    template: Option<PathBuf>,
    directory: Option<PathBuf>,
    separate_git_dir: Option<PathBuf>,
    shared: Option<String>,
    object_format: Option<String>,
    ref_format: Option<String>,
}

pub fn run() {
    let options = match parse_args(env::args_os().skip(2)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            process::exit(129);
        }
    };

    if options.help {
        println!("{USAGE}");
        process::exit(0);
    }

    if let Err(err) = init(&options) {
        eprintln!("fatal: {err}");
        process::exit(128);
    }
}

fn take_value(
    name: &str,
    inline: Option<OsString>,
    args: &mut impl Iterator<Item = OsString>,
) -> Result<OsString, String> {
    inline
        .or_else(|| args.next())
        .ok_or_else(|| format!("error: option '{name}' requires a value"))
}

fn parse_args(mut args: impl Iterator<Item = OsString>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut only_paths = false;

    while let Some(arg) = args.next() {
        if only_paths {
            if options.directory.replace(PathBuf::from(arg)).is_some() {
                return Err("error: too many arguments".into());
            }
            continue;
        }

        if arg == OsStr::new("--") {
            only_paths = true;
            continue;
        }

        if arg == OsStr::new("-h") || arg == OsStr::new("--help") {
            options.help = true;
            continue;
        }

        let Some(text) = arg.to_str() else {
            if is_dash_prefixed_os(&arg) {
                return Err("error: invalid UTF-8 option".into());
            }
            if options.directory.replace(PathBuf::from(arg)).is_some() {
                return Err("error: too many arguments".into());
            }
            continue;
        };

        if !text.starts_with('-') {
            if options.directory.replace(PathBuf::from(arg)).is_some() {
                return Err("error: too many arguments".into());
            }
            continue;
        }

        let (name, inline) = match text.split_once('=') {
            Some((name, value)) => (name, Some(OsString::from(value))),
            None => (text, None),
        };
        let has_inline = inline.is_some();

        match name {
            "-q" | "--quiet" if !has_inline => options.quiet = true,
            "--bare" if !has_inline => options.bare = true,
            "--template" => {
                options.template = Some(PathBuf::from(take_value(name, inline, &mut args)?));
            }
            "--separate-git-dir" => {
                options.separate_git_dir =
                    Some(PathBuf::from(take_value(name, inline, &mut args)?));
            }
            "--object-format" => {
                options.object_format = Some(lossy(take_value(name, inline, &mut args)?));
            }
            "--ref-format" => {
                options.ref_format = Some(lossy(take_value(name, inline, &mut args)?));
            }
            "--shared" => {
                options.shared = Some(inline.map_or_else(|| "group".to_owned(), lossy));
            }
            "-b" | "--initial-branch" => {
                options.branch = Some(lossy(take_value(name, inline, &mut args)?));
            }
            _ => return Err(format!("error: option '{text}' is not supported yet")),
        }
    }

    Ok(options)
}

#[cfg(unix)]
#[inline]
fn is_dash_prefixed_os(arg: &OsStr) -> bool {
    use std::os::unix::ffi::OsStrExt;
    arg.as_bytes().first() == Some(&b'-')
}

#[cfg(not(unix))]
#[inline]
fn is_dash_prefixed_os(arg: &OsStr) -> bool {
    arg.to_string_lossy().starts_with('-')
}

#[inline]
fn lossy(value: OsString) -> String {
    value.to_string_lossy().into_owned()
}

#[inline]
fn needs_global_config(options: &Options) -> bool {
    options.branch.is_none()
        || options.template.is_none()
        || options.shared.is_none()
        || options.object_format.is_none()
        || options.ref_format.is_none()
}

fn init(options: &Options) -> io::Result<()> {
    if let Some(name) = UNSUPPORTED_ENV
        .iter()
        .find(|name| env::var_os(name).is_some())
    {
        return Err(io::Error::other(format!("{name} is not supported yet")));
    }

    let config = if needs_global_config(options) {
        Config::load_global()
    } else {
        Config::default()
    };
    check_formats(options, &config)?;

    let branch = options
        .branch
        .as_deref()
        .or_else(|| config.get("init.defaultbranch"))
        .filter(|name| !name.is_empty())
        .unwrap_or(DEFAULT_BRANCH);
    if !valid_branch(branch) {
        return Err(io::Error::other(format!(
            "invalid initial branch name: '{branch}'"
        )));
    }

    let shared = options
        .shared
        .as_deref()
        .or_else(|| config.get("core.sharedrepository"))
        .map(Shared::parse)
        .transpose()?
        .flatten();

    let template = template_dir(options, &config);
    if let Some(dir) = &template
        && !dir.as_os_str().is_empty()
        && (dir.join("config").exists() || dir.join("HEAD").exists())
    {
        return Err(io::Error::other(
            "templates with 'config' or 'HEAD' are not supported yet",
        ));
    }

    let (git_dir, already_canonical) = prepare_git_dir(options)?;
    let existing = git_dir.join("HEAD").exists();

    fs::create_dir_all(&git_dir)?;

    match template.as_deref() {
        None => install_embedded_templates(&git_dir, existing)?,
        Some(dir) if dir.as_os_str().is_empty() => {}
        Some(dir) if dir.is_dir() => copy_template_dir(dir, &git_dir)?,
        Some(dir) => eprintln!("warning: templates not found in {}", dir.display()),
    }

    if existing {
        for dir in ["objects/info", "objects/pack", "refs/heads", "refs/tags"] {
            fs::create_dir_all(git_dir.join(dir))?;
        }
    } else {
        for dir in [
            "objects",
            "objects/info",
            "objects/pack",
            "refs",
            "refs/heads",
            "refs/tags",
        ] {
            create_dir_if_missing(&git_dir.join(dir))?;
        }
    }

    if existing {
        if options.branch.is_some() {
            eprintln!("warning: re-init: ignored --initial-branch={branch}");
        }
        if let Some(shared) = shared.filter(|_| options.shared.is_some()) {
            apply_shared_on_reinit(&git_dir.join("config"), shared)?;
        }
    } else {
        let mut head = String::with_capacity(17 + branch.len());
        head.push_str("ref: refs/heads/");
        head.push_str(branch);
        head.push('\n');
        fs::write(git_dir.join("HEAD"), head)?;
        write_config(&git_dir, options, shared)?;
    }

    if let Some(shared) = shared {
        shared.apply(&git_dir)?;
    }

    if !options.quiet {
        let state = if existing {
            "Reinitialized existing"
        } else {
            "Initialized empty"
        };
        let kind = if shared.is_some() { "shared " } else { "" };
        let display_path = if already_canonical {
            git_dir
        } else {
            fs::canonicalize(&git_dir)?
        };
        println!(
            "{state} {kind}Git repository in {}/",
            display_path.display()
        );
    }

    Ok(())
}

#[inline]
fn create_dir_if_missing(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(err) => Err(err),
    }
}

fn parse_section_name(trimmed: &str) -> Option<&str> {
    let rest = trimmed.strip_prefix('[')?;
    let end = rest.find(']')?;
    let inside = rest[..end].trim();
    // Ensure nothing unexpected follows `]` except optional comment/whitespace.
    let trailing = rest[end + 1..].trim_start();
    if !trailing.is_empty() && !trailing.starts_with('#') && !trailing.starts_with(';') {
        return None;
    }
    inside.split_whitespace().next()
}

/// Updates `[core] sharedrepository` and ensures `[receive] denyNonFastforwards` exists
/// in a single scan without duplicating sections.
fn apply_shared_on_reinit(config_path: &Path, shared: Shared) -> io::Result<()> {
    let raw = match fs::read_to_string(config_path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(err),
    };

    let mut shared_line = String::with_capacity(28);
    shared_line.push_str("\tsharedrepository = ");
    shared.write_value(&mut shared_line);
    shared_line.push('\n');

    let mut lines: Vec<Cow<'_, str>> = Vec::with_capacity(raw.len() / 24 + 4);
    let mut current_section = "";
    let mut has_core_section = false;
    let mut has_core_shared = false;
    let mut has_receive_section = false;
    let mut has_deny_non_fast_forwards = false;
    let mut core_end_idx: Option<usize> = None;
    let mut receive_header_idx: Option<usize> = None;
    let mut changed = false;

    for line in raw.split_inclusive('\n') {
        let trimmed = line.trim();
        if let Some(section_name) = parse_section_name(trimmed) {
            if current_section == "core" && core_end_idx.is_none() {
                core_end_idx = Some(lines.len());
            }
            if section_name.eq_ignore_ascii_case("core") {
                has_core_section = true;
                current_section = "core";
            } else if section_name.eq_ignore_ascii_case("receive") {
                has_receive_section = true;
                if receive_header_idx.is_none() {
                    receive_header_idx = Some(lines.len());
                }
                current_section = "receive";
            } else {
                current_section = "other";
            }
            lines.push(Cow::Borrowed(line));
            continue;
        }

        if let Some((key, _val)) = trimmed.split_once('=') {
            let key = key.trim();
            if current_section == "core" && key.eq_ignore_ascii_case("sharedrepository") {
                has_core_shared = true;
                if line != shared_line {
                    changed = true;
                    lines.push(Cow::Owned(shared_line.clone()));
                } else {
                    lines.push(Cow::Borrowed(line));
                }
                continue;
            }
            if current_section == "receive" && key.eq_ignore_ascii_case("denynonfastforwards") {
                has_deny_non_fast_forwards = true;
            }
        }

        lines.push(Cow::Borrowed(line));
    }

    if current_section == "core" && core_end_idx.is_none() {
        core_end_idx = Some(lines.len());
    }

    if !raw.is_empty()
        && !raw.ends_with('\n')
        && let Some(last) = lines.last_mut()
    {
        last.to_mut().push('\n');
        changed = true;
    }

    if !has_core_shared {
        changed = true;
        let insert_at = core_end_idx.unwrap_or(lines.len());
        if !has_core_section {
            lines.insert(insert_at, Cow::Borrowed("[core]\n"));
            lines.insert(insert_at + 1, Cow::Owned(shared_line));
            if let Some(idx) = receive_header_idx.as_mut()
                && *idx >= insert_at
            {
                *idx += 2;
            }
        } else {
            lines.insert(insert_at, Cow::Owned(shared_line));
            if let Some(idx) = receive_header_idx.as_mut()
                && *idx >= insert_at
            {
                *idx += 1;
            }
        }
    }

    if !has_receive_section {
        changed = true;
        lines.push(Cow::Borrowed("[receive]\n"));
        lines.push(Cow::Borrowed("\tdenyNonFastforwards = true\n"));
    } else if !has_deny_non_fast_forwards {
        changed = true;
        let insert_at = receive_header_idx.map_or(lines.len(), |i| i + 1);
        lines.insert(insert_at, Cow::Borrowed("\tdenyNonFastforwards = true\n"));
    }

    if changed {
        let mut out = String::with_capacity(raw.len() + 64);
        for piece in lines {
            out.push_str(&piece);
        }
        fs::write(config_path, out)?;
    }

    Ok(())
}

fn check_formats(options: &Options, config: &Config) -> io::Result<()> {
    let object = options
        .object_format
        .as_deref()
        .or_else(|| config.get("init.defaultobjectformat"));
    let refs = options
        .ref_format
        .as_deref()
        .or_else(|| config.get("init.defaultrefformat"));

    if let Some(name) = object.filter(|name| *name != "sha1") {
        return Err(io::Error::other(format!(
            "object format '{name}' is not supported yet"
        )));
    }
    if let Some(name) = refs.filter(|name| *name != "files") {
        return Err(io::Error::other(format!(
            "ref format '{name}' is not supported yet"
        )));
    }

    Ok(())
}

/// Returns `(git_dir, is_canonical)`.
fn prepare_git_dir(options: &Options) -> io::Result<(PathBuf, bool)> {
    let root = options.directory.as_deref().unwrap_or(Path::new("."));

    if options.bare {
        if options.separate_git_dir.is_some() {
            return Err(io::Error::other(
                "--separate-git-dir and --bare cannot be used together",
            ));
        }
        return Ok((root.to_path_buf(), false));
    }

    let dot_git = root.join(".git");
    let linked = read_git_file(&dot_git)?;

    let Some(target) = &options.separate_git_dir else {
        return match linked {
            Some((path, is_canon)) => Ok((path, is_canon)),
            None => Ok((dot_git, false)),
        };
    };

    fs::create_dir_all(root)?;
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let old = linked
        .map(|(p, _)| p)
        .or_else(|| dot_git.is_dir().then(|| dot_git.clone()));

    if let Some(old) = old
        && !same_file_or_dir(&old, target)
    {
        if target.exists() && fs::read_dir(target)?.next().is_some() {
            return Err(io::Error::other(format!(
                "{} already exists and is not empty",
                target.display()
            )));
        }
        move_dir_or_file(&old, target)?;
    }

    fs::create_dir_all(target)?;
    let target = fs::canonicalize(target)?;
    fs::write(&dot_git, format!("gitdir: {}\n", target.display()))?;

    Ok((target, true))
}

fn same_file_or_dir(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}

#[inline]
fn is_cross_device(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::CrossesDevices || cfg!(unix) && err.raw_os_error() == Some(18)
}

fn move_dir_or_file(src: &Path, dst: &Path) -> io::Result<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(err) if is_cross_device(&err) => {
            copy_recursive(src, dst)?;
            let meta = fs::symlink_metadata(src)?;
            if meta.is_dir() {
                fs::remove_dir_all(src)?;
            } else {
                fs::remove_file(src)?;
            }
            Ok(())
        }
        Err(err) => Err(err),
    }
}

fn copy_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        if let Some(parent) = dst.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        #[cfg(unix)]
        {
            symlink(fs::read_link(src)?, dst)?;
            return Ok(());
        }
        #[cfg(not(unix))]
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "copying symlinks is not supported on this platform",
            ));
        }
    }

    if meta.is_dir() {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_recursive(&entry.path(), &dst.join(entry.file_name()))?;
        }
        #[cfg(unix)]
        {
            let mode = meta.permissions().mode() & 0o7777;
            fs::set_permissions(dst, fs::Permissions::from_mode(mode))?;
        }
        return Ok(());
    }

    if let Some(parent) = dst.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::copy(src, dst)?;
    #[cfg(unix)]
    {
        let mode = meta.permissions().mode() & 0o7777;
        fs::set_permissions(dst, fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

/// Returns `(resolved_path, is_canonical)`.
fn read_git_file(path: &Path) -> io::Result<Option<(PathBuf, bool)>> {
    if !path.is_file() {
        return Ok(None);
    }

    let text = fs::read_to_string(path)?;
    let target = text
        .strip_prefix("gitdir: ")
        .map(|rest| rest.trim_end_matches(['\r', '\n']))
        .filter(|rest| !rest.is_empty())
        .ok_or_else(|| io::Error::other(format!("invalid gitfile format: {}", path.display())))?;

    let resolved = path.parent().unwrap_or(Path::new(".")).join(target);
    match fs::canonicalize(&resolved) {
        Ok(p) => Ok(Some((p, true))),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Some((resolved, false))),
        Err(err) => Err(err),
    }
}

fn write_config(git_dir: &Path, options: &Options, shared: Option<Shared>) -> io::Result<()> {
    let path = git_dir.join("config");
    let bare = options.bare;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)?;

    let filemode = supports_filemode(&file)?;
    let mut config = String::with_capacity(224);
    let _ = write!(
        config,
        "[core]\n\trepositoryformatversion = 0\n\tfilemode = {filemode}\n\tbare = {bare}\n"
    );
    if !bare {
        config.push_str("\tlogallrefupdates = true\n");
    }
    if !supports_symlinks(git_dir) {
        config.push_str("\tsymlinks = false\n");
    }
    if git_dir.join("CoNfIg").exists() {
        config.push_str("\tignorecase = true\n");
    }
    if cfg!(target_os = "macos") {
        config.push_str("\tprecomposeunicode = true\n");
    }
    if let Some(shared) = shared {
        shared.write_config(&mut config);
    }

    file.write_all(config.as_bytes())
}

#[cfg(unix)]
fn supports_filemode(file: &fs::File) -> io::Result<bool> {
    let original = file.metadata()?.permissions();
    let mut changed = original.clone();
    changed.set_mode(original.mode() ^ 0o100);

    let probe_result = file
        .set_permissions(changed.clone())
        .and_then(|()| Ok(file.metadata()?.permissions().mode() == changed.mode()));

    file.set_permissions(original)?;
    probe_result
}

#[cfg(not(unix))]
#[inline]
fn supports_filemode(_file: &fs::File) -> io::Result<bool> {
    Ok(false)
}

fn supports_symlinks(git_dir: &Path) -> bool {
    let link = git_dir.join("symlink-test");

    #[cfg(unix)]
    let made = symlink("config", &link).is_ok();
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file("config", &link).is_ok();
    #[cfg(not(any(unix, windows)))]
    let made = false;

    if made {
        let _ = fs::remove_file(link);
    }
    made
}

#[derive(Clone, Copy)]
enum Shared {
    Group,
    Everybody,
    Exact(u32),
}

impl Shared {
    fn parse(value: &str) -> io::Result<Option<Self>> {
        let shared = match value {
            "umask" | "false" | "no" | "off" | "0" => None,
            "group" | "true" | "yes" | "on" | "1" => Some(Self::Group),
            "all" | "world" | "everybody" | "2" => Some(Self::Everybody),
            _ => match u32::from_str_radix(value, 8) {
                Ok(mode) if mode & 0o600 == 0o600 => Some(Self::Exact(mode & 0o666)),
                _ => {
                    return Err(io::Error::other(format!(
                        "invalid value for shared repository: '{value}'"
                    )));
                }
            },
        };
        Ok(shared)
    }

    fn write_value(self, out: &mut String) {
        match self {
            Self::Group => out.push('1'),
            Self::Everybody => out.push('2'),
            Self::Exact(mode) => {
                let _ = write!(out, "0{mode:o}");
            }
        }
    }

    fn write_config(self, out: &mut String) {
        out.push_str("\tsharedrepository = ");
        self.write_value(out);
        out.push_str("\n[receive]\n\tdenyNonFastforwards = true\n");
    }

    #[cfg(unix)]
    fn apply(self, path: &Path) -> io::Result<()> {
        let metadata = fs::symlink_metadata(path)?;
        if metadata.is_symlink() {
            return Ok(());
        }

        let old = metadata.permissions().mode() & 0o7777;
        let mut bits = match self {
            Self::Group => 0o660,
            Self::Everybody => 0o664,
            Self::Exact(mode) => mode,
        };
        if old & 0o200 == 0 {
            bits &= !0o222;
        }
        if old & 0o100 != 0 {
            bits |= (bits & 0o444) >> 2;
        }

        let mut new = match self {
            Self::Exact(_) => (old & !0o777) | bits,
            _ => old | bits,
        };
        if metadata.is_dir() {
            new |= (new & 0o444) >> 2;
            new |= 0o2000;
        }

        if new != old {
            let mut permissions = metadata.permissions();
            permissions.set_mode(new);
            fs::set_permissions(path, permissions)?;
        }
        if metadata.is_dir() {
            for entry in fs::read_dir(path)? {
                self.apply(&entry?.path())?;
            }
        }

        Ok(())
    }

    #[cfg(not(unix))]
    #[inline]
    fn apply(self, _path: &Path) -> io::Result<()> {
        Ok(())
    }
}

fn valid_branch(name: &str) -> bool {
    !name.starts_with('-')
        && !name.eq_ignore_ascii_case("HEAD")
        && name != "@"
        && !name.ends_with('.')
        && !name.contains("..")
        && !name.contains("@{")
        && !name
            .chars()
            .any(|c| c.is_ascii_control() || " ~^:?*[\\".contains(c))
        && name
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
}

fn template_dir(options: &Options, config: &Config) -> Option<PathBuf> {
    options
        .template
        .clone()
        .or_else(|| env::var_os("SONICGIT_TEMPLATE_DIR").map(PathBuf::from))
        .or_else(|| env::var_os("GIT_TEMPLATE_DIR").map(PathBuf::from))
        .or_else(|| config.get("init.templatedir").map(config::expand_home))
        .or_else(|| {
            let sys = Path::new(SYSTEM_TEMPLATE_DIR);
            sys.is_dir().then(|| sys.to_path_buf())
        })
}

fn install_embedded_templates(git_dir: &Path, existing: bool) -> io::Result<()> {
    let info_dir = git_dir.join("info");
    let hooks_dir = git_dir.join("hooks");
    if existing {
        fs::create_dir_all(&info_dir)?;
        fs::create_dir_all(&hooks_dir)?;
    } else {
        create_dir_if_missing(&info_dir)?;
        create_dir_if_missing(&hooks_dir)?;
    }

    create_file_bytes(
        &git_dir.join("description"),
        TEMPLATE_DESCRIPTION.as_bytes(),
        false,
    )?;
    create_file_bytes(
        &info_dir.join("exclude"),
        TEMPLATE_INFO_EXCLUDE.as_bytes(),
        false,
    )?;

    for &(name, content) in HOOK_TEMPLATES {
        create_file_bytes(&hooks_dir.join(name), content.as_bytes(), true)?;
    }

    Ok(())
}

/// Creates a file unless it already exists (`O_CREAT | O_EXCL`).
/// Defaults to non-world-writable modes even under a permissive umask.
#[cfg_attr(not(unix), allow(unused_variables))]
fn open_new_file(path: &Path, executable: bool) -> io::Result<Option<fs::File>> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(if executable { 0o755 } else { 0o644 });
    match options.open(path) {
        Ok(file) => Ok(Some(file)),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Ok(None),
        Err(err) => Err(err),
    }
}

fn create_file_bytes(path: &Path, content: &[u8], executable: bool) -> io::Result<()> {
    if let Some(mut file) = open_new_file(path, executable)? {
        file.write_all(content)?;
    }
    Ok(())
}

fn copy_template_dir(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;

    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_name = entry.file_name();
        if file_name.to_string_lossy().starts_with('.') {
            continue;
        }

        let file_type = entry.file_type()?;
        let src_path = entry.path();
        let dst_path = dst.join(file_name);

        if file_type.is_dir() {
            copy_template_dir(&src_path, &dst_path)?;
        } else if dst_path.symlink_metadata().is_ok() {
            continue;
        } else if file_type.is_symlink() {
            #[cfg(unix)]
            symlink(fs::read_link(&src_path)?, &dst_path)?;
            #[cfg(not(unix))]
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "copying template symlinks is not supported on this platform",
            ));
        } else {
            #[cfg(unix)]
            let executable = entry.metadata()?.permissions().mode() & 0o111 != 0;
            #[cfg(not(unix))]
            let executable = false;
            if let Some(mut dst_file) = open_new_file(&dst_path, executable)? {
                let mut src_file = fs::File::open(&src_path)?;
                io::copy(&mut src_file, &mut dst_file)?;
            }
        }
    }

    Ok(())
}
