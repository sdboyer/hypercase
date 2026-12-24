// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! UTF-8 text in bytes that need not be UTF-8, read as the Go
//! implementation reads it: a byte that starts no valid character is
//! U+FFFD, one byte wide.

/// The character that starts s, and its width in bytes: U+FFFD of width 1
/// where s doesn't start with a valid character, and of width 0 where s is
/// empty.
pub(crate) fn first_char(s: &[u8]) -> (char, usize) {
    match s.utf8_chunks().next() {
        None => (char::REPLACEMENT_CHARACTER, 0),
        Some(chunk) => match chunk.valid().chars().next() {
            Some(c) => (c, c.len_utf8()),
            None => (char::REPLACEMENT_CHARACTER, 1),
        },
    }
}

/// The character that ends s, and its width in bytes: U+FFFD of width 1
/// where s doesn't end with a valid character, and of width 0 where s is
/// empty.
pub(crate) fn last_char(s: &[u8]) -> (char, usize) {
    if s.is_empty() {
        return (char::REPLACEMENT_CHARACTER, 0);
    }
    for w in 1..=s.len().min(4) {
        if let Ok(tail) = std::str::from_utf8(&s[s.len() - w..]) {
            let mut chars = tail.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                return (c, w);
            }
        }
    }
    (char::REPLACEMENT_CHARACTER, 1)
}

/// The bytes as a string, each byte that starts no valid character
/// replaced by U+FFFD, as [`first_char`] reads them one by one: as Go's
/// fmt writes bytes that aren't UTF-8 into a string that is.
pub(crate) fn to_string(s: &[u8]) -> String {
    let mut out = String::with_capacity(s.len());
    for chunk in s.utf8_chunks() {
        out.push_str(chunk.valid());
        for _ in chunk.invalid() {
            out.push(char::REPLACEMENT_CHARACTER);
        }
    }
    out
}

/// Appends the UTF-8 of the character r to buf, or of U+FFFD where r is no
/// character: a surrogate, or above U+10FFFF.
pub(crate) fn push_char(buf: &mut Vec<u8>, r: u32) {
    let c = char::from_u32(r).unwrap_or(char::REPLACEMENT_CHARACTER);
    buf.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// to_string reads the bytes as first_char does, one character at a
    /// time, so a character cut short is a U+FFFD for each of its bytes,
    /// where String::from_utf8_lossy gives one for the whole.
    #[test]
    fn strings() {
        for (s, want) in [
            (&b""[..], ""),
            (b"a\xe2\x82b", "a\u{fffd}\u{fffd}b"),
            (b"\xf0\x9f\x98", "\u{fffd}\u{fffd}\u{fffd}"),
            (b"\xff\xe2\x82\xac", "\u{fffd}\u{20ac}"),
        ] {
            assert_eq!(to_string(s), want, "to_string({s:?})");
        }
    }

    /// Each want is what Go's utf8.DecodeRune, utf8.DecodeLastRune and
    /// utf8.AppendRune give.
    #[test]
    fn chars() {
        const R: char = char::REPLACEMENT_CHARACTER;
        for (s, first, last) in [
            (&b""[..], (R, 0), (R, 0)),
            (b"a", ('a', 1), ('a', 1)),
            ("é€".as_bytes(), ('é', 2), ('€', 3)),
            (b"\xff", (R, 1), (R, 1)),
            (b"\xe2\x82", (R, 1), (R, 1)),
            (b"a\x80", ('a', 1), (R, 1)),
            (b"\x80\xe2\x82\xac", (R, 1), ('€', 3)),
            (
                "\u{10ffff}".as_bytes(),
                ('\u{10ffff}', 4),
                ('\u{10ffff}', 4),
            ),
            (b"\xed\xa0\x80", (R, 1), (R, 1)),
        ] {
            assert_eq!(first_char(s), first, "first_char({s:?})");
            assert_eq!(last_char(s), last, "last_char({s:?})");
        }
        let mut buf = Vec::new();
        for r in [0x61, 0xe9, 0xd800, 0x110000, 0x1f600] {
            push_char(&mut buf, r);
        }
        assert_eq!(buf, "aé\u{fffd}\u{fffd}😀".as_bytes());
    }
}
