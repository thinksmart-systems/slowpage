//! Typed persistence for `settings.json` with atomic write-and-rename and
//! unknown-field preservation.

use std::fs::OpenOptions;
use std::io::Write;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{ReadingRecord, StoredChat, StoredList};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct SettingsFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim: Option<String>,
    #[serde(
        default,
        rename = "readingLayout",
        skip_serializing_if = "Option::is_none"
    )]
    pub reading_layout: Option<StoredReadingLayout>,
    #[serde(default, rename = "pdfFit", skip_serializing_if = "Option::is_none")]
    pub pdf_fit: Option<StoredPdfFit>,
    #[serde(
        default,
        rename = "boldWordStarts",
        skip_serializing_if = "Option::is_none"
    )]
    pub bold_word_starts: Option<bool>,
    #[serde(
        default,
        rename = "readingCaret",
        skip_serializing_if = "Option::is_none"
    )]
    pub reading_caret: Option<bool>,
    #[serde(
        default,
        rename = "libraryFolder",
        skip_serializing_if = "Option::is_none"
    )]
    pub library_folder: Option<String>,
    #[serde(
        default,
        rename = "librarySources",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub sources: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passages: Vec<super::resume::Passage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<StoredPlace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<Vec<StoredHistoryRow>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lists: Option<Vec<StoredListRow>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<Vec<StoredChatRow>>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// A 1-based persisted page number.
///
/// Deserializes `0` as `None` so one invalid legacy entry never corrupts the
/// whole `SettingsFile`, while valid entries carry a typed [`NonZeroU32`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct StoredPage(Option<NonZeroU32>);

impl StoredPage {
    pub(crate) fn from_raw(raw: u32) -> Self {
        Self(NonZeroU32::new(raw))
    }

    pub(crate) fn get(self) -> Option<NonZeroU32> {
        self.0
    }
}

impl Serialize for StoredPage {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u32(self.0.map_or(0, NonZeroU32::get))
    }
}

impl<'de> Deserialize<'de> for StoredPage {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = u32::deserialize(deserializer)?;
        Ok(Self::from_raw(raw))
    }
}

fn deserialize_opt_nonzero_u32<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<NonZeroU32>, D::Error> {
    let raw = Option::<u32>::deserialize(deserializer)?;
    Ok(raw.and_then(NonZeroU32::new))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StoredReadingLayoutKnown {
    #[serde(default)]
    mode: crate::layout::Mode,
    #[serde(default)]
    size: Option<u8>,
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

/// Typed `readingLayout` entry that preserves unrecognized future modes or
/// additional object fields across unrelated settings writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StoredReadingLayout {
    Known {
        prefs: crate::layout::Preferences,
        extra: serde_json::Map<String, serde_json::Value>,
    },
    Unknown(serde_json::Value),
}

impl StoredReadingLayout {
    pub(crate) fn from_preferences(prefs: crate::layout::Preferences) -> Self {
        Self::Known {
            prefs,
            extra: serde_json::Map::new(),
        }
    }

    pub(crate) fn as_preferences(&self) -> Option<crate::layout::Preferences> {
        match self {
            Self::Known { prefs, .. } => Some(*prefs),
            Self::Unknown(_) => None,
        }
    }
}

impl Serialize for StoredReadingLayout {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Known { prefs, extra } => StoredReadingLayoutKnown {
                mode: prefs.mode,
                size: prefs.size,
                extra: extra.clone(),
            }
            .serialize(serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for StoredReadingLayout {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        if value.is_object() {
            match serde_json::from_value::<StoredReadingLayoutKnown>(value.clone()) {
                Ok(known) => {
                    return Ok(Self::Known {
                        prefs: crate::layout::Preferences {
                            mode: known.mode,
                            size: known.size,
                        },
                        extra: known.extra,
                    });
                }
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        "preserving unrecognized readingLayout payload; falling back to default on load"
                    );
                }
            }
        } else {
            tracing::warn!(
                "preserving non-object readingLayout payload; falling back to default on load"
            );
        }
        Ok(Self::Unknown(value))
    }
}

/// Typed `pdfFit` entry that preserves unrecognized future values across
/// unrelated settings writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StoredPdfFit {
    Known(crate::layout::pdf::Fit),
    Unknown(serde_json::Value),
}

impl StoredPdfFit {
    pub(crate) fn as_fit(&self) -> Option<crate::layout::pdf::Fit> {
        match self {
            Self::Known(fit) => Some(*fit),
            Self::Unknown(_) => None,
        }
    }
}

impl Serialize for StoredPdfFit {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Known(fit) => fit.serialize(serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for StoredPdfFit {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        match serde_json::from_value::<crate::layout::pdf::Fit>(value.clone()) {
            Ok(fit) => Ok(Self::Known(fit)),
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "preserving unrecognized pdfFit payload; falling back to default on load"
                );
                Ok(Self::Unknown(value))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredPlace {
    pub path: String,
    pub page: StoredPage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredHistoryRow {
    pub path: String,
    pub page: StoredPage,
    #[serde(default, deserialize_with = "deserialize_opt_nonzero_u32")]
    pub total: Option<NonZeroU32>,
    #[serde(default, rename = "openedAt")]
    pub opened_at: i64,
    #[serde(default)]
    pub offset: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub href: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    #[serde(
        default,
        rename = "openedLabel",
        skip_serializing_if = "Option::is_none"
    )]
    pub opened_label: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub caret: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub finished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<u8>,
    #[serde(default, rename = "readCount", skip_serializing_if = "is_zero_u32")]
    pub read_count: u32,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredListRow {
    pub label: String,
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub color: String,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredChatRow {
    pub kind: String,
    pub text: String,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

impl StoredHistoryRow {
    pub(crate) fn from_record(row: &ReadingRecord) -> Self {
        Self {
            path: row.path.clone(),
            page: StoredPage::from_raw(row.page),
            total: row.total.and_then(NonZeroU32::new),
            opened_at: row.opened_at,
            offset: row.offset,
            href: row.href.clone(),
            mark: row.mark.clone(),
            opened_label: row.opened_label.clone(),
            caret: row.caret,
            finished: row.finished,
            progress: row.progress,
            read_count: row.read_count,
            extra: serde_json::Map::new(),
        }
    }

    pub(crate) fn into_record(self) -> Option<ReadingRecord> {
        let page = self.page.get()?.get();
        if self.path.is_empty() {
            return None;
        }
        let total = self.total.map(NonZeroU32::get);
        debug_assert!(page >= 1, "StoredHistoryRow page must be 1-based");
        debug_assert!(
            total.is_none_or(|t| t >= 1),
            "StoredHistoryRow total must be 1-based when present"
        );
        Some(ReadingRecord {
            path: self.path,
            page,
            total,
            opened_at: self.opened_at,
            offset: self.offset,
            href: self.href,
            mark: self.mark.filter(|text| !text.is_empty()),
            opened_label: self.opened_label.filter(|text| !text.is_empty()),
            caret: self.caret,
            finished: self.finished,
            progress: self.progress.map(|p| p.min(100)),
            read_count: self.read_count,
        })
    }
}

impl StoredListRow {
    pub(crate) fn from_list(row: &StoredList) -> Self {
        let color = format!("#{:06X}", row.color & 0x00FF_FFFF);
        debug_assert_eq!(color.len(), 7, "StoredListRow hex color must be #RRGGBB");
        Self {
            label: row.label.clone(),
            count: row.count,
            color,
            extra: serde_json::Map::new(),
        }
    }
}

impl StoredChatRow {
    pub(crate) fn from_chat(row: &StoredChat) -> Self {
        Self {
            kind: row.kind.clone(),
            text: row.text.clone(),
            extra: serde_json::Map::new(),
        }
    }
}

pub(crate) fn cached_support_dir(resolve: impl FnOnce() -> PathBuf) -> PathBuf {
    #[cfg(not(test))]
    {
        static CACHED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        CACHED.get_or_init(resolve).clone()
    }
    #[cfg(test)]
    {
        resolve()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    modified: Option<std::time::SystemTime>,
    len: u64,
    #[cfg(unix)]
    ino: u64,
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some(FileStamp {
        modified: meta.modified().ok(),
        len: meta.len(),
        #[cfg(unix)]
        ino: std::os::unix::fs::MetadataExt::ino(&meta),
    })
}

struct SettingsCache {
    path: PathBuf,
    stamp: Option<FileStamp>,
    settings: SettingsFile,
}

fn settings_cache() -> &'static std::sync::Mutex<Option<SettingsCache>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Option<SettingsCache>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(None))
}

#[tracing::instrument(level = "debug", skip_all)]
pub(crate) fn read_settings(path: &Path) -> SettingsFile {
    let stamp = file_stamp(path);
    if let Ok(guard) = settings_cache().lock() {
        if let Some(entry) = guard.as_ref() {
            if entry.path == path && entry.stamp == stamp {
                return entry.settings.clone();
            }
        }
    }
    if stamp.is_none() {
        let default = SettingsFile::default();
        if let Ok(mut guard) = settings_cache().lock() {
            *guard = Some(SettingsCache {
                path: path.to_path_buf(),
                stamp: None,
                settings: default.clone(),
            });
        }
        return default;
    }
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return SettingsFile::default(),
        Err(err) => {
            tracing::warn!(path = %path.display(), error = %err, "failed to read settings file");
            return SettingsFile::default();
        }
    };
    let parsed = match serde_json::from_str::<SettingsFile>(&text) {
        Ok(settings) => settings,
        Err(err) => {
            tracing::warn!(
                path = %path.display(),
                error = %err,
                "failed to parse settings file; falling back to defaults"
            );
            return SettingsFile::default();
        }
    };
    if let Ok(mut guard) = settings_cache().lock() {
        *guard = Some(SettingsCache {
            path: path.to_path_buf(),
            stamp,
            settings: parsed.clone(),
        });
    }
    parsed
}

fn temp_sibling_path(path: &Path) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("settings.json");
    let tmp_name = format!(".{name}.tmp.{pid}.{seq}");
    let tmp_path = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    };
    debug_assert_ne!(
        tmp_path, path,
        "temp sibling path must never alias target settings path"
    );
    tmp_path
}

/// Atomically persists `settings` to `path` via a sibling temp file,
/// `File::sync_all`, and `std::fs::rename`.
#[tracing::instrument(level = "debug", skip_all)]
pub(crate) fn write_settings(path: &Path, settings: &SettingsFile) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir).map_err(|err| err.to_string())?;
        }
    }
    let body = serde_json::to_string(settings).map_err(|err| err.to_string())?;
    debug_assert!(
        body.starts_with('{') && body.ends_with('}'),
        "serialized SettingsFile must be a JSON object"
    );
    let tmp_path = temp_sibling_path(path);

    let write_res = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(body.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        tracing::warn!(path = %path.display(), error = %err, "atomic settings write failed");
        return Err(err.to_string());
    }

    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        tracing::warn!(path = %path.display(), error = %err, "atomic settings rename failed");
        return Err(err.to_string());
    }
    debug_assert!(
        !tmp_path.exists(),
        "temp sibling file must not remain after atomic rename"
    );

    if let Ok(mut guard) = settings_cache().lock() {
        *guard = Some(SettingsCache {
            path: path.to_path_buf(),
            stamp: file_stamp(path),
            settings: settings.clone(),
        });
    }

    tracing::debug!(path = %path.display(), "persisted settings atomically");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_unknown_fields_across_atomic_round_trip() {
        let dir =
            std::env::temp_dir().join(format!("slowpage-settings-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");

        std::fs::write(
            &path,
            r#"{"trim":"trade","futureFlag":true,"nested":{"v":42}}"#,
        )
        .unwrap();

        let mut settings = read_settings(&path);
        assert_eq!(settings.trim.as_deref(), Some("trade"));
        settings.bold_word_starts = Some(true);
        write_settings(&path, &settings).unwrap();

        let reloaded = read_settings(&path);
        assert_eq!(reloaded.trim.as_deref(), Some("trade"));
        assert_eq!(reloaded.bold_word_starts, Some(true));
        assert_eq!(
            reloaded.extra.get("futureFlag"),
            Some(&serde_json::json!(true))
        );
        assert_eq!(
            reloaded.extra.get("nested"),
            Some(&serde_json::json!({"v": 42}))
        );

        let entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert_eq!(entries.len(), 1, "no stray temp files should remain");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_json_falls_back_to_defaults() {
        let dir =
            std::env::temp_dir().join(format!("slowpage-settings-corrupt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, "{not valid json").unwrap();

        let settings = read_settings(&path);
        assert!(settings.trim.is_none());
        assert!(settings.history.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crash_orphan_temps_and_rename_failure_preserve_integrity() {
        let dir =
            std::env::temp_dir().join(format!("slowpage-settings-fault-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Seed a committed snapshot plus a simulated power-loss orphan temp file.
        let path = dir.join("settings.json");
        let mut initial = SettingsFile::default();
        initial.trim = Some("paperback".into());
        write_settings(&path, &initial).unwrap();
        std::fs::write(dir.join(".settings.json.tmp.99999.0"), "{torn half-write").unwrap();

        assert_eq!(read_settings(&path).trim.as_deref(), Some("paperback"));
        initial.bold_word_starts = Some(true);
        write_settings(&path, &initial).unwrap();
        let reloaded = read_settings(&path);
        assert_eq!(reloaded.trim.as_deref(), Some("paperback"));
        assert_eq!(reloaded.bold_word_starts, Some(true));

        // Force rename() failure via a directory at the target path and verify temp cleanup.
        let blocked = dir.join("blocked.json");
        std::fs::create_dir_all(&blocked).unwrap();
        assert!(write_settings(&blocked, &initial).is_err());
        assert!(
            blocked.is_dir(),
            "failed rename must leave the target alone"
        );
        let stray_for_blocked = std::fs::read_dir(&dir).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".blocked.json.tmp.")
        });
        assert!(
            !stray_for_blocked,
            "failed rename must remove its temp file"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stored_page_validates_nonzero_while_preserving_legacy_zero_json() {
        let parsed: SettingsFile = serde_json::from_str(
            r#"{
                "place": {"path": "/tmp/a.epub", "page": 3},
                "history": [
                    {"path": "/tmp/zero.epub", "page": 0, "total": 0},
                    {"path": "/tmp/ok.epub", "page": 7, "total": 0},
                    {"path": "/tmp/full.epub", "page": 2, "total": 12}
                ]
            }"#,
        )
        .unwrap();
        let place = parsed.place.unwrap();
        assert_eq!(place.page.get().map(NonZeroU32::get), Some(3));
        let history = parsed.history.unwrap();
        assert_eq!(history.len(), 3);
        assert!(history[0].clone().into_record().is_none());
        let ok_rec = history[1].clone().into_record().unwrap();
        assert_eq!(ok_rec.page, 7);
        assert_eq!(ok_rec.total, None);
        let full_rec = history[2].clone().into_record().unwrap();
        assert_eq!(full_rec.page, 2);
        assert_eq!(full_rec.total, Some(12));
    }

    #[test]
    fn typed_reading_layout_and_pdf_fit_round_trip_and_preserve_unknown_payloads() {
        use crate::layout::{pdf::Fit, Mode, Preferences};

        let legacy: SettingsFile = serde_json::from_str(
            r#"{
                "trim": "trade",
                "readingLayout": {"size": 23, "futureOption": true},
                "pdfFit": "column"
            }"#,
        )
        .unwrap();
        assert_eq!(
            legacy
                .reading_layout
                .as_ref()
                .and_then(StoredReadingLayout::as_preferences),
            Some(Preferences {
                mode: Mode::Auto,
                size: Some(23),
            })
        );
        assert_eq!(
            legacy.pdf_fit.as_ref().and_then(StoredPdfFit::as_fit),
            Some(Fit::Column)
        );

        let serialized: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&legacy).unwrap()).unwrap();
        assert_eq!(
            serialized["readingLayout"]["futureOption"],
            serde_json::json!(true)
        );
        assert_eq!(serialized["pdfFit"], serde_json::json!("column"));

        let mut future: SettingsFile = serde_json::from_str(
            r#"{
                "trim": "paperback",
                "readingLayout": {"mode": "future-mode", "size": 21},
                "pdfFit": "future-fit",
                "boldWordStarts": true
            }"#,
        )
        .unwrap();
        assert_eq!(future.trim.as_deref(), Some("paperback"));
        assert_eq!(future.bold_word_starts, Some(true));
        assert_eq!(
            future
                .reading_layout
                .as_ref()
                .and_then(StoredReadingLayout::as_preferences),
            None
        );
        assert_eq!(future.pdf_fit.as_ref().and_then(StoredPdfFit::as_fit), None);

        // An unrelated write (e.g. changing trim) must preserve unknown layout payloads verbatim.
        future.trim = Some("trade".into());
        let rewritten: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&future).unwrap()).unwrap();
        assert_eq!(
            rewritten["readingLayout"],
            serde_json::json!({"mode": "future-mode", "size": 21})
        );
        assert_eq!(rewritten["pdfFit"], serde_json::json!("future-fit"));
    }

    #[test]
    fn quint_settings_persistence_trace_conformance() {
        // Bridges `formal/settings_persistence.qnt` invariants to `settings_store.rs`:
        // 1. `uniqueTempPaths`: sequential/concurrent sibling temp paths never collide.
        // 2. `noTornSettingsFile` & `targetOnlyFromSyncedCommit`: concurrent atomic writers
        //    always leave valid JSON on disk with zero torn reads and zero leftover temp files.
        // 3. Unknown future fields survive unrelated mutations, and corrupt JSON falls back
        //    cleanly without overwriting the raw file on disk.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        // Trace step 1: `uniqueTempPaths` — successive sibling temp paths must be distinct.
        let t1 = temp_sibling_path(&path);
        let t2 = temp_sibling_path(&path);
        assert_ne!(t1, t2);
        assert_ne!(t1, path);
        assert_ne!(t2, path);

        // Trace step 2: Seed disk with persisted fields + an unknown future field.
        std::fs::write(
            &path,
            r#"{"trim":"paperback","boldWordStarts":true,"futureFlag":{"v":42}}"#,
        )
        .unwrap();
        let mut settings = read_settings(&path);
        assert_eq!(settings.trim.as_deref(), Some("paperback"));
        assert_eq!(settings.bold_word_starts, Some(true));

        // Trace step 3: Merge-save an unrelated key (`pdfFit`) -> preserves `trim`,
        // `boldWordStarts`, AND `futureFlag`.
        settings.pdf_fit = Some(StoredPdfFit::Known(crate::layout::pdf::Fit::Width));
        write_settings(&path, &settings).unwrap();

        let disk_raw = std::fs::read_to_string(&path).unwrap();
        let disk_json: serde_json::Value = serde_json::from_str(&disk_raw).unwrap();
        assert_eq!(disk_json["trim"], serde_json::json!("paperback"));
        assert_eq!(disk_json["boldWordStarts"], serde_json::json!(true));
        assert_eq!(disk_json["pdfFit"], serde_json::json!("width"));
        assert_eq!(disk_json["futureFlag"], serde_json::json!({"v": 42}));

        // Trace step 4: Concurrent writers (modeling `WRITERS = Set(1, 2)` in Quint) must never
        // tear `settings.json` or leak orphan sibling temp files on clean completion.
        let p1 = path.clone();
        let p2 = path.clone();
        let s1 = settings.clone();
        let mut s2 = settings.clone();
        s2.trim = Some("trade".into());
        let h1 = std::thread::spawn(move || {
            for _ in 0..8 {
                write_settings(&p1, &s1).unwrap();
            }
        });
        let h2 = std::thread::spawn(move || {
            for _ in 0..8 {
                write_settings(&p2, &s2).unwrap();
            }
        });
        h1.join().unwrap();
        h2.join().unwrap();
        let after_concurrent: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(matches!(
            after_concurrent["trim"].as_str(),
            Some("paperback" | "trade")
        ));
        assert_eq!(after_concurrent["futureFlag"], serde_json::json!({"v": 42}));

        // Trace step 5: Corrupt file on disk -> `read_settings` returns defaults without
        // clobbering the corrupt bytes on disk.
        let corrupt_payload = "{not valid json";
        std::fs::write(&path, corrupt_payload).unwrap();
        let fallback = read_settings(&path);
        assert!(fallback.trim.is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), corrupt_payload);

        // Trace step 6: Zero orphan temp artifacts alongside `settings.json`.
        let entries: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["settings.json".to_string()]);
    }
}
