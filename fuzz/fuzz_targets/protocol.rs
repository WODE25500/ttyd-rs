#![no_main]

use libfuzzer_sys::fuzz_target;
use ttyd_rs::auth::Credential;
use ttyd_rs::protocol::{
    parse_client_message, parse_start_message, MAX_INPUT_BYTES, MAX_WS_MESSAGE_BYTES,
};

fuzz_target!(|data: &[u8]| {
    let client_input = &data[..data.len().min(MAX_INPUT_BYTES + 1)];
    let _ = parse_client_message(client_input);

    let start_input = &data[..data.len().min(MAX_WS_MESSAGE_BYTES + 1)];
    let credential = Credential::parse("fuzz:credential").expect("static fuzz credential");
    let _ = parse_start_message(start_input, Some(&credential));
});
