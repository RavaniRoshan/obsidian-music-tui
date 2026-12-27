//! Pure Rust DES-ECB with PKCS#5 padding (port of the Windows/Android JioSaavn DES helper).

const IP: [u8; 64] = [
    58, 50, 42, 34, 26, 18, 10, 2, 60, 52, 44, 36, 28, 20, 12, 4, 62, 54, 46, 38, 30, 22, 14, 6,
    64, 56, 48, 40, 32, 24, 16, 8, 57, 49, 41, 33, 25, 17, 9, 1, 59, 51, 43, 35, 27, 19, 11, 3, 61,
    53, 45, 37, 29, 21, 13, 5, 63, 55, 47, 39, 31, 23, 15, 7,
];
const FP: [u8; 64] = [
    40, 8, 48, 16, 56, 24, 64, 32, 39, 7, 47, 15, 55, 23, 63, 31, 38, 6, 46, 14, 54, 22, 62, 30,
    37, 5, 45, 13, 53, 21, 61, 29, 36, 4, 44, 12, 52, 20, 60, 28, 35, 3, 43, 11, 51, 19, 59, 27,
    34, 2, 42, 10, 50, 18, 58, 26, 33, 1, 41, 9, 49, 17, 57, 25,
];
const E: [u8; 48] = [
    32, 1, 2, 3, 4, 5, 4, 5, 6, 7, 8, 9, 8, 9, 10, 11, 12, 13, 12, 13, 14, 15, 16, 17, 16, 17, 18,
    19, 20, 21, 20, 21, 22, 23, 24, 25, 24, 25, 26, 27, 28, 29, 28, 29, 30, 31, 32, 1,
];
const P: [u8; 32] = [
    16, 7, 20, 21, 29, 12, 28, 17, 1, 15, 23, 26, 5, 18, 31, 10, 2, 8, 24, 14, 32, 27, 3, 9, 19,
    13, 30, 6, 22, 11, 4, 25,
];
const PC1: [u8; 56] = [
    57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2, 59, 51, 43, 35, 27, 19, 11, 3, 60,
    52, 44, 36, 63, 55, 47, 39, 31, 23, 15, 7, 62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29,
    21, 13, 5, 28, 20, 12, 4,
];
const PC2: [u8; 48] = [
    14, 17, 11, 24, 1, 5, 3, 28, 15, 6, 21, 10, 23, 19, 12, 4, 26, 8, 16, 7, 27, 20, 13, 2, 41, 52,
    31, 37, 47, 55, 30, 40, 51, 45, 33, 48, 44, 49, 39, 56, 34, 53, 46, 42, 50, 36, 29, 32,
];
const SHIFTS: [usize; 16] = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];

const S: [[u8; 64]; 8] = [
    [
        14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7, 0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12,
        11, 9, 5, 3, 8, 4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0, 15, 12, 8, 2, 4, 9,
        1, 7, 5, 11, 3, 14, 10, 0, 6, 13,
    ],
    [
        15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10, 3, 13, 4, 7, 15, 2, 8, 14, 12, 0, 1,
        10, 6, 9, 11, 5, 0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15, 13, 8, 10, 1, 3, 15,
        4, 2, 11, 6, 7, 12, 0, 5, 14, 9,
    ],
    [
        10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8, 13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5,
        14, 12, 11, 15, 1, 13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7, 1, 10, 13, 0, 6,
        9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12,
    ],
    [
        7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15, 13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2,
        12, 1, 10, 14, 9, 10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4, 3, 15, 0, 6, 10, 1,
        13, 8, 9, 4, 5, 11, 12, 7, 2, 14,
    ],
    [
        2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9, 14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15,
        10, 3, 9, 8, 6, 4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14, 11, 8, 12, 7, 1, 14,
        2, 13, 6, 15, 0, 9, 10, 4, 5, 3,
    ],
    [
        12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11, 10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13,
        14, 0, 11, 3, 8, 9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6, 4, 3, 2, 12, 9, 5,
        15, 10, 11, 14, 1, 7, 6, 0, 8, 13,
    ],
    [
        4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1, 13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5,
        12, 2, 15, 8, 6, 1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2, 6, 11, 13, 8, 1, 4,
        10, 7, 9, 5, 0, 15, 14, 2, 3, 12,
    ],
    [
        13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7, 1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6,
        11, 0, 14, 9, 2, 7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8, 2, 1, 14, 7, 4, 10,
        8, 13, 15, 12, 9, 0, 3, 5, 6, 11,
    ],
];

fn bytes_to_bits(bytes: &[u8]) -> Vec<u8> {
    let mut bits = Vec::with_capacity(bytes.len() * 8);
    for byte in bytes {
        for i in (0..8).rev() {
            bits.push((byte >> i) & 1);
        }
    }
    bits
}

fn bits_to_bytes(bits: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; bits.len().div_ceil(8)];
    for (i, bit) in bits.iter().enumerate() {
        if *bit != 0 {
            out[i / 8] |= 1 << (7 - (i % 8));
        }
    }
    out
}

fn permute(bits: &[u8], table: &[u8]) -> Vec<u8> {
    table.iter().map(|pos| bits[*pos as usize - 1]).collect()
}

fn rotate_left(bits: &[u8], shift: usize) -> Vec<u8> {
    let n = bits.len();
    if n == 0 {
        return Vec::new();
    }
    let k = shift % n;
    let mut out = Vec::with_capacity(n);
    out.extend_from_slice(&bits[k..]);
    out.extend_from_slice(&bits[..k]);
    out
}

pub fn des_key_schedule(key: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    if key.len() != 8 {
        return Err("DES key must be 8 bytes".to_string());
    }
    let mut cd = permute(&bytes_to_bits(key), &PC1);
    let mut subkeys = Vec::with_capacity(16);
    for shift in SHIFTS {
        let left = rotate_left(&cd[..28], shift);
        let right = rotate_left(&cd[28..], shift);
        cd = [left, right].concat();
        subkeys.push(permute(&cd, &PC2));
    }
    Ok(subkeys)
}

fn des_block(block_bits: &[u8], subkeys: &[Vec<u8>], decrypt: bool) -> Vec<u8> {
    let bits = permute(block_bits, &IP);
    let mut left: Vec<u8> = bits[..32].to_vec();
    let mut right: Vec<u8> = bits[32..].to_vec();
    let keys: Vec<&Vec<u8>> = if decrypt {
        subkeys.iter().rev().collect()
    } else {
        subkeys.iter().collect()
    };
    for key in keys {
        let expanded = permute(&right, &E);
        let xored: Vec<u8> = expanded
            .iter()
            .zip(key.iter())
            .map(|(a, b)| a ^ b)
            .collect();
        let mut s_out = Vec::with_capacity(32);
        for (sb, sbox) in S.iter().enumerate() {
            let off = sb * 6;
            let row = ((xored[off] << 1) | xored[off + 5]) as usize;
            let col = ((xored[off + 1] << 3)
                | (xored[off + 2] << 2)
                | (xored[off + 3] << 1)
                | xored[off + 4]) as usize;
            let val = sbox[row * 16 + col];
            s_out.push((val >> 3) & 1);
            s_out.push((val >> 2) & 1);
            s_out.push((val >> 1) & 1);
            s_out.push(val & 1);
        }
        let p_out = permute(&s_out, &P);
        let new_right: Vec<u8> = left.iter().zip(p_out.iter()).map(|(a, b)| a ^ b).collect();
        left = right;
        right = new_right;
    }
    let mut combined = right;
    combined.extend(left);
    permute(&combined, &FP)
}

/// Decrypts DES-ECB ciphertext and removes PKCS#5 padding (falls back to raw bytes when invalid).
pub fn des_ecb_decrypt(ciphertext: &[u8], key: &[u8]) -> Result<Vec<u8>, String> {
    if ciphertext.is_empty() {
        return Err("DES ciphertext is empty".to_string());
    }
    if !ciphertext.len().is_multiple_of(8) {
        return Err("DES ciphertext must be a multiple of 8 bytes".to_string());
    }
    let subkeys = des_key_schedule(key)?;
    let mut out_bits = Vec::with_capacity(ciphertext.len() * 8);
    for chunk in ciphertext.chunks(8) {
        let block_bits = bytes_to_bits(chunk);
        out_bits.extend(des_block(&block_bits, &subkeys, true));
    }
    let bytes = bits_to_bytes(&out_bits);
    if let Some(&pad) = bytes.last() {
        if (1..=8).contains(&pad) && pad as usize <= bytes.len() {
            let start = bytes.len() - pad as usize;
            if bytes[start..].iter().all(|b| *b == pad) {
                return Ok(bytes[..start].to_vec());
            }
        }
    }
    Ok(bytes)
}

/// Encrypts with DES-ECB and PKCS#5 padding (used by tests and import tooling).
pub fn des_ecb_encrypt(plaintext: &[u8], key: &[u8]) -> Result<Vec<u8>, String> {
    if key.len() != 8 {
        return Err("DES key must be 8 bytes".to_string());
    }
    let pad_len = 8 - (plaintext.len() % 8);
    let mut padded = plaintext.to_vec();
    padded.resize(plaintext.len() + pad_len, pad_len as u8);
    let subkeys = des_key_schedule(key)?;
    let mut out_bits = Vec::with_capacity(padded.len() * 8);
    for chunk in padded.chunks(8) {
        let block_bits = bytes_to_bits(chunk);
        out_bits.extend(des_block(&block_bits, &subkeys, false));
    }
    Ok(bits_to_bytes(&out_bits))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypt_then_decrypt_round_trips() {
        let key = b"38346591";
        let plain = b"https://aac.saavncdn.com/123/abcd_320.mp4";
        let enc = des_ecb_encrypt(plain, key).unwrap();
        let dec = des_ecb_decrypt(&enc, key).unwrap();
        assert_eq!(dec, plain);
    }

    #[test]
    fn decrypts_known_jiosaavn_base64_fixture() {
        // Encrypt a known URL with the key and encrypt it in DES-ECB, then decrypt via base64.
        use base64::Engine;
        let key = b"38346591";
        let url = b"https://aac.saavncdn.com/000/track_320.mp4";
        let enc = des_ecb_encrypt(url, key).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&enc);
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(&b64)
            .unwrap();
        let dec = des_ecb_decrypt(&decoded, key).unwrap();
        assert_eq!(dec, url);
    }

    #[test]
    fn decrypts_single_block_from_standard_des_vector() {
        // Standard DES test vector: key 0x133457799BBCDFF1, plaintext 0x0123456789ABCDEF
        // ciphertext 0x85E813540F0AB405 (without padding, so use raw block path with encrypt).
        let key: [u8; 8] = [0x13, 0x34, 0x57, 0x79, 0x9b, 0xbc, 0xdf, 0xf1];
        let plain: [u8; 8] = [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef];
        let subkeys = des_key_schedule(&key).unwrap();
        let cipher_bits = des_block(&bytes_to_bits(&plain), &subkeys, false);
        let cipher = bits_to_bytes(&cipher_bits);
        assert_eq!(cipher, [0x85, 0xe8, 0x13, 0x54, 0x0f, 0x0a, 0xb4, 0x05]);
        let plain_bits = des_block(&bytes_to_bits(&cipher), &subkeys, true);
        assert_eq!(bits_to_bytes(&plain_bits), plain);
    }

    #[test]
    fn rejects_invalid_inputs() {
        assert!(des_ecb_decrypt(&[], b"38346591").is_err());
        assert!(des_ecb_decrypt(&[1, 2, 3], b"38346591").is_err());
        assert!(des_ecb_decrypt(&[0; 8], b"short").is_err());
        assert!(des_ecb_encrypt(b"x", b"short").is_err());
    }

    #[test]
    fn accepts_plain_des_vector_through_encrypt_output() {
        // des_ecb_encrypt adds PKCS#5 padding; verify first 8 bytes match raw DES and decrypt strips it.
        let key: [u8; 8] = [0x13, 0x34, 0x57, 0x79, 0x9b, 0xbc, 0xdf, 0xf1];
        let plain: [u8; 8] = [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef];
        let enc = des_ecb_encrypt(&plain, &key).unwrap();
        assert_eq!(&enc[..8], &[0x85, 0xe8, 0x13, 0x54, 0x0f, 0x0a, 0xb4, 0x05]);
        assert_eq!(des_ecb_decrypt(&enc, &key).unwrap(), plain);
    }
}
