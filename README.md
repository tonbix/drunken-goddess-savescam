# Drunken Goddess Reflux — External Save Manager

Standalone cross-platform (Linux & Windows) save manager for **Drunken Goddess Reflux** (Steam AppID `4150720`).

## Features

- **Zero runtime dependencies**: single self-contained executable with bundled SQLite (`rusqlite`) and a built-in UE 5.8 GVAS parser.
- **Memory & error safety**: compiled with `#![forbid(unsafe_code)]` and `#![deny(clippy::unwrap_used, clippy::expect_used)]`.
- **Game process guard**: detects running `PUKEY_GODDESS_SHOT_TRICK.exe` / `PUKEY_GODDESS_SHOT_TRICK-Win64-Shipping.exe` processes on startup (allowing you to continue in backup-only mode with a warning) and strictly blocks save restores until the game is closed.
- **Cross-platform path detection**:
  - **Windows**: `%USERPROFILE%\AppData\LocalLow\AllianceArts\PUKEY_GODDESS_SHOT_TRICK`
  - **Linux (Steam / Proton)**: scans standard Steam installations and `libraryfolders.vdf` for `compatdata/4150720`
  - Manual path override persisted in SQLite if needed.
- **Safe backups & restores**:
  - Stores copies in `./saves/` and parsed metadata in `./savescam.db` next to the binary.
  - SHA-256 deduplication and `[ACTIVE]` slot detection.
  - Integrity check before restoring + automatic safety backup of unsaved live progress before overwriting.

## Usage

Run the binary directly to open the full-screen TUI:

```bash
./drunken-goddess-savescam
```

### Keybindings

- `↑` / `↓` or `j` / `k` — Navigate backups (live stats update on the right panel)
- `b` — Backup current `GameData.sav`
- `Enter` or `l` — Load / Restore selected backup
- `e` — Edit note on selected backup
- `d` or `Delete` — Delete selected backup
- `r` — Refresh live save status and backup list
- `p` — Change game save directory
- `q` or `Esc` — Quit

Optional flags:

```text
--save-dir <PATH>   Override the game's live save directory
--data-dir <PATH>   Override where saves/ and savescam.db are stored
-h, --help          Show help
```

> **Steam Cloud note:** If Steam Cloud is enabled and prompts about a sync conflict after restoring an older save, choose **Local Files**.

## Building from Source

Linux:
```bash
cargo build --release
```

Windows (cross-compiling from Linux with MinGW-w64):
```bash
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```
