// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Base64 as Go's encoding/base64 writes and reads it with StdEncoding:
//! the standard alphabet of RFC 4648, padded with `=`. The view's model
//! has a section whose bytes aren't UTF-8 as their base64.

/// The standard alphabet, each character at its value.
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The base64 of `data`, padded. Go: StdEncoding.EncodeToString.
#[cfg(test)]
pub fn encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 0x3f) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The bytes whose base64 `s` is, or `None` where `s` is no padded base64.
/// Newlines and carriage returns are skipped, and the bits a final
/// character has past the last byte needn't be zero, as Go's decoder reads
/// them. Go: StdEncoding.DecodeString, whose error says at which byte the
/// input goes wrong, which nothing here shows.
pub fn decode(s: &str) -> Option<Vec<u8>> {
    let chars: Vec<u8> = s.bytes().filter(|&c| c != b'\n' && c != b'\r').collect();
    if !chars.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(chars.len() / 4 * 3);
    let quanta = chars.len() / 4;
    for (q, quantum) in chars.chunks(4).enumerate() {
        // Padding ends the input, after two or three characters.
        let pad = quantum.iter().rev().take_while(|&&c| c == b'=').count();
        if pad > 2 || (pad > 0 && q + 1 < quanta) {
            return None;
        }
        let mut n = 0u32;
        for &c in &quantum[..4 - pad] {
            let v = ALPHABET.iter().position(|&a| a == c)?;
            n = n << 6 | v as u32;
        }
        n <<= 6 * pad as u32;
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..3 - pad]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test vectors of RFC 4648, section 10, and bytes that aren't
    /// UTF-8, each encoded as Go's StdEncoding encodes it, and decoded back.
    #[test]
    fn vectors() {
        for (data, want) in [
            (&b""[..], ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (b"fooba", "Zm9vYmE="),
            (b"foobar", "Zm9vYmFy"),
            (b"magic \x89PNG\n", "bWFnaWMgiVBORwo="),
            (b"\xff\xfe\xfd", "//79"),
        ] {
            assert_eq!(encode(data), want, "encode({data:?})");
            assert_eq!(decode(want).as_deref(), Some(data), "decode({want:?})");
        }
    }

    /// What Go's StdEncoding.DecodeString reads, and what it refuses, as Go
    /// 1.27 gives them: newlines are skipped, a final character's spare bits
    /// are ignored, and padding is needed, only at the end.
    #[test]
    fn decoding() {
        for (s, want) in [
            ("YR==", Some(&b"a"[..])),
            ("YQ==", Some(b"a")),
            ("Zm9v\nYmFy", Some(b"foobar")),
            ("Zm9v\r\nYmE=", Some(b"fooba")),
            ("Zg=\n=", Some(b"f")),
            ("Zm9vYg=", None),
            ("Zm=v", None),
            ("Zg==Zg==", None),
            ("Zg", None),
            ("Z===", None),
            ("Zm9v!mFy", None),
        ] {
            assert_eq!(decode(s).as_deref(), want, "decode({s:?})");
        }
    }
}
