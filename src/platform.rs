#[cfg(target_os = "linux")]
use std::collections::HashSet;
use std::env;
#[cfg(target_os = "linux")]
use std::fs;
use std::path::{Path, PathBuf};

pub const STEAM_APP_ID: &str = "4150720";
pub const SAVE_FILENAME: &str = "GameData.sav";
pub const GAME_TITLE: &str = "Drunken Goddess Reflux";

const GAME_EXE_LOWER: &[&str] = &[
    "pukey_goddess_shot_trick.exe",
    "pukey_goddess_shot_trick-win64-shipping.exe",
];

/// Linux `/proc/<pid>/comm` is truncated to 15 bytes.
#[cfg(target_os = "linux")]
const LINUX_COMM_PREFIX_LOWER: &str = "pukey_goddess_s";

pub fn platform_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else {
        env::consts::OS
    }
}

/// Returns the directory where this executable resides (falls back to current working directory).
pub fn executable_dir() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .or_else(|| env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Attempts to locate the live game save directory for the current platform.
pub fn detect_save_dir() -> Option<PathBuf> {
    let candidates = candidate_save_dirs();

    // Prefer a directory that already contains GameData.sav.
    if let Some(found) = candidates.iter().find(|dir| dir.join(SAVE_FILENAME).is_file()) {
        return Some(found.clone());
    }

    // Otherwise return the first existing directory.
    candidates.into_iter().find(|dir| dir.is_dir())
}

fn candidate_save_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    #[cfg(target_os = "windows")]
    {
        if let Some(user_profile) = env::var_os("USERPROFILE") {
            dirs.push(
                PathBuf::from(user_profile)
                    .join("AppData")
                    .join("LocalLow")
                    .join("AllianceArts")
                    .join("PUKEY_GODDESS_SHOT_TRICK"),
            );
        }
        if let Some(local_app_data) = env::var_os("LOCALAPPDATA") {
            let local_path = PathBuf::from(local_app_data);
            if let Some(app_data) = local_path.parent() {
                dirs.push(
                    app_data
                        .join("LocalLow")
                        .join("AllianceArts")
                        .join("PUKEY_GODDESS_SHOT_TRICK"),
                );
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Some(home) = env::var_os("HOME") {
            let home_path = PathBuf::from(home);
            let steam_roots = [
                home_path.join(".local/share/Steam"),
                home_path.join(".steam/steam"),
                home_path.join(".steam/root"),
                home_path.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
            ];

            let mut library_roots = Vec::new();
            let mut seen = HashSet::new();

            for root in steam_roots {
                if root.is_dir() {
                    if seen.insert(root.clone()) {
                        library_roots.push(root.clone());
                    }
                    let vdf = root.join("steamapps/libraryfolders.vdf");
                    for extra in parse_steam_library_folders(&vdf) {
                        if seen.insert(extra.clone()) {
                            library_roots.push(extra);
                        }
                    }
                }
            }

            for lib in library_roots {
                dirs.push(
                    lib.join("steamapps")
                        .join("compatdata")
                        .join(STEAM_APP_ID)
                        .join("pfx")
                        .join("drive_c")
                        .join("users")
                        .join("steamuser")
                        .join("AppData")
                        .join("LocalLow")
                        .join("AllianceArts")
                        .join("PUKEY_GODDESS_SHOT_TRICK"),
                );
            }
        }
    }

    dirs
}

/// Parses Steam's `libraryfolders.vdf` to find additional Steam library root paths.
#[cfg(target_os = "linux")]
fn parse_steam_library_folders(vdf_path: &Path) -> Vec<PathBuf> {
    let Ok(contents) = fs::read_to_string(vdf_path) else {
        return Vec::new();
    };

    let mut paths = Vec::new();
    for line in contents.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("\"path\"") {
            let rest = rest.trim();
            if let Some(inner) = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                let unescaped = inner.replace("\\\\", "\\");
                if !unescaped.is_empty() {
                    paths.push(PathBuf::from(unescaped));
                }
            }
        }
    }
    paths
}

/// Returns descriptions of any currently running game processes.
pub fn find_running_game_processes() -> Result<Vec<String>, String> {
    #[cfg(target_os = "linux")]
    {
        find_running_processes_linux()
    }
    #[cfg(target_os = "windows")]
    {
        find_running_processes_windows()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Err(format!(
            "Process detection is not implemented for OS: {}",
            env::consts::OS
        ))
    }
}

#[cfg(target_os = "linux")]
fn find_running_processes_linux() -> Result<Vec<String>, String> {
    let my_pid = std::process::id();
    let entries = fs::read_dir("/proc").map_err(|e| format!("Failed to read /proc: {e}"))?;
    let mut matches = Vec::new();

    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(pid_str) = file_name.to_str() else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        if pid == my_pid {
            continue;
        }

        let proc_dir = entry.path();
        let cmdline_raw = fs::read(proc_dir.join("cmdline")).unwrap_or_default();
        let cmdline = String::from_utf8_lossy(&cmdline_raw)
            .replace('\0', " ")
            .trim()
            .to_owned();
        let cmdline_lower = cmdline.to_ascii_lowercase();

        let matched_exe = GAME_EXE_LOWER
            .iter()
            .find(|exe| cmdline_lower.contains(**exe));

        if let Some(exe) = matched_exe {
            matches.push(format!("PID {pid} ({exe})"));
            continue;
        }

        let comm = fs::read_to_string(proc_dir.join("comm")).unwrap_or_default();
        let comm_trimmed = comm.trim();
        if comm_trimmed
            .to_ascii_lowercase()
            .starts_with(LINUX_COMM_PREFIX_LOWER)
        {
            matches.push(format!("PID {pid} ({comm_trimmed})"));
        }
    }

    Ok(matches)
}

#[cfg(target_os = "windows")]
fn find_running_processes_windows() -> Result<Vec<String>, String> {
    use std::process::Command;

    let output = Command::new("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .output()
        .map_err(|e| format!("Failed to execute tasklist: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "tasklist exited with status: {}",
            output.status
        ));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut matches = Vec::new();

    for line in stdout.lines() {
        let mut fields = line.split("\",\"");
        let Some(first) = fields.next() else {
            continue;
        };
        let image_name = first.trim_start_matches('"').trim_end_matches('"');
        let image_lower = image_name.to_ascii_lowercase();
        if GAME_EXE_LOWER.iter().any(|exe| image_lower == *exe) {
            let pid = fields
                .next()
                .map(|s| s.trim_matches('"'))
                .unwrap_or("?");
            matches.push(format!("PID {pid} ({image_name})"));
        }
    }

    Ok(matches)
}
