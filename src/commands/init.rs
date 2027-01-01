use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{self, Command};

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink};

use crate::fallback;

const TEMPLATE_DESCRIPTION: &str = include_str!("../../templates/description");
const TEMPLATE_INFO_EXCLUDE: &str = include_str!("../../templates/info/exclude");
const SYSTEM_TEMPLATE_DIR: &str = "/usr/share/sonicgit-core/templates";

// If any of these are set, init behaves differently, so Git handles it
const GIT_ENV: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_CONFIG",
    "GIT_DEFAULT_HASH",
    "GIT_DEFAULT_REF_FORMAT",
];
const GIT_SETTINGS: [&str; 3] = [
    "core.sharedRepository",
    "init.defaultObjectFormat",
    "init.defaultRefFormat",
];

const HOOK_TEMPLATES: &[(&str, &str)] = &[
    (
        "applypatch-msg.sample",
        include_str!("../../templates/hooks/applypatch-msg.sample"),
    ),
    (
        "commit-msg.sample",
        include_str!("../../templates/hooks/commit-msg.sample"),
    ),
    (
        "fsmonitor-watchman.sample",
        include_str!("../../templates/hooks/fsmonitor-watchman.sample"),
    ),
    (
        "post-update.sample",
        include_str!("../../templates/hooks/post-update.sample"),
    ),
    (
        "pre-applypatch.sample",
        include_str!("../../templates/hooks/pre-applypatch.sample"),
    ),
    (
        "pre-commit.sample",
        include_str!("../../templates/hooks/pre-commit.sample"),
    ),
    (
        "pre-merge-commit.sample",
        include_str!("../../templates/hooks/pre-merge-commit.sample"),
    ),
    (
        "prepare-commit-msg.sample",
        include_str!("../../templates/hooks/prepare-commit-msg.sample"),
    ),
    (
        "pre-push.sample",
        include_str!("../../templates/hooks/pre-push.sample"),
    ),
    (
        "pre-rebase.sample",
        include_str!("../../templates/hooks/pre-rebase.sample"),
    ),
    (
        "pre-receive.sample",
        include_str!("../../templates/hooks/pre-receive.sample"),
    ),
    (
        "push-to-checkout.sample",
        include_str!("../../templates/hooks/push-to-checkout.sample"),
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

pub fn run() {
    let git_dir = Path::new(".git");
    let has_options = env::args_os().len() > 2;

    if has_options
        || git_dir.exists()
        || GIT_ENV.iter().any(|name| env::var_os(name).is_some())
        || GIT_SETTINGS
            .iter()
            .any(|key| git_config(&["--get", key]).is_some())
    {
        fallback::run();
    }

    // With no default branch set, let Git choose it and print its hint
    let Some(branch) = git_config(&["--get", "init.defaultBranch"]).filter(|b| valid_branch(b))
    else {
        fallback::run();
    };

    // Git merges a template's config and HEAD into the repo, so leave that to Git
    let template = template_dir();
    if template.as_deref().is_some_and(|dir| {
        !dir.as_os_str().is_empty() && (dir.join("config").exists() || dir.join("HEAD").exists())
    }) {
        fallback::run();
    }

    if let Err(err) = init_repository(git_dir, &branch, template.as_deref()) {
        eprintln!("fatal: failed to initialize repository: {err}");
        process::exit(128);
    }

    if let Ok(abs_git_dir) = fs::canonicalize(git_dir) {
        println!(
            "Initialized empty Git repository in {}/",
            abs_git_dir.display()
        );
    }
}

// Runs from "/" so a surrounding repo's config is ignored, as `git init` does
fn git_config(args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("config")
        .args(args)
        .current_dir("/")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout);
    Some(value.trim_end_matches('\n').to_string())
}

fn valid_branch(name: &str) -> bool {
    Command::new("git")
        .args(["check-ref-format", &format!("refs/heads/{name}")])
        .status()
        .is_ok_and(|status| status.success())
}

// None means "use the built-in templates"
fn template_dir() -> Option<PathBuf> {
    env::var_os("SONICGIT_TEMPLATE_DIR")
        .or_else(|| env::var_os("GIT_TEMPLATE_DIR"))
        .map(PathBuf::from)
        .or_else(|| git_config(&["--type=path", "--get", "init.templateDir"]).map(PathBuf::from))
        .or_else(|| Some(PathBuf::from(SYSTEM_TEMPLATE_DIR)).filter(|dir| dir.is_dir()))
}

fn init_repository(git_dir: &Path, branch: &str, template: Option<&Path>) -> io::Result<()> {
    fs::create_dir_all(git_dir)?;

    match template {
        None => install_embedded_templates(git_dir)?,
        Some(dir) if dir.as_os_str().is_empty() => {} // empty means no templates
        Some(dir) if dir.is_dir() => copy_template_dir(dir, git_dir)?,
        Some(dir) => eprintln!("warning: templates not found in {}", dir.display()),
    }

    for dir in ["objects/info", "objects/pack", "refs/heads", "refs/tags"] {
        fs::create_dir_all(git_dir.join(dir))?;
    }

    fs::write(git_dir.join("HEAD"), format!("ref: refs/heads/{branch}\n"))?;

    let filemode = cfg!(unix);
    let config = format!(
        "[core]\n\trepositoryformatversion = 0\n\tfilemode = {filemode}\n\tbare = false\n\tlogallrefupdates = true\n"
    );
    fs::write(git_dir.join("config"), config)
}

fn install_embedded_templates(git_dir: &Path) -> io::Result<()> {
    fs::create_dir_all(git_dir.join("info"))?;
    fs::create_dir_all(git_dir.join("hooks"))?;

    let description = git_dir.join("description");
    create_file(&description, TEMPLATE_DESCRIPTION.as_bytes(), false)?;
    let exclude = git_dir.join("info/exclude");
    create_file(&exclude, TEMPLATE_INFO_EXCLUDE.as_bytes(), false)?;

    for (name, content) in HOOK_TEMPLATES {
        let hook_path = git_dir.join("hooks").join(name);
        create_file(&hook_path, content.as_bytes(), true)?;
    }

    Ok(())
}

// Like Git: never overwrite, and let the user's umask trim the permissions
#[cfg_attr(not(unix), allow(unused_variables))]
fn create_file(path: &Path, content: &[u8], executable: bool) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(if executable { 0o777 } else { 0o666 });
    options.open(path)?.write_all(content)
}

fn copy_template_dir(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;

    for entry in fs::read_dir(src)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue; // Git skips dotfiles
        }

        let file_type = entry.file_type()?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());

        if file_type.is_dir() {
            copy_template_dir(&src_path, &dst_path)?;
        } else if dst_path.symlink_metadata().is_ok() {
            continue;
        } else if file_type.is_symlink() {
            #[cfg(unix)]
            symlink(fs::read_link(&src_path)?, &dst_path)?;
        } else {
            #[cfg(unix)]
            let executable = entry.metadata()?.permissions().mode() & 0o111 != 0;
            #[cfg(not(unix))]
            let executable = false;
            create_file(&dst_path, &fs::read(&src_path)?, executable)?;
        }
    }

    Ok(())
}
