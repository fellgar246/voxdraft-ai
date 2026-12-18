use std::collections::BTreeMap;

use crate::install::{ModelId, Pin};

/// Published multilingual Base file from ggerganov/whisper.cpp.
pub const BASE_BYTES: u64 = 147_951_465;
pub const BASE_SHA256: [u8; 32] = [
    0x60, 0xed, 0x5b, 0xc3, 0xdd, 0x14, 0xee, 0xa8, 0x56, 0x49, 0x3d, 0x33, 0x43, 0x49, 0xb4, 0x05,
    0x78, 0x2d, 0xdc, 0xaf, 0x00, 0x28, 0xd4, 0xb5, 0xdf, 0x40, 0x88, 0x34, 0x5f, 0xba, 0x2e, 0xfe,
];

/// Published multilingual Small file from ggerganov/whisper.cpp.
pub const SMALL_BYTES: u64 = 487_601_967;
pub const SMALL_SHA256: [u8; 32] = [
    0x1b, 0xe3, 0xa9, 0xb2, 0x06, 0x38, 0x67, 0xb9, 0x37, 0xe6, 0x4e, 0x2e, 0xc7, 0x48, 0x33, 0x64,
    0xa7, 0x99, 0x17, 0xe1, 0x57, 0xfa, 0x98, 0xc5, 0xd9, 0x4b, 0x5c, 0x1f, 0xff, 0xea, 0x98, 0x7b,
];

pub fn published_pins() -> BTreeMap<ModelId, Pin> {
    let mut pins = BTreeMap::new();
    pins.insert(
        ModelId::Base,
        Pin {
            digest: BASE_SHA256,
            size: BASE_BYTES,
        },
    );
    pins.insert(
        ModelId::Small,
        Pin {
            digest: SMALL_SHA256,
            size: SMALL_BYTES,
        },
    );
    pins
}

pub fn source_file(model: ModelId) -> &'static str {
    match model {
        ModelId::Base => "ggml-base.bin",
        ModelId::Small => "ggml-small.bin",
    }
}

pub fn source_url(model: ModelId) -> &'static str {
    match model {
        ModelId::Base => "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin",
        ModelId::Small => {
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin"
        }
    }
}

pub fn digest_hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
