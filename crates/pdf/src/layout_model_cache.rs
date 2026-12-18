//! On-demand model cache: explicit download, atomic SHA-256-verified install, offline override.

use std::fs;
#[cfg(feature = "onnx")]
use std::io::Read;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::{LayoutError, ModelManifest};

/// Official pinned download location of `PP-DocLayoutV3-FP16` (`bu44er/PP-DocLayoutV3-FP16-ONNX`
/// revision `58dfa00ba1135e027817cbd5802f1f0df62aa5c0`).
pub const PP_DOCLAYOUT_V3_FP16_URL: &str = "https://huggingface.co/bu44er/PP-DocLayoutV3-FP16-ONNX/resolve/58dfa00ba1135e027817cbd5802f1f0df62aa5c0/PP-DocLayoutV3-fp16.onnx";

/// Returns a verified local model path, calling `fetch` to download only when the cache misses.
///
/// - An explicit `env_override` is never downloaded over: it is verified and returned, or the
///   error is reported (offline-safe, fail closed).
/// - A cached file that verifies is reused without any network access.
/// - Otherwise `fetch` streams bytes into a temp file next to the destination, which is verified
///   and then atomically renamed into place. A failed or mismatching download leaves no file.
pub fn ensure_model_cached_with(
    manifest: &ModelManifest,
    support_dir: &Path,
    env_override: Option<&Path>,
    fetch: impl FnOnce(&mut dyn Write) -> Result<(), String>,
) -> Result<PathBuf, LayoutError> {
    let dest = manifest.resolve_path(support_dir, env_override);
    let overridden = env_override.is_some_and(|p| !p.as_os_str().is_empty());
    match manifest.verify_file(&dest) {
        Ok(()) => return Ok(dest),
        Err(err) if overridden => return Err(err),
        Err(_) => {}
    }
    if manifest.sha256.len() != 64 || !manifest.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        // A digest that can never match must not trigger a download.
        return Err(LayoutError::UnpinnedDigest {
            model_id: manifest.id.to_string(),
        });
    }
    let io = |err: std::io::Error| LayoutError::Io(err.to_string());
    let dir = dest.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).map_err(io)?;
    let tmp = dest.with_extension(format!("part-{}", std::process::id()));
    let result = (|| {
        let mut file = fs::File::create(&tmp).map_err(io)?;
        fetch(&mut file).map_err(LayoutError::Io)?;
        file.flush().map_err(io)?;
        file.sync_all().map_err(io)?;
        drop(file);
        manifest.verify_file(&tmp)?;
        fs::rename(&tmp, &dest).map_err(io)
    })();
    if let Err(err) = result {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(dest)
}

/// Downloads `PP_DOCLAYOUT_V3_FP16_URL`-style models over HTTPS (requires the `onnx` feature).
///
/// Only runs when explicitly called, and only on a cache miss.
#[cfg(feature = "onnx")]
pub fn ensure_model_cached(
    manifest: &ModelManifest,
    url: &str,
    support_dir: &Path,
    env_override: Option<&Path>,
) -> Result<PathBuf, LayoutError> {
    ensure_model_cached_with(manifest, support_dir, env_override, |out| {
        let response = ureq::get(url).call().map_err(|err| err.to_string())?;
        let mut reader = response.into_body().into_reader();
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = reader.read(&mut buf).map_err(|err| err.to_string())?;
            if n == 0 {
                return Ok(());
            }
            out.write_all(&buf[..n]).map_err(|err| err.to_string())?;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const ABC_SHA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn manifest(sha256: &'static str) -> ModelManifest {
        ModelManifest {
            id: "t",
            filename: "m.onnx",
            sha256,
            approx_bytes: 3,
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("slowpage-cache-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn downloads_verifies_and_atomically_installs_then_reuses_cache() {
        let dir = tmp("ok");
        let m = manifest(ABC_SHA);
        let path = ensure_model_cached_with(&m, &dir, None, |w| {
            w.write_all(b"abc").map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(path, dir.join("models/m.onnx"));
        assert_eq!(fs::read(&path).unwrap(), b"abc");
        let leftovers = fs::read_dir(dir.join("models")).unwrap().count();
        assert_eq!(leftovers, 1, "no temp files remain");
        let again = ensure_model_cached_with(&m, &dir, None, |_| panic!("must not re-download"));
        assert_eq!(again.unwrap(), path);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mismatching_or_failed_download_installs_nothing() {
        let dir = tmp("bad");
        let m = manifest(ABC_SHA);
        let err = ensure_model_cached_with(&m, &dir, None, |w| {
            w.write_all(b"evil").map_err(|e| e.to_string())
        });
        assert!(matches!(err, Err(LayoutError::DigestMismatch { .. })));
        let err = ensure_model_cached_with(&m, &dir, None, |_| Err("offline".into()));
        assert!(matches!(err, Err(LayoutError::Io(_))));
        assert_eq!(fs::read_dir(dir.join("models")).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn override_is_verified_never_downloaded_over() {
        let dir = tmp("ovr");
        fs::create_dir_all(&dir).unwrap();
        let custom = dir.join("custom.onnx");
        let m = manifest(ABC_SHA);
        let called = Cell::new(false);
        let err = ensure_model_cached_with(&m, &dir, Some(&custom), |_| {
            called.set(true);
            Ok(())
        });
        assert!(matches!(err, Err(LayoutError::MissingModel { .. })) && !called.get());
        fs::write(&custom, b"abc").unwrap();
        let ok = ensure_model_cached_with(&m, &dir, Some(&custom), |_| panic!("offline"));
        assert_eq!(ok.unwrap(), custom);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unpinned_manifest_never_downloads_and_official_pin_is_well_formed() {
        let dir = tmp("unpinned");
        let m = manifest("UNPINNED");
        let err = ensure_model_cached_with(&m, &dir, None, |_| panic!("no network"));
        assert!(matches!(err, Err(LayoutError::UnpinnedDigest { .. })));
        let pin = super::super::PP_DOCLAYOUT_V3_FP16;
        assert_eq!(pin.sha256.len(), 64);
        assert_eq!(pin.approx_bytes, 67_372_587);
        assert!(PP_DOCLAYOUT_V3_FP16_URL.contains("58dfa00ba1135e027817cbd5802f1f0df62aa5c0"));
        let _ = fs::remove_dir_all(&dir);
    }
}
