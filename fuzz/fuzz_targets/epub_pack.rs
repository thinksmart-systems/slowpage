#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Exercise bounded EPUB archive parsing & XHTML normalization with tight
    // per-entry (512 KiB) and cumulative (1 MiB) decompression ceilings so
    // malformed or zip-bomb inputs return Err without panicking or OOMing.
    let _ = spike_epub::pack_bytes_with_limits(data.to_vec(), 512 * 1024, 1024 * 1024);
});
