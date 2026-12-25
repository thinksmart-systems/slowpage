#![no_main]

use std::io::Cursor;
use std::path::Path;

use libfuzzer_sys::fuzz_target;
use spike_library::slowpage_fs::wire::{
    decode_tagged_request_frame, encode_tagged_response_frame, read_frame_line,
};
use spike_library::slowpage_fs::SlowpageFs;

fuzz_target!(|data: &[u8]| {
    let Ok(fs) = SlowpageFs::open(Path::new(":memory:")) else {
        return;
    };
    let mut session = fs.new_session();
    let mut cursor = Cursor::new(data);

    // Feed up to 32 newline-delimited aP JSON frames into a live SlowpageFs session.
    for _ in 0..32 {
        match read_frame_line(&mut cursor) {
            Ok(Some(line)) => {
                if let Ok((tag, req)) = decode_tagged_request_frame(&line) {
                    let resp = session.dispatch(req);
                    let _ = encode_tagged_response_frame(tag, &resp);
                }
            }
            Ok(None) | Err(_) => break,
        }
    }
});
