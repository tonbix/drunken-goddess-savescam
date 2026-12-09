use std::fmt;

/// Extracted metadata from a Drunken Goddess Reflux `GameData.sav` (UE 5.8 GVAS).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SaveMetadata {
    pub engine_branch: String,
    pub save_class: String,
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
    pub owned_key_items: Vec<String>,
    pub search_in_progress: Option<bool>,
    pub search_player_alcohol: Option<i32>,
    pub search_remaining_count: Option<i32>,
    pub search_max_count: Option<i32>,
}

#[derive(Debug)]
pub enum GvasError {
    InvalidMagic,
    UnexpectedEof { context: &'static str },
    InvalidLength { context: &'static str, length: i32 },
    UnsupportedSaveVersion(i32),
}

impl fmt::Display for GvasError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMagic => write!(f, "not a valid GVAS save file (missing GVAS header)"),
            Self::UnexpectedEof { context } => {
                write!(f, "unexpected end of save file while reading {context}")
            }
            Self::InvalidLength { context, length } => {
                write!(f, "invalid length ({length}) while reading {context}")
            }
            Self::UnsupportedSaveVersion(ver) => {
                write!(f, "unsupported GVAS save version: {ver}")
            }
        }
    }
}

impl std::error::Error for GvasError {}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn read_bytes(&mut self, len: usize, context: &'static str) -> Result<&'a [u8], GvasError> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or(GvasError::UnexpectedEof { context })?;
        let slice = self
            .data
            .get(self.pos..end)
            .ok_or(GvasError::UnexpectedEof { context })?;
        self.pos = end;
        Ok(slice)
    }

    fn skip(&mut self, len: usize, context: &'static str) -> Result<(), GvasError> {
        let _ = self.read_bytes(len, context)?;
        Ok(())
    }

    fn read_u8(&mut self, context: &'static str) -> Result<u8, GvasError> {
        let bytes = self.read_bytes(1, context)?;
        bytes
            .first()
            .copied()
            .ok_or(GvasError::UnexpectedEof { context })
    }

    fn read_u16_le(&mut self, context: &'static str) -> Result<u16, GvasError> {
        let bytes = self.read_bytes(2, context)?;
        let arr: [u8; 2] = bytes
            .try_into()
            .map_err(|_| GvasError::UnexpectedEof { context })?;
        Ok(u16::from_le_bytes(arr))
    }

    fn read_u32_le(&mut self, context: &'static str) -> Result<u32, GvasError> {
        let bytes = self.read_bytes(4, context)?;
        let arr: [u8; 4] = bytes
            .try_into()
            .map_err(|_| GvasError::UnexpectedEof { context })?;
        Ok(u32::from_le_bytes(arr))
    }

    fn read_i32_le(&mut self, context: &'static str) -> Result<i32, GvasError> {
        let bytes = self.read_bytes(4, context)?;
        let arr: [u8; 4] = bytes
            .try_into()
            .map_err(|_| GvasError::UnexpectedEof { context })?;
        Ok(i32::from_le_bytes(arr))
    }

    fn read_i64_le(&mut self, context: &'static str) -> Result<i64, GvasError> {
        let bytes = self.read_bytes(8, context)?;
        let arr: [u8; 8] = bytes
            .try_into()
            .map_err(|_| GvasError::UnexpectedEof { context })?;
        Ok(i64::from_le_bytes(arr))
    }

    fn read_fstring(&mut self, context: &'static str) -> Result<String, GvasError> {
        let raw_len = self.read_i32_le(context)?;
        if raw_len == 0 {
            return Ok(String::new());
        }
        if raw_len > 0 {
            let len = usize::try_from(raw_len)
                .map_err(|_| GvasError::InvalidLength { context, length: raw_len })?;
            let bytes = self.read_bytes(len, context)?;
            let trimmed = bytes.strip_suffix(&[0]).unwrap_or(bytes);
            Ok(String::from_utf8_lossy(trimmed).into_owned())
        } else {
            // Negative length means UTF-16LE code unit count (including NUL terminator).
            let units_i64 = i64::from(raw_len).abs();
            let units = usize::try_from(units_i64)
                .map_err(|_| GvasError::InvalidLength { context, length: raw_len })?;
            let byte_len = units
                .checked_mul(2)
                .ok_or(GvasError::InvalidLength { context, length: raw_len })?;
            let bytes = self.read_bytes(byte_len, context)?;
            let mut code_units = Vec::with_capacity(units);
            for chunk in bytes.chunks_exact(2) {
                if let (Some(&lo), Some(&hi)) = (chunk.first(), chunk.get(1)) {
                    code_units.push(u16::from_le_bytes([lo, hi]));
                }
            }
            if code_units.last() == Some(&0) {
                code_units.pop();
            }
            Ok(String::from_utf16_lossy(&code_units))
        }
    }
}

#[derive(Debug)]
struct PropertyTypeName {
    name: String,
    #[allow(dead_code)]
    inners: Vec<PropertyTypeName>,
}

fn read_type_name(cur: &mut Cursor<'_>) -> Result<PropertyTypeName, GvasError> {
    let name = cur.read_fstring("property type name")?;
    let inner_count = cur.read_i32_le("property type inner count")?;
    if !(0..=64).contains(&inner_count) {
        return Err(GvasError::InvalidLength {
            context: "property type inner count",
            length: inner_count,
        });
    }
    let count = usize::try_from(inner_count).map_err(|_| GvasError::InvalidLength {
        context: "property type inner count",
        length: inner_count,
    })?;
    let mut inners = Vec::with_capacity(count);
    for _ in 0..count {
        inners.push(read_type_name(cur)?);
    }
    Ok(PropertyTypeName { name, inners })
}

// UE 5.4+ EPropertyTagFlags
const FLAG_HAS_ARRAY_INDEX: u8 = 0x01;
const FLAG_HAS_PROPERTY_GUID: u8 = 0x02;
const FLAG_HAS_PROPERTY_EXTENSIONS: u8 = 0x04;
const FLAG_BOOL_TRUE: u8 = 0x10;

/// Parse a UE 5.8 GVAS `GameData.sav` payload into structured `SaveMetadata`.
pub fn parse_game_save(bytes: &[u8]) -> Result<SaveMetadata, GvasError> {
    let mut cur = Cursor::new(bytes);

    let magic = cur.read_bytes(4, "GVAS magic")?;
    if magic != b"GVAS" {
        return Err(GvasError::InvalidMagic);
    }

    let save_version = cur.read_i32_le("save game file version")?;
    if save_version < 3 {
        return Err(GvasError::UnsupportedSaveVersion(save_version));
    }

    let _pkg_version = cur.read_i32_le("package version")?;
    let _pkg_ue5_version = cur.read_i32_le("package UE5 version")?;
    let _eng_major = cur.read_u16_le("engine major")?;
    let _eng_minor = cur.read_u16_le("engine minor")?;
    let _eng_patch = cur.read_u16_le("engine patch")?;
    let _eng_build = cur.read_u32_le("engine build")?;
    let engine_branch = cur.read_fstring("engine branch")?;

    let _custom_ver_fmt = cur.read_i32_le("custom version format")?;
    let custom_ver_count = cur.read_i32_le("custom version count")?;
    if !(0..=10_000).contains(&custom_ver_count) {
        return Err(GvasError::InvalidLength {
            context: "custom version count",
            length: custom_ver_count,
        });
    }
    let cv_bytes = usize::try_from(custom_ver_count)
        .ok()
        .and_then(|c| c.checked_mul(20))
        .ok_or(GvasError::InvalidLength {
            context: "custom version table",
            length: custom_ver_count,
        })?;
    cur.skip(cv_bytes, "custom version table")?;

    let save_class = cur.read_fstring("save game class")?;
    // UE 5.4+ SaveGameVersion >= 3 has a 1-byte overridable serialization flag before properties.
    let _overridable_flag = cur.read_u8("overridable serialization flag")?;

    let mut meta = SaveMetadata {
        engine_branch,
        save_class,
        ..SaveMetadata::default()
    };

    parse_tagged_properties(&mut cur, &mut meta, false)?;
    Ok(meta)
}

fn parse_tagged_properties(
    cur: &mut Cursor<'_>,
    meta: &mut SaveMetadata,
    in_search_state: bool,
) -> Result<(), GvasError> {
    while cur.remaining() > 0 {
        let prop_name = cur.read_fstring("property name")?;
        if prop_name == "None" {
            break;
        }

        let prop_type = read_type_name(cur)?;
        let prop_size = cur.read_u32_le("property size")?;
        let flags = cur.read_u8("property flags")?;

        if flags & FLAG_HAS_ARRAY_INDEX != 0 {
            cur.skip(4, "property array index")?;
        }
        if flags & FLAG_HAS_PROPERTY_GUID != 0 {
            cur.skip(16, "property guid")?;
        }
        if flags & FLAG_HAS_PROPERTY_EXTENSIONS != 0 {
            // Extension bitmask (1 byte); skip gracefully if present.
            let _ext = cur.read_u8("property extension flags")?;
        }

        let size_usize = usize::try_from(prop_size).map_err(|_| GvasError::InvalidLength {
            context: "property size",
            length: i32::MAX,
        })?;
        let payload = cur.read_bytes(size_usize, "property payload")?;
        let mut pcur = Cursor::new(payload);

        if in_search_state {
            match prop_name.as_str() {
                "bInProgress" => meta.search_in_progress = Some((flags & FLAG_BOOL_TRUE) != 0),
                "PlayerAlcohol" => meta.search_player_alcohol = pcur.read_i32_le("PlayerAlcohol").ok(),
                "RemainingSearchCount" => {
                    meta.search_remaining_count = pcur.read_i32_le("RemainingSearchCount").ok();
                }
                "MaxSearchCount" => {
                    meta.search_max_count = pcur.read_i32_le("MaxSearchCount").ok();
                }
                _ => {}
            }
            continue;
        }

        match (prop_name.as_str(), prop_type.name.as_str()) {
            ("SaveDataVersion", "IntProperty") => {
                meta.save_data_version = pcur.read_i32_le("SaveDataVersion").ok();
            }
            ("ClearRoundIndex", "IntProperty") => {
                meta.clear_round_index = pcur.read_i32_le("ClearRoundIndex").ok();
            }
            ("GameLevel", "IntProperty") => {
                meta.game_level = pcur.read_i32_le("GameLevel").ok();
            }
            ("LevelWinCount", "IntProperty") => {
                meta.level_win_count = pcur.read_i32_le("LevelWinCount").ok();
            }
            ("PlayerLevel", "IntProperty") => {
                meta.player_level = pcur.read_i32_le("PlayerLevel").ok();
            }
            ("TotalXP", "IntProperty") => {
                meta.total_xp = pcur.read_i32_le("TotalXP").ok();
            }
            ("Coins", "IntProperty") => {
                meta.coins = pcur.read_i32_le("Coins").ok();
            }
            ("LP", "IntProperty") => {
                meta.lp = pcur.read_i32_le("LP").ok();
            }
            ("AlcoholMax", "IntProperty") => {
                meta.alcohol_max = pcur.read_i32_le("AlcoholMax").ok();
            }
            ("Difficulty", "EnumProperty") => {
                if let Ok(raw_enum) = pcur.read_fstring("Difficulty") {
                    let clean = raw_enum
                        .rsplit_once("::")
                        .map_or(raw_enum.as_str(), |(_, rhs)| rhs)
                        .to_owned();
                    meta.difficulty = Some(clean);
                }
            }
            ("LastSavedTime", "StructProperty") => {
                if let Ok(ticks) = pcur.read_i64_le("LastSavedTime") {
                    meta.last_saved_time = format_ue_datetime(ticks);
                }
            }
            ("UnlockedDrinkIDs", "ArrayProperty") => {
                meta.unlocked_drinks_count = pcur.read_i32_le("UnlockedDrinkIDs count").ok();
            }
            ("AchievedEndingIDs", "ArrayProperty") => {
                meta.achieved_endings_count = pcur.read_i32_le("AchievedEndingIDs count").ok();
            }
            ("OwnedKeyItemIDs", "ArrayProperty") => {
                if let Ok(count) = pcur.read_i32_le("OwnedKeyItemIDs count")
                    && (0..=1_000).contains(&count)
                {
                    let mut items = Vec::new();
                    for _ in 0..count {
                        if let Ok(item) = pcur.read_fstring("OwnedKeyItemID") {
                            items.push(item);
                        }
                    }
                    meta.owned_key_items = items;
                }
            }
            ("AcquiredSoulCounts", "MapProperty") => {
                // MapProperty payload: num_keys_to_remove (i32, usually 0), num_entries (i32),
                // then (NameProperty key, IntProperty value) pairs.
                if pcur.skip(4, "map removed keys").is_ok()
                    && let Ok(entries) = pcur.read_i32_le("AcquiredSoulCounts entries")
                    && (0..=10_000).contains(&entries)
                {
                    let mut total: i32 = 0;
                    for _ in 0..entries {
                        if pcur.read_fstring("soul name").is_err() {
                            break;
                        }
                        if let Ok(cnt) = pcur.read_i32_le("soul count") {
                            total = total.saturating_add(cnt);
                        }
                    }
                    meta.unique_souls_count = Some(entries);
                    meta.total_souls_count = Some(total);
                }
            }
            ("SearchState", "StructProperty") => {
                let _ = parse_tagged_properties(&mut pcur, meta, true);
            }
            _ => {}
        }
    }
    Ok(())
}

/// Converts Unreal Engine `FDateTime` ticks (100ns intervals since 0001-01-01 00:00:00)
/// into `YYYY-MM-DD HH:MM:SS`.
pub fn format_ue_datetime(ticks: i64) -> Option<String> {
    const TICKS_PER_SECOND: i64 = 10_000_000;
    // Days between 0001-01-01 and 1970-01-01 is 719_162.
    const UNIX_EPOCH_TICKS: i64 = 719_162 * 86_400 * TICKS_PER_SECOND;
    if ticks <= 0 {
        return None;
    }
    let unix_secs = (ticks - UNIX_EPOCH_TICKS) / TICKS_PER_SECOND;
    Some(format_unix_timestamp(unix_secs))
}

/// Converts a UNIX timestamp (seconds since 1970-01-01 00:00:00) into `YYYY-MM-DD HH:MM:SS`
/// using Howard Hinnant's civil-from-days algorithm.
pub fn format_unix_timestamp(unix_secs: i64) -> String {
    let days = unix_secs.div_euclid(86_400);
    let secs_of_day = unix_secs.rem_euclid(86_400);
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };

    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_magic() {
        let err = parse_game_save(b"NOT_GVAS_DATA");
        assert!(matches!(err, Err(GvasError::InvalidMagic)));
    }

    #[test]
    fn formats_ue_datetime_correctly() {
        // 0x08df55d55dcd9950 == 63932491100... -> 2026-12-09 09:18:20
        let formatted = format_ue_datetime(0x08df_55d5_5dcd_9950_i64);
        assert_eq!(formatted.as_deref(), Some("2026-12-09 09:18:20"));
    }

    #[test]
    fn formats_unix_epoch() {
        assert_eq!(format_unix_timestamp(0), "1970-01-01 00:00:00");
    }
}
