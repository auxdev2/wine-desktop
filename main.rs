//! wine-desktop: put the Windows programs inside a Wine prefix on your desktop.
//!
//! Wine installs an application into a prefix and writes nothing to the
//! freedesktop menu, so those programs only ever start by hunting for an .exe
//! in a file manager. This tool walks the prefix, finds the real applications,
//! takes an icon when the program carries one, and writes a wrapper plus a
//! `.desktop` entry for each.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_DEPTH: usize = 4;

const USAGE: &str = "\
wine-desktop - add the programs inside a Wine prefix to your application menu

USAGE:
    wine-desktop [OPTIONS] [PREFIX]

ARGS:
    <PREFIX>    Wine prefix to scan (default: $WINEPREFIX, then ~/.wine)

OPTIONS:
    -n, --dry-run    Show what would be created without writing anything
    -l, --list       Only list the programs found
    -h, --help       Print this help
    -V, --version    Print the version
";

/// Folders inside a prefix that never hold an application a person starts.
const SKIP_DIRS: &[&str] = &[
    "windows",
    "common files",
    "internet explorer",
    "windows nt",
    "uninstall information",
    "installshield installation information",
    "microsoft",
    "microsoft.net",
    "temp",
    "tmp",
];

/// Executables that are part of installing or maintaining an application.
const SKIP_EXES: &[&str] = &[
    "unins000", "unins001", "uninstall", "setup", "install", "installer", "update",
    "updater", "vcredist", "dxsetup", "dxwebsetup", "dotnet", "redist", "crashpad",
    "crashreport", "crashhandler", "unitycrashhandler64", "unitycrashhandler32",
    "notification_helper", "helper", "launcher_helper", "elevate", "register",
];

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        print!("{USAGE}");
        return Ok(());
    }
    if args.iter().any(|arg| arg == "-V" || arg == "--version") {
        println!("wine-desktop {VERSION}");
        return Ok(());
    }

    let mut prefix: Option<PathBuf> = None;
    let mut dry_run = false;
    let mut list_only = false;
    for arg in &args {
        match arg.as_str() {
            "-n" | "--dry-run" => dry_run = true,
            "-l" | "--list" => list_only = true,
            other if other.starts_with('-') => {
                return Err(format!("unknown option: {other}\n\n{USAGE}"));
            }
            other => prefix = Some(expand_home(other)),
        }
    }

    let prefix = match prefix {
        Some(path) => path,
        None => default_prefix()?,
    };
    if !prefix.is_dir() {
        return Err(format!("{} is not a Wine prefix", prefix.display()));
    }

    let mut programs = find_programs(&prefix);
    programs.sort_by(|a, b| display_name(a).cmp(&display_name(b)));
    programs.dedup_by(|a, b| display_name(a) == display_name(b));

    if programs.is_empty() {
        println!("No Windows programs found in {}", prefix.display());
        return Ok(());
    }

    println!("Found {} program(s) in {}:\n", programs.len(), prefix.display());
    for program in &programs {
        println!("  {:<28} {}", display_name(program), program.display());
    }
    if list_only {
        return Ok(());
    }

    println!();
    let mut failures = 0;
    for program in &programs {
        match install(program, &prefix, dry_run) {
            Ok(entry) => {
                let verb = if dry_run { "would write" } else { "created" };
                println!("  {verb} {}", entry.display());
            }
            Err(message) => {
                failures += 1;
                println!("  skipped {}: {message}", program.display());
            }
        }
    }
    if failures > 0 {
        return Err(format!("{failures} program(s) could not be added"));
    }
    Ok(())
}

fn default_prefix() -> Result<PathBuf, String> {
    if let Some(prefix) = env::var_os("WINEPREFIX") {
        return Ok(PathBuf::from(prefix));
    }
    let home = home_dir().ok_or("HOME is not set")?;
    Ok(home.join(".wine"))
}

fn install(program: &Path, prefix: &Path, dry_run: bool) -> Result<PathBuf, String> {
    let home = home_dir().ok_or("HOME is not set")?;
    let bin_dir = home.join(".local/bin");
    let apps_dir = home.join(".local/share/applications");
    let icon_dir = home.join(".local/share/icons/hicolor/256x256/apps");

    let name = display_name(program);
    let slug = slugify(&name);
    if slug.is_empty() {
        return Err("could not derive a name".to_string());
    }
    let wrapper = bin_dir.join(&slug);
    let desktop = apps_dir.join(format!("{slug}.desktop"));

    if dry_run {
        return Ok(desktop);
    }

    fs::create_dir_all(&bin_dir).map_err(|e| format!("cannot create {}: {e}", bin_dir.display()))?;
    fs::create_dir_all(&apps_dir).map_err(|e| format!("cannot create {}: {e}", apps_dir.display()))?;

    let icon_name = match icon_for(program, &icon_dir, &slug) {
        Ok(Some(icon)) => icon,
        _ => "wine".to_string(),
    };

    let directory = program.parent().ok_or("the program has no folder")?;
    let prefix_line = if is_default_prefix(prefix) {
        String::new()
    } else {
        format!("export WINEPREFIX=\"{}\"\n", prefix.display())
    };
    let wrapper_body = format!(
        "#!/bin/sh\n{prefix}cd \"{dir}\" || exit 1\nexec wine \"{exe}\" \"$@\"\n",
        prefix = prefix_line,
        dir = directory.display(),
        exe = program.display()
    );
    fs::write(&wrapper, wrapper_body).map_err(|e| format!("cannot write the wrapper: {e}"))?;
    make_executable(&wrapper)?;

    let desktop_body = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={name}\n\
         Comment=Windows application (Wine)\n\
         Exec={exec}\n\
         Path={path}\n\
         Icon={icon}\n\
         Terminal=false\n\
         Categories=Utility;\n\
         StartupNotify=true\n",
        name = name,
        exec = wrapper.display(),
        path = directory.display(),
        icon = icon_name
    );
    fs::write(&desktop, desktop_body).map_err(|e| format!("cannot write the entry: {e}"))?;

    Ok(desktop)
}

fn is_default_prefix(prefix: &Path) -> bool {
    match home_dir() {
        Some(home) => prefix == home.join(".wine"),
        None => true,
    }
}

/// Try to pull the program's own icon out of the executable.
fn icon_for(program: &Path, icon_dir: &Path, slug: &str) -> Result<Option<String>, String> {
    let temp = env::temp_dir().join(format!("wine-desktop-{}.ico", std::process::id()));
    let extracted = Command::new("wrestool")
        .args(["-x", "-t", "14"])
        .arg(program)
        .stderr(Stdio::null())
        .output();

    let output = match extracted {
        Ok(output) if output.status.success() && !output.stdout.is_empty() => output,
        _ => {
            let _ = fs::remove_file(&temp);
            return Ok(None);
        }
    };

    fs::write(&temp, &output.stdout).map_err(|e| format!("cannot write the icon: {e}"))?;
    fs::create_dir_all(icon_dir).map_err(|e| format!("cannot create {}: {e}", icon_dir.display()))?;
    let target = icon_dir.join(format!("{slug}.png"));
    let converted = Command::new("magick")
        .arg(&temp)
        .arg(&target)
        .stderr(Stdio::null())
        .status();
    let _ = fs::remove_file(&temp);

    match converted {
        Ok(status) if status.success() => Ok(Some(slug.to_string())),
        _ => {
            let _ = fs::remove_file(&target);
            Ok(None)
        }
    }
}

fn find_programs(prefix: &Path) -> Vec<PathBuf> {
    let mut programs = Vec::new();
    for folder in ["Program Files", "Program Files (x86)"] {
        let root = prefix.join("drive_c").join(folder);
        if root.is_dir() {
            walk(&root, 0, &mut programs);
        }
    }
    programs
}

fn walk(root: &Path, depth: usize, programs: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH {
        return;
    }
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_lowercase();
            if SKIP_DIRS.contains(&name.as_str()) || name.starts_with('.') {
                continue;
            }
            walk(&path, depth + 1, programs);
        } else if is_application(&path) {
            programs.push(path);
        }
    }
}

fn is_application(path: &Path) -> bool {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_lowercase();
    if extension != "exe" {
        return false;
    }
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_lowercase();
    if SKIP_EXES.iter().any(|skip| stem == *skip || stem.starts_with(skip)) {
        return false;
    }
    true
}

fn display_name(program: &Path) -> String {
    let stem = program
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("Program");
    let mut parts: Vec<String> = Vec::new();
    for chunk in stem.split(['-', '_', '.', ' ']) {
        if chunk.is_empty() {
            continue;
        }
        let lower = chunk.to_lowercase();
        if lower == "x64" || lower == "x86" || lower == "win64" || lower == "win32" {
            continue;
        }
        if chunk.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let mut chars = chunk.chars();
        if let Some(first) = chars.next() {
            parts.push(format!("{}{}", first.to_uppercase(), chars.as_str()));
        }
    }
    if parts.is_empty() {
        stem.to_string()
    } else {
        parts.join(" ")
    }
}

fn slugify(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn make_executable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path)
            .map_err(|e| format!("cannot read permissions: {e}"))?
            .permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).map_err(|e| format!("cannot set permissions: {e}"))?;
    }
    Ok(())
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

fn expand_home(value: &str) -> PathBuf {
    match home_dir() {
        Some(home) => {
            if let Some(rest) = value.strip_prefix("~/") {
                home.join(rest)
            } else if value == "~" {
                home
            } else {
                PathBuf::from(value)
            }
        }
        None => PathBuf::from(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installer_executables_are_not_applications() {
        assert!(!is_application(Path::new("/x/unins000.exe")));
        assert!(!is_application(Path::new("/x/setup.exe")));
        assert!(!is_application(Path::new("/x/vcredist_x64.exe")));
        assert!(!is_application(Path::new("/x/UnityCrashHandler64.exe")));
        assert!(is_application(Path::new("/x/Notepad++.exe")));
        assert!(is_application(Path::new("/x/game.EXE")));
        assert!(!is_application(Path::new("/x/readme.txt")));
    }

    #[test]
    fn names_lose_version_noise_and_architecture() {
        assert_eq!(display_name(Path::new("/x/Notepad++.exe")), "Notepad++");
        assert_eq!(display_name(Path::new("/x/my_app-x64.exe")), "My App");
        assert_eq!(display_name(Path::new("/x/Game-1.2.3.exe")), "Game");
    }

    #[test]
    fn slugs_are_lowercase_and_plain() {
        assert_eq!(slugify("Notepad++"), "notepad");
        assert_eq!(slugify("My Game 2"), "mygame2");
    }

    #[test]
    fn a_walk_finds_apps_and_skips_installers_and_system_folders() {
        let root = env::temp_dir().join(format!("wine-desktop-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let programs = root.join("drive_c/Program Files");
        fs::create_dir_all(programs.join("SomeApp")).unwrap();
        fs::create_dir_all(programs.join("Common Files")).unwrap();
        fs::create_dir_all(programs.join("SomeApp/redist")).unwrap();
        fs::write(programs.join("SomeApp/SomeApp.exe"), b"x").unwrap();
        fs::write(programs.join("SomeApp/unins000.exe"), b"x").unwrap();
        fs::write(programs.join("Common Files/helper.exe"), b"x").unwrap();
        fs::write(programs.join("SomeApp/redist/setup.exe"), b"x").unwrap();

        let found = find_programs(&root);
        assert_eq!(found.len(), 1);
        assert!(found[0].ends_with("SomeApp.exe"));
        let _ = fs::remove_dir_all(&root);
    }
}
