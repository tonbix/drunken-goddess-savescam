# drunken-goddess-savescam

Simple external save manager (savescum tool) for **Drunken Goddess Reflux**.

Written in Rust with [Ratatui](https://ratatui.rs/) and bundled SQLite. It ships as a single standalone binary with no runtime dependencies and works on both Windows and Linux (Steam / Proton).

## What it does

- Backs up `GameData.sav` into `./saves/` next to the binary and stores basic run stats (round, level, coins, souls, difficulty, timestamp, notes) in `./savescam.db`
- Lets you browse, inspect, annotate, restore, and delete saves from a fixed-screen TUI
- Auto-backs up your current unsaved progress before overwriting it on restore
- Allows taking backups while the game is running, but blocks restoring until the game is closed
- Auto-detects the save folder on Windows and Linux (with manual override if needed)

## Installation

Put the binary in its own folder, since it creates `saves/` and `savescam.db` right next to itself.

### Windows

1. Download `drunken-goddess-savescam-windows-x86_64.exe` from [Releases](../../releases).
2. Move it into a dedicated folder (for example, `C:\Tools\dg-savescam\`).
3. Double-click the `.exe` or run it from Windows Terminal / PowerShell.
4. If Windows SmartScreen warns about an unrecognized app, click **More info** -> **Run anyway**.

### Linux

1. Download `drunken-goddess-savescam-linux-x86_64` from [Releases](../../releases).
2. Move it into a dedicated folder (for example, `~/dg-savescam/`).
3. Make it executable and run it in a terminal:

```bash
chmod +x drunken-goddess-savescam-linux-x86_64
./drunken-goddess-savescam-linux-x86_64
```

Steam / Proton prefixes (including Flatpak Steam and secondary library drives) are detected automatically.

## Controls

- `Up` / `Down` or `j` / `k` - navigate backups
- `b` - create a backup
- `Enter` or `l` - load / restore selected backup
- `e` - edit note
- `d` or `Delete` - delete backup
- `r` - refresh
- `p` - change save folder
- `q` or `Esc` - quit

### Flags

```text
--save-dir <PATH>   override the game save directory
--data-dir <PATH>   override where saves/ and savescam.db are stored
-h, --help          show help
```

> If Steam Cloud asks about a sync conflict after restoring an older save, pick **Local Files**.

## Building from source

```bash
cargo build --release
```
