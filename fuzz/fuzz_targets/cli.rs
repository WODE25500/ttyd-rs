#![no_main]

use libfuzzer_sys::fuzz_target;
use ttyd_rs::cli::parse_from;

fuzz_target!(|data: &[u8]| {
    let Ok(raw) = std::str::from_utf8(data) else {
        return;
    };
    let bounded: String = raw.chars().take(8192).collect();
    let arguments = std::iter::once("ttyd-rs").chain(bounded.split('\0'));
    let _ = parse_from(arguments);
});
