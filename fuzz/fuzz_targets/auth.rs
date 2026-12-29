#![no_main]

use libfuzzer_sys::fuzz_target;
use ttyd_rs::auth::{normalize_base_path, Credential};

fuzz_target!(|data: &[u8]| {
    let Ok(raw) = std::str::from_utf8(data) else {
        return;
    };
    let bounded: String = raw.chars().take(2048).collect();
    let _ = normalize_base_path(&bounded);
    if let Ok(credential) = Credential::parse(&bounded) {
        let _ = credential.authenticates(&format!("Basic {bounded}"));
        let _ = credential.token_matches(&bounded);
    }
});
