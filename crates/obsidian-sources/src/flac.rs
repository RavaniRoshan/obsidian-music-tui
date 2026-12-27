/// Port of Android `core/audio/AudioQuality.kt :: FlacStreamInfoParser`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlacStreamInfo {
    pub sample_rate_hz: u32,
    pub channels: u8,
    pub bit_depth: u8,
    pub total_samples: u64,
}

pub const FLAC_MAGIC: [u8; 4] = [0x66, 0x4c, 0x61, 0x43]; // "fLaC"

/// Parses the mandatory first metadata block (STREAMINFO) from a FLAC file head.
pub fn parse_flac_stream_info(bytes: &[u8]) -> Option<FlacStreamInfo> {
    if bytes.len() < 42 {
        return None;
    }
    if bytes[0..4] != FLAC_MAGIC {
        return None;
    }
    let block_type = bytes[4] & 0x7f;
    let is_last = (bytes[4] & 0x80) != 0;
    if block_type != 0 {
        return None;
    }
    if !is_last && bytes.len() < 42 {
        return None;
    }
    let base = 8;
    let mut bits: u64 = 0;
    for i in 0..8 {
        bits = (bits << 8) | bytes[base + 10 + i] as u64;
    }
    let sample_rate = ((bits >> 44) & 0xfffff) as u32;
    let channels = (((bits >> 41) & 0x7) + 1) as u8;
    let bit_depth = (((bits >> 36) & 0x1f) + 1) as u8;
    let total_samples = bits & 0xffff_fffff;
    if sample_rate == 0 || channels == 0 || bit_depth == 0 {
        return None;
    }
    Some(FlacStreamInfo {
        sample_rate_hz: sample_rate,
        channels,
        bit_depth,
        total_samples,
    })
}

/// Builds a minimal valid 42-byte FLAC head with STREAMINFO (used by tests).
pub fn build_flac_head(
    sample_rate_hz: u32,
    channels: u8,
    bit_depth: u8,
    total_samples: u64,
) -> Vec<u8> {
    let mut bytes = vec![0u8; 42];
    bytes[0..4].copy_from_slice(&FLAC_MAGIC);
    bytes[4] = 0x80; // last block + type 0 (STREAMINFO)
    bytes[5] = 0;
    bytes[6] = 0;
    bytes[7] = 34;
    let base = 8;
    bytes[base] = 0x10;
    bytes[base + 1] = 0x00;
    bytes[base + 2] = 0x10;
    bytes[base + 3] = 0x00;
    let bits: u64 = ((sample_rate_hz as u64) << 44)
        | (((channels as u64) - 1) << 41)
        | (((bit_depth as u64) - 1) << 36)
        | total_samples;
    for i in 0..8 {
        bytes[base + 10 + i] = ((bits >> (56 - i * 8)) & 0xff) as u8;
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_valid_flac_head() {
        let head = build_flac_head(44100, 2, 16, 123456);
        let info = parse_flac_stream_info(&head).unwrap();
        assert_eq!(
            info,
            FlacStreamInfo {
                sample_rate_hz: 44100,
                channels: 2,
                bit_depth: 16,
                total_samples: 123456
            }
        );
    }

    #[test]
    fn parses_hires_24bit_96k() {
        let info = parse_flac_stream_info(&build_flac_head(96000, 2, 24, 1000)).unwrap();
        assert_eq!(info.sample_rate_hz, 96000);
        assert_eq!(info.bit_depth, 24);
    }

    #[test]
    fn rejects_non_flac_truncated_and_wrong_block_type() {
        assert!(parse_flac_stream_info(&[]).is_none());
        assert!(parse_flac_stream_info(&[0u8; 10]).is_none());
        let mut wrong_magic = build_flac_head(44100, 2, 16, 1);
        wrong_magic[0] = 0x00;
        assert!(parse_flac_stream_info(&wrong_magic).is_none());
        let mut wrong_block = build_flac_head(44100, 2, 16, 1);
        wrong_block[4] = 0x81;
        assert!(parse_flac_stream_info(&wrong_block).is_none());
    }
}
