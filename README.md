# drunken-goddess-savescam

Save manager for **Drunken Goddess Reflux** so you can savescum without manually copying files around.

Built in Rust with [Ratatui](https://ratatui.rs/) and SQLite. Single binary, nothing to install, works on Windows and Linux (Steam / Proton).

## What it does

- Copies `GameData.sav` into `./saves/` next to the binary and keeps basic stats (round, level, coins, souls, difficulty, notes) in `./savescam.db`
- Browse, restore, delete, and add notes to saves in a TUI
- Automatically backs up your current save before overwriting it on restore
- You can make backups while the game is open, but restoring is blocked until you close it
- Finds the save folder on Windows and Linux automatically (or lets you set a custom path)

## Install

Drop the binary into its own folder since it creates `saves/` and `savescam.db` next to itself.

### Windows (untested. Pls report bugs ^^)

1. Grab `drunken-goddess-savescam-windows-x86_64.exe` from [Releases](../../releases).
2. Put it somewhere like `C:\Tools\dg-savescam\`.
3. Run it (double-click or via terminal). If SmartScreen complains, click **More info** -> **Run anyway**.

### Linux

1. Grab `drunken-goddess-savescam-linux-x86_64` from [Releases](../../releases).
2. Put it somewhere like `~/dg-savescam/`.
3. Make it executable and run it:

```bash
chmod +x drunken-goddess-savescam-linux-x86_64
./drunken-goddess-savescam-linux-x86_64
```

Works with regular Steam, Flatpak Steam, and extra Steam library drives.

## Controls

- `Up` / `Down` or `j` / `k` - move through saves
- `b` - backup current save
- `Enter` or `l` - load selected save
- `e` - edit note
- `d` or `Delete` - delete save
- `r` - refresh
- `p` - change save folder
- `q` or `Esc` - quit

Flags:

```text
--save-dir <PATH>   custom game save folder
--data-dir <PATH>   custom folder for saves/ and savescam.db
-h, --help          show help
```

> If Steam Cloud complains after loading an older save, choose **Local Files**.

## Build from source

```bash
cargo build --release
```
