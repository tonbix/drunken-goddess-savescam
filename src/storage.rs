use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Row, params};
use sha2::{Digest, Sha256};

use crate::gvas::{self, SaveMetadata};

pub const SETTING_SAVE_DIR: &str = "game_save_dir";

#[derive(Debug, Clone)]
pub struct SaveRecord {
    pub id: i64,
    pub filename: String,
    pub sha256: String,
    pub file_size: i64,
    pub created_at: String,
    pub note: String,
    pub is_auto_backup: bool,
    pub save_data_version: Option<i32>,
    pub clear_round_index: Option<i32>,
    pub game_level: Option<i32>,
    pub level_win_count: Option<i32>,
    pub player_level: Option<i32>,
    pub total_xp: Option<i32>,
    pub coins: Option<i32>,
    pub lp: Option<i32>,
    pub alcohol_max: Option<i32>,
    pub difficulty: Option<String>,
    pub last_saved_time: Option<String>,
    pub unlocked_drinks_count: Option<i32>,
    pub achieved_endings_count: Option<i32>,
    pub unique_souls_count: Option<i32>,
    pub total_souls_count: Option<i32>,
    pub owned_key_items: String,
    pub search_in_progress: Option<bool>,
    pub search_player_alcohol: Option<i32>,
    pub search_remaining_count: Option<i32>,
    pub search_max_count: Option<i32>,
}

pub enum BackupOutcome {
    Created {
        record: SaveRecord,
        parse_warning: Option<String>,
    },
    AlreadyExists(SaveRecord),
}

pub struct RestoreOutcome {
    pub restored: SaveRecord,
    pub auto_backup: Option<SaveRecord>,
}

pub struct Storage {
    conn: Connection,
    saves_dir: PathBuf,
}

impl Storage {
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        let saves_dir = data_dir.join("saves");
        fs::create_dir_all(&saves_dir).map_err(|e| {
            format!(
                "Failed to create saves storage directory {}: {e}",
                saves_dir.display()
            )
        })?;

        let db_path = data_dir.join("savescam.db");
        let conn = Connection::open(&db_path)
            .map_err(|e| format!("Failed to open SQLite database {}: {e}", db_path.display()))?;

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS settings (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS saves (
                id                      INTEGER PRIMARY KEY AUTOINCREMENT,
                filename                TEXT NOT NULL UNIQUE,
                sha256                  TEXT NOT NULL,
                file_size               INTEGER NOT NULL,
                created_at              TEXT NOT NULL,
                note                    TEXT NOT NULL DEFAULT '',
                is_auto_backup          INTEGER NOT NULL DEFAULT 0,
                save_data_version       INTEGER,
                clear_round_index       INTEGER,
                game_level              INTEGER,
                level_win_count         INTEGER,
                player_level            INTEGER,
                total_xp                INTEGER,
                coins                   INTEGER,
                lp                      INTEGER,
                alcohol_max             INTEGER,
                difficulty              TEXT,
                last_saved_time         TEXT,
                unlocked_drinks_count   INTEGER,
                achieved_endings_count  INTEGER,
                unique_souls_count      INTEGER,
                total_souls_count       INTEGER,
                owned_key_items         TEXT NOT NULL DEFAULT '',
                search_in_progress      INTEGER,
                search_player_alcohol   INTEGER,
                search_remaining_count  INTEGER,
                search_max_count        INTEGER
            );

            CREATE INDEX IF NOT EXISTS idx_saves_sha256 ON saves(sha256);",
        )
        .map_err(|e| format!("Failed to initialize SQLite schema: {e}"))?;

        Ok(Self { conn, saves_dir })
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, String> {
        self.conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|e| format!("Failed to read setting '{key}': {e}"))
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(|e| format!("Failed to save setting '{key}': {e}"))?;
        Ok(())
    }

    pub fn find_by_sha256(&self, sha256: &str) -> Result<Option<SaveRecord>, String> {
        self.conn
            .query_row(
                "SELECT id, filename, sha256, file_size, created_at, note, is_auto_backup,
                        save_data_version, clear_round_index, game_level, level_win_count,
                        player_level, total_xp, coins, lp, alcohol_max, difficulty,
                        last_saved_time, unlocked_drinks_count, achieved_endings_count,
                        unique_souls_count, total_souls_count, owned_key_items,
                        search_in_progress, search_player_alcohol,
                        search_remaining_count, search_max_count
                 FROM saves WHERE sha256 = ?1 ORDER BY id DESC LIMIT 1",
                params![sha256],
                row_to_record,
            )
            .optional()
            .map_err(|e| format!("Failed to query save by hash: {e}"))
    }

    pub fn get_save(&self, id: i64) -> Result<Option<SaveRecord>, String> {
        self.conn
            .query_row(
                "SELECT id, filename, sha256, file_size, created_at, note, is_auto_backup,
                        save_data_version, clear_round_index, game_level, level_win_count,
                        player_level, total_xp, coins, lp, alcohol_max, difficulty,
                        last_saved_time, unlocked_drinks_count, achieved_endings_count,
                        unique_souls_count, total_souls_count, owned_key_items,
                        search_in_progress, search_player_alcohol,
                        search_remaining_count, search_max_count
                 FROM saves WHERE id = ?1",
                params![id],
                row_to_record,
            )
            .optional()
            .map_err(|e| format!("Failed to query save #{id}: {e}"))
    }

    pub fn list_saves(&self) -> Result<Vec<SaveRecord>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, filename, sha256, file_size, created_at, note, is_auto_backup,
                        save_data_version, clear_round_index, game_level, level_win_count,
                        player_level, total_xp, coins, lp, alcohol_max, difficulty,
                        last_saved_time, unlocked_drinks_count, achieved_endings_count,
                        unique_souls_count, total_souls_count, owned_key_items,
                        search_in_progress, search_player_alcohol,
                        search_remaining_count, search_max_count
                 FROM saves ORDER BY id DESC",
            )
            .map_err(|e| format!("Failed to prepare save list query: {e}"))?;

        let rows = stmt
            .query_map([], row_to_record)
            .map_err(|e| format!("Failed to list saves: {e}"))?;

        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(|e| format!("Failed to decode save row: {e}"))?);
        }
        Ok(results)
    }

    pub fn backup_from_live(
        &self,
        live_save_path: &Path,
        note: &str,
        is_auto_backup: bool,
    ) -> Result<BackupOutcome, String> {
        let bytes = fs::read(live_save_path).map_err(|e| {
            format!(
                "Failed to read live save file {}: {e}",
                live_save_path.display()
            )
        })?;

        let sha256 = compute_sha256(&bytes);

        if let Some(existing) = self.find_by_sha256(&sha256)?
            && self.saves_dir.join(&existing.filename).is_file()
        {
            return Ok(BackupOutcome::AlreadyExists(existing));
        }

        let (meta, parse_warning) = match gvas::parse_game_save(&bytes) {
            Ok(parsed) => (parsed, None),
            Err(err) => (
                SaveMetadata::default(),
                Some(format!("GVAS metadata parse warning: {err}")),
            ),
        };

        let now_secs = current_unix_secs();
        let created_at = gvas::format_unix_timestamp(now_secs);
        let short_hash = sha256.get(..10).unwrap_or(&sha256);
        let filename = self.unique_filename(now_secs, short_hash);
        let dest_path = self.saves_dir.join(&filename);

        fs::write(&dest_path, &bytes)
            .map_err(|e| format!("Failed to write backup file {}: {e}", dest_path.display()))?;

        let file_size = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
        let owned_keys_joined = meta.owned_key_items.join(", ");
        let search_in_progress_int = meta.search_in_progress.map(i32::from);

        let insert_res = self.conn.execute(
            "INSERT INTO saves (
                filename, sha256, file_size, created_at, note, is_auto_backup,
                save_data_version, clear_round_index, game_level, level_win_count,
                player_level, total_xp, coins, lp, alcohol_max, difficulty,
                last_saved_time, unlocked_drinks_count, achieved_endings_count,
                unique_souls_count, total_souls_count, owned_key_items,
                search_in_progress, search_player_alcohol,
                search_remaining_count, search_max_count
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6,
                ?7, ?8, ?9, ?10,
                ?11, ?12, ?13, ?14, ?15, ?16,
                ?17, ?18, ?19,
                ?20, ?21, ?22,
                ?23, ?24,
                ?25, ?26
            )",
            params![
                filename,
                sha256,
                file_size,
                created_at,
                note.trim(),
                i32::from(is_auto_backup),
                meta.save_data_version,
                meta.clear_round_index,
                meta.game_level,
                meta.level_win_count,
                meta.player_level,
                meta.total_xp,
                meta.coins,
                meta.lp,
                meta.alcohol_max,
                meta.difficulty,
                meta.last_saved_time,
                meta.unlocked_drinks_count,
                meta.achieved_endings_count,
                meta.unique_souls_count,
                meta.total_souls_count,
                owned_keys_joined,
                search_in_progress_int,
                meta.search_player_alcohol,
                meta.search_remaining_count,
                meta.search_max_count,
            ],
        );

        if let Err(err) = insert_res {
            let _ = fs::remove_file(&dest_path);
            return Err(format!("Failed to record backup in SQLite: {err}"));
        }

        let id = self.conn.last_insert_rowid();
        let record = self
            .get_save(id)?
            .ok_or_else(|| format!("Inserted save #{id} could not be read back"))?;

        Ok(BackupOutcome::Created {
            record,
            parse_warning,
        })
    }

    pub fn restore_save(&self, id: i64, live_save_path: &Path) -> Result<RestoreOutcome, String> {
        let target = self
            .get_save(id)?
            .ok_or_else(|| format!("Save slot #{id} not found."))?;

        let backup_path = self.saves_dir.join(&target.filename);
        let target_bytes = fs::read(&backup_path).map_err(|e| {
            format!(
                "Failed to read backup file {}: {e}",
                backup_path.display()
            )
        })?;

        let actual_hash = compute_sha256(&target_bytes);
        if actual_hash != target.sha256 {
            return Err(format!(
                "Integrity check failed for save #{id}: file hash mismatch (expected {}, got {}). Refusing to restore.",
                target.sha256, actual_hash
            ));
        }

        // Safety auto-backup: if a live save exists and is not yet stored in the DB, snapshot it first.
        let mut auto_backup = None;
        if live_save_path.is_file() {
            match self.backup_from_live(live_save_path, "[auto-backup before load]", true)? {
                BackupOutcome::Created { record, .. } => {
                    auto_backup = Some(record);
                }
                BackupOutcome::AlreadyExists(_) => {}
            }
        }

        if let Some(parent) = live_save_path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Failed to ensure live save directory {}: {e}",
                    parent.display()
                )
            })?;
        }

        fs::write(live_save_path, &target_bytes).map_err(|e| {
            format!(
                "Failed to write restored save to {}: {e}",
                live_save_path.display()
            )
        })?;

        Ok(RestoreOutcome {
            restored: target,
            auto_backup,
        })
    }

    pub fn update_note(&self, id: i64, note: &str) -> Result<bool, String> {
        let affected = self
            .conn
            .execute(
                "UPDATE saves SET note = ?1 WHERE id = ?2",
                params![note.trim(), id],
            )
            .map_err(|e| format!("Failed to update note for save #{id}: {e}"))?;
        Ok(affected > 0)
    }

    pub fn delete_save(&self, id: i64) -> Result<bool, String> {
        let Some(record) = self.get_save(id)? else {
            return Ok(false);
        };
        let affected = self
            .conn
            .execute("DELETE FROM saves WHERE id = ?1", params![id])
            .map_err(|e| format!("Failed to delete save #{id} from SQLite: {e}"))?;

        if affected > 0 {
            let file_path = self.saves_dir.join(&record.filename);
            if file_path.is_file() {
                fs::remove_file(&file_path).map_err(|e| {
                    format!(
                        "Removed database entry #{id}, but failed to remove file {}: {e}",
                        file_path.display()
                    )
                })?;
            }
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn unique_filename(&self, unix_secs: i64, short_hash: &str) -> String {
        let base = format!("save_{unix_secs}_{short_hash}.sav");
        if !self.saves_dir.join(&base).exists() {
            return base;
        }
        for suffix in 1_u32..10_000 {
            let candidate = format!("save_{unix_secs}_{short_hash}_{suffix}.sav");
            if !self.saves_dir.join(&candidate).exists() {
                return candidate;
            }
        }
        format!("save_{unix_secs}_{short_hash}_extra.sav")
    }
}

pub fn compute_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

pub fn hash_file(path: &Path) -> Result<Option<String>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let bytes =
        fs::read(path).map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    Ok(Some(compute_sha256(&bytes)))
}

fn current_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn row_to_record(row: &Row<'_>) -> rusqlite::Result<SaveRecord> {
    let is_auto: i32 = row.get(6)?;
    let search_in_prog: Option<i32> = row.get(23)?;
    Ok(SaveRecord {
        id: row.get(0)?,
        filename: row.get(1)?,
        sha256: row.get(2)?,
        file_size: row.get(3)?,
        created_at: row.get(4)?,
        note: row.get(5)?,
        is_auto_backup: is_auto != 0,
        save_data_version: row.get(7)?,
        clear_round_index: row.get(8)?,
        game_level: row.get(9)?,
        level_win_count: row.get(10)?,
        player_level: row.get(11)?,
        total_xp: row.get(12)?,
        coins: row.get(13)?,
        lp: row.get(14)?,
        alcohol_max: row.get(15)?,
        difficulty: row.get(16)?,
        last_saved_time: row.get(17)?,
        unlocked_drinks_count: row.get(18)?,
        achieved_endings_count: row.get(19)?,
        unique_souls_count: row.get(20)?,
        total_souls_count: row.get(21)?,
        owned_key_items: row.get(22)?,
        search_in_progress: search_in_prog.map(|v| v != 0),
        search_player_alcohol: row.get(24)?,
        search_remaining_count: row.get(25)?,
        search_max_count: row.get(26)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(suffix: &str) -> Result<PathBuf, String> {
        let dir = std::env::temp_dir().join(format!(
            "dg_savescam_test_{}_{}_{}",
            std::process::id(),
            current_unix_secs(),
            suffix
        ));
        if dir.exists() {
            let _ = fs::remove_dir_all(&dir);
        }
        fs::create_dir_all(&dir).map_err(|e| format!("mkdir failed: {e}"))?;
        Ok(dir)
    }

    #[test]
    fn backup_dedup_restore_autobackup_and_delete() -> Result<(), String> {
        let root = temp_test_dir("lifecycle")?;
        let data_dir = root.join("data");
        let live_dir = root.join("live");
        fs::create_dir_all(&live_dir).map_err(|e| e.to_string())?;

        let live_path = live_dir.join("GameData.sav");
        let save_v1 = b"fake-save-v1-content";
        let save_v2 = b"fake-save-v2-modified-progress";
        fs::write(&live_path, save_v1).map_err(|e| e.to_string())?;

        let storage = Storage::open(&data_dir)?;

        // 1. Initial backup
        let first_id = match storage.backup_from_live(&live_path, "Before boss", false)? {
            BackupOutcome::Created { record, .. } => {
                assert_eq!(record.note, "Before boss");
                assert!(!record.is_auto_backup);
                record.id
            }
            BackupOutcome::AlreadyExists(_) => {
                return Err("Expected new backup, got AlreadyExists".to_owned());
            }
        };

        // 2. Duplicate backup is deduplicated
        match storage.backup_from_live(&live_path, "Duplicate", false)? {
            BackupOutcome::AlreadyExists(existing) => assert_eq!(existing.id, first_id),
            BackupOutcome::Created { .. } => {
                return Err("Expected AlreadyExists for identical save".to_owned());
            }
        }

        // 3. Modify live save, then restore v1 -> should auto-backup v2 first!
        fs::write(&live_path, save_v2).map_err(|e| e.to_string())?;
        let outcome = storage.restore_save(first_id, &live_path)?;
        assert_eq!(outcome.restored.id, first_id);
        let auto = outcome
            .auto_backup
            .ok_or_else(|| "Expected auto-backup of modified live save".to_owned())?;
        assert!(auto.is_auto_backup);
        assert_eq!(auto.sha256, compute_sha256(save_v2));

        // Live save should now equal v1 again.
        let restored_bytes = fs::read(&live_path).map_err(|e| e.to_string())?;
        assert_eq!(restored_bytes, save_v1);

        // 4. Update note & delete
        assert!(storage.update_note(first_id, "Updated note")?);
        let updated = storage
            .get_save(first_id)?
            .ok_or_else(|| "Missing save after note update".to_owned())?;
        assert_eq!(updated.note, "Updated note");

        assert!(storage.delete_save(first_id)?);
        assert!(storage.get_save(first_id)?.is_none());

        let _ = fs::remove_dir_all(&root);
        Ok(())
    }
}
