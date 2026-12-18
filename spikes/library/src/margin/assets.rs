//! SHA-256 deduplicated local image asset store (`<support>/assets/<sha256>.<ext>`)
//! for `Cmd+V` pasted images in margin notes and reflections.

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::Notes;

/// Maximum byte size of a single pasted image (10 MiB).
pub const MAX_ASSET_BYTES: usize = 10 * 1024 * 1024;

/// Maximum width or height of a single pasted image in pixels.
pub const MAX_ASSET_DIMENSION: u32 = 8_192;

/// Maximum total pixel count (`width * height`) of a single pasted image.
pub const MAX_ASSET_PIXELS: u64 = 16_777_216;

/// Supported pasted image formats validated by magic bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetFormat {
    Png,
    Jpeg,
    Webp,
}

impl AssetFormat {
    /// Canonical lowercase file extension.
    pub fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
        }
    }

    /// Detect format strictly from file header magic bytes.
    pub fn from_magic(bytes: &[u8]) -> Option<Self> {
        const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
        if bytes.starts_with(PNG_MAGIC) {
            return Some(Self::Png);
        }
        if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
            return Some(Self::Jpeg);
        }
        if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            return Some(Self::Webp);
        }
        None
    }
}

/// Errors returned when validating or persisting pasted image assets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetError {
    Empty,
    TooLarge { bytes: usize, max: usize },
    UnsupportedFormat,
    InvalidDimensions(String),
    DimensionExceeded { width: u32, height: u32, max: u32 },
    PixelCountExceeded { pixels: u64, max: u64 },
    Io(String),
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "image payload is empty"),
            Self::TooLarge { bytes, max } => {
                write!(f, "image size {bytes} bytes exceeds limit {max} bytes")
            }
            Self::UnsupportedFormat => {
                write!(f, "unsupported image format (expected PNG, JPEG, or WebP)")
            }
            Self::InvalidDimensions(msg) => write!(f, "could not read image dimensions: {msg}"),
            Self::DimensionExceeded { width, height, max } => {
                write!(f, "image dimensions {width}x{height} exceed {max}px limit")
            }
            Self::PixelCountExceeded { pixels, max } => {
                write!(f, "image pixel count {pixels} exceeds {max} pixel limit")
            }
            Self::Io(msg) => write!(f, "asset storage I/O error: {msg}"),
        }
    }
}

/// Metadata for a stored deduplicated image asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredAsset {
    pub sha256: String,
    pub format: AssetFormat,
    pub filename: String,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    pub deduplicated: bool,
}

impl StoredAsset {
    /// Standard Markdown relative image link: `![](assets/<sha256>.<ext>)`.
    pub fn markdown_link(&self) -> String {
        markdown_image_link(&self.filename)
    }
}

/// Result summary of a reference-counted asset garbage collection pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GcReport {
    pub kept: usize,
    pub removed: usize,
    pub freed_bytes: u64,
}

/// Local SHA-256 deduplicated asset store rooted at `<support_dir>/assets`.
#[derive(Clone, Debug)]
pub struct AssetStore {
    root: PathBuf,
}

impl AssetStore {
    /// Open an asset store under `<support_dir>/assets`.
    pub fn new(support_dir: &Path) -> Self {
        Self {
            root: support_dir.join("assets"),
        }
    }

    /// Directory containing stored assets (`<support_dir>/assets`).
    pub fn dir(&self) -> &Path {
        &self.root
    }

    /// Validate `bytes` (size cap, PNG/JPEG/WebP magic bytes, dimension & total
    /// pixel caps) and persist deduplicated by SHA-256 into `<support>/assets/<sha256>.<ext>`.
    pub fn store_image(&self, bytes: &[u8]) -> Result<StoredAsset, AssetError> {
        if bytes.is_empty() {
            return Err(AssetError::Empty);
        }
        if bytes.len() > MAX_ASSET_BYTES {
            return Err(AssetError::TooLarge {
                bytes: bytes.len(),
                max: MAX_ASSET_BYTES,
            });
        }
        let format = AssetFormat::from_magic(bytes).ok_or(AssetError::UnsupportedFormat)?;
        let size = imagesize::blob_size(bytes)
            .map_err(|err| AssetError::InvalidDimensions(err.to_string()))?;
        let width = u32::try_from(size.width)
            .map_err(|_| AssetError::InvalidDimensions("width overflow".to_string()))?;
        let height = u32::try_from(size.height)
            .map_err(|_| AssetError::InvalidDimensions("height overflow".to_string()))?;
        if width == 0 || height == 0 {
            return Err(AssetError::InvalidDimensions(
                "zero-sized image".to_string(),
            ));
        }
        if width > MAX_ASSET_DIMENSION || height > MAX_ASSET_DIMENSION {
            return Err(AssetError::DimensionExceeded {
                width,
                height,
                max: MAX_ASSET_DIMENSION,
            });
        }
        let pixels = u64::from(width) * u64::from(height);
        if pixels > MAX_ASSET_PIXELS {
            return Err(AssetError::PixelCountExceeded {
                pixels,
                max: MAX_ASSET_PIXELS,
            });
        }

        let sha256 = sha256_hex(bytes);
        let filename = format!("{sha256}.{}", format.ext());
        let path = self.root.join(&filename);
        let deduplicated = path.exists();

        if !deduplicated {
            fs::create_dir_all(&self.root).map_err(|err| AssetError::Io(err.to_string()))?;
            let tmp = self
                .root
                .join(format!(".tmp-{sha256}-{}.part", std::process::id()));
            fs::write(&tmp, bytes).map_err(|err| AssetError::Io(err.to_string()))?;
            if let Err(err) = fs::rename(&tmp, &path) {
                let _ = fs::remove_file(&tmp);
                return Err(AssetError::Io(err.to_string()));
            }
        }

        Ok(StoredAsset {
            sha256,
            format,
            filename,
            path,
            width,
            height,
            bytes: bytes.len(),
            deduplicated,
        })
    }

    /// Resolve a validated asset filename (`<64-hex>.<ext>`) to its on-disk path.
    pub fn resolve(&self, filename: &str) -> Option<PathBuf> {
        is_managed_asset_filename(filename).then(|| self.root.join(filename))
    }

    /// Remove managed asset files in `<support>/assets/` that are not referenced
    /// by any Markdown text in `referenced_markdowns`.
    pub fn gc_unreferenced(&self, referenced_markdowns: &[&str]) -> Result<GcReport, AssetError> {
        if !self.root.exists() {
            return Ok(GcReport::default());
        }
        let mut live = HashSet::new();
        for md in referenced_markdowns {
            for name in extract_asset_filenames(md) {
                live.insert(name);
            }
        }
        let entries = fs::read_dir(&self.root).map_err(|err| AssetError::Io(err.to_string()))?;
        let mut report = GcReport::default();
        for entry in entries {
            let entry = entry.map_err(|err| AssetError::Io(err.to_string()))?;
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            if !is_managed_asset_filename(name) {
                continue;
            }
            if live.contains(name) {
                report.kept += 1;
                continue;
            }
            let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
            fs::remove_file(entry.path()).map_err(|err| AssetError::Io(err.to_string()))?;
            report.removed += 1;
            report.freed_bytes += len;
        }
        Ok(report)
    }

    /// Garbage-collect unreferenced assets against all note/reply bodies stored
    /// in `notes` plus any extra reflection Markdown texts.
    pub fn gc_for_notes(
        &self,
        notes: &Notes,
        extra_markdowns: &[&str],
    ) -> Result<GcReport, String> {
        let mut stmt = notes
            .conn
            .prepare("SELECT body FROM notes UNION ALL SELECT body FROM replies")
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|err| err.to_string())?;
        let mut owned = Vec::new();
        for row in rows {
            owned.push(row.map_err(|err| err.to_string())?);
        }
        let mut refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        refs.extend_from_slice(extra_markdowns);
        self.gc_unreferenced(&refs).map_err(|err| err.to_string())
    }
}

/// Format a standard Markdown image link for a stored asset filename.
pub fn markdown_image_link(filename: &str) -> String {
    format!("![](assets/{filename})")
}

/// Extract all valid managed asset filenames (`<64-hex>.<png|jpg|webp>`)
/// referenced via Markdown `![...](assets/<filename>)` links.
pub fn extract_asset_filenames(markdown: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = markdown.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let Some(rel) = markdown[i..].find("![") else {
            break;
        };
        let alt_start = i + rel + 2;
        let Some(alt_end_rel) = markdown[alt_start..].find("](") else {
            break;
        };
        let url_start = alt_start + alt_end_rel + 2;
        let Some(url_end_rel) = markdown[url_start..].find(')') else {
            break;
        };
        let url = markdown[url_start..url_start + url_end_rel].trim();
        if let Some(name) = url.strip_prefix("assets/") {
            if is_managed_asset_filename(name) {
                out.push(name.to_string());
            }
        }
        i = url_start + url_end_rel + 1;
    }
    out
}

/// Returns `true` iff `name` is `<64 lowercase hex>.<png|jpg|webp>` with no path separators.
pub fn is_managed_asset_filename(name: &str) -> bool {
    let Some((stem, ext)) = name.split_once('.') else {
        return false;
    };
    if !matches!(ext, "png" | "jpg" | "webp") {
        return false;
    }
    stem.len() == 64 && stem.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::margin::{NewNote, Quad};

    /// Build a minimal valid PNG header with arbitrary `(width, height)` in IHDR.
    fn minimal_png(width: u32, height: u32, extra_tail: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(33 + extra_tail);
        out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        out.extend_from_slice(&13u32.to_be_bytes()); // IHDR length
        out.extend_from_slice(b"IHDR");
        out.extend_from_slice(&width.to_be_bytes());
        out.extend_from_slice(&height.to_be_bytes());
        out.extend_from_slice(&[8, 6, 0, 0, 0]); // bit depth, RGBA, compression, filter, interlace
        out.extend_from_slice(&[0u8; 4]); // placeholder CRC (not checked by imagesize)
        out.resize(out.len() + extra_tail, 0xAA);
        out
    }

    /// Build a minimal valid JPEG header (SOI + SOF0) with `(width, height)`.
    fn minimal_jpeg(width: u16, height: u16) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08];
        out.extend_from_slice(&height.to_be_bytes());
        out.extend_from_slice(&width.to_be_bytes());
        out.extend_from_slice(&[0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01]);
        out.extend_from_slice(&[0xFF, 0xD9]);
        out
    }

    /// Build a minimal valid lossless WebP (VP8L) header with `(width, height)`.
    fn minimal_webp(width: u32, height: u32) -> Vec<u8> {
        let w = (width - 1) & 0x3FFF;
        let h = (height - 1) & 0x3FFF;
        let bits: u32 = w | (h << 14);
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&17u32.to_le_bytes());
        out.extend_from_slice(b"WEBP");
        out.extend_from_slice(b"VP8L");
        out.extend_from_slice(&5u32.to_le_bytes());
        out.push(0x2F); // VP8L signature
        out.extend_from_slice(&bits.to_le_bytes());
        out
    }

    #[test]
    fn stores_and_deduplicates_png_jpeg_webp_and_formats_markdown() {
        let dir = tempfile::tempdir();
        let Ok(dir) = dir else {
            panic!("tempdir");
        };
        let store = AssetStore::new(dir.path());

        let png = minimal_png(640, 480, 0);
        let Ok(first) = store.store_image(&png) else {
            panic!("store png");
        };
        assert_eq!(first.format, AssetFormat::Png);
        assert_eq!(first.width, 640);
        assert_eq!(first.height, 480);
        assert!(!first.deduplicated);
        assert!(first.path.exists());
        assert_eq!(
            first.markdown_link(),
            format!("![](assets/{})", first.filename)
        );

        // Identical bytes deduplicate without error.
        let Ok(second) = store.store_image(&png) else {
            panic!("dedup png");
        };
        assert_eq!(second.sha256, first.sha256);
        assert!(second.deduplicated);

        // JPEG and WebP are accepted with proper extensions.
        let Ok(jpg) = store.store_image(&minimal_jpeg(320, 240)) else {
            panic!("store jpg");
        };
        assert_eq!(jpg.format, AssetFormat::Jpeg);
        assert!(jpg.filename.ends_with(".jpg"));

        let Ok(webp) = store.store_image(&minimal_webp(200, 100)) else {
            panic!("store webp");
        };
        assert_eq!(webp.format, AssetFormat::Webp);
        assert!(webp.filename.ends_with(".webp"));

        let md = format!(
            "Formula:\n{}\nDiagram:\n![fig](assets/{})\nIgnored: ![x](assets/../escape.png)",
            first.markdown_link(),
            webp.filename
        );
        assert_eq!(
            extract_asset_filenames(&md),
            vec![first.filename.clone(), webp.filename.clone()]
        );
    }

    #[test]
    fn enforces_magic_bytes_size_dimension_and_total_pixel_caps() {
        let Ok(dir) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let store = AssetStore::new(dir.path());

        assert_eq!(store.store_image(&[]), Err(AssetError::Empty));
        assert_eq!(
            store.store_image(b"GIF89a\x01\x00\x01\x00"),
            Err(AssetError::UnsupportedFormat)
        );
        assert_eq!(
            store.store_image(b"not an image"),
            Err(AssetError::UnsupportedFormat)
        );

        // Over 10 MiB rejected.
        let oversized = minimal_png(100, 100, MAX_ASSET_BYTES + 1);
        assert!(matches!(
            store.store_image(&oversized),
            Err(AssetError::TooLarge { .. })
        ));

        // Dimension > 8192 px rejected.
        let too_wide = minimal_png(8193, 100, 0);
        assert_eq!(
            store.store_image(&too_wide),
            Err(AssetError::DimensionExceeded {
                width: 8193,
                height: 100,
                max: MAX_ASSET_DIMENSION,
            })
        );

        // Total pixels > 16,777,216 (e.g. 5000x5000 = 25,000,000) rejected even though both sides <= 8192.
        let too_many_pixels = minimal_png(5000, 5000, 0);
        assert_eq!(
            store.store_image(&too_many_pixels),
            Err(AssetError::PixelCountExceeded {
                pixels: 25_000_000,
                max: MAX_ASSET_PIXELS,
            })
        );
    }

    #[test]
    fn reference_counted_gc_removes_only_unreferenced_assets() {
        let Ok(dir) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let store = AssetStore::new(dir.path());
        let Ok(notes) = Notes::open(&dir.path().join("notes.sqlite")) else {
            panic!("open notes");
        };

        let Ok(kept_in_note) = store.store_image(&minimal_png(100, 100, 1)) else {
            panic!("store 1");
        };
        let Ok(kept_in_reflection) = store.store_image(&minimal_png(101, 100, 2)) else {
            panic!("store 2");
        };
        let Ok(orphan) = store.store_image(&minimal_png(102, 100, 3)) else {
            panic!("store 3");
        };

        let note_id = notes.insert(&NewNote {
            book: "paper.pdf".into(),
            page: 1,
            spine: String::new(),
            start: 0,
            end: 5,
            passage: "Equation".into(),
            body: format!("Derivation:\n{}", kept_in_note.markdown_link()),
            author: "读者".into(),
            quads: vec![Quad {
                x: 1.0,
                y: 2.0,
                w: 10.0,
                h: 10.0,
            }],
            text_right: 50.0,
        });
        assert!(note_id.is_ok());

        let reflection = format!(
            "Reflection screenshot {}",
            kept_in_reflection.markdown_link()
        );
        let Ok(report) = store.gc_for_notes(&notes, &[reflection.as_str()]) else {
            panic!("gc");
        };
        assert_eq!(report.kept, 2);
        assert_eq!(report.removed, 1);
        assert_eq!(report.freed_bytes, orphan.bytes as u64);
        assert!(kept_in_note.path.exists());
        assert!(kept_in_reflection.path.exists());
        assert!(!orphan.path.exists());
    }
}
