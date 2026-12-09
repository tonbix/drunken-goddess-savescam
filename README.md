# drunken-goddess-savescam

Simple external save manager (savescum tool) for **Drunken Goddess Reflux**.

Written in Rust with [Ratatui](https://ratatui.rs/) and bundled SQLite. It ships as a single standalone binary with no runtime dependencies and works on both Windows and Linux (Steam / Proton).

## What it does

- Backs up `GameData.sav` into `./saves/` next to the binary and stores basic run stats (round, level, coins, souls, difficulty, timestamp, notes) in `./savescam.db`
- Lets you browse, inspect, annotate, restore, and delete saves from a fixed-screen TUI
- Auto-backs up your current unsaved progress before overwriting it on restore
- Allows taking backups while the game is running, but blocks restoring until the game is closed
- Auto-detects the save folder on Windows and Linux (with manual override if needed)

## Usage

Grab a binary from [Releases](../../releases) and run it:

```bash
./drunken-goddess-savescam
```

### Controls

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
