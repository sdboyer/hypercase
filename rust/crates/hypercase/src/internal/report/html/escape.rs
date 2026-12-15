// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The escaping that Go's html/template gives a value in each context the
//! report's page puts one in, so that the page is the same, byte for byte,
//! as the Go implementation's. Each value is plain text, as every value the
//! page holds is: none is html/template's typed content.
//!
//! A value is bytes, which need not be UTF-8: a byte that isn't passes
//! through unchanged, as Go passes it.

/// What a value in HTML text, in a quoted attribute, or in an RCDATA
/// element's text is written as: the value with each of `"`, `&`, `'`,
/// `+`, `<` and `>` written as a character reference, and NUL as U+FFFD.
/// Every byte replaced is ASCII, so no byte of a UTF-8 character, nor any
/// byte that is not UTF-8, is.
fn escape_html(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &c in s {
        match c {
            0 => out.extend_from_slice("\u{fffd}".as_bytes()),
            b'"' => out.extend_from_slice(b"&#34;"),
            b'&' => out.extend_from_slice(b"&amp;"),
            b'\'' => out.extend_from_slice(b"&#39;"),
            b'+' => out.extend_from_slice(b"&#43;"),
            b'<' => out.extend_from_slice(b"&lt;"),
            b'>' => out.extend_from_slice(b"&gt;"),
            _ => out.push(c),
        }
    }
    out
}

/// A value in HTML text. Go: htmlEscaper.
pub(super) fn html_escaper(s: &[u8]) -> Vec<u8> {
    escape_html(s)
}

/// A value in a quoted attribute. Go: attrEscaper.
pub(super) fn attr_escaper(s: &[u8]) -> Vec<u8> {
    escape_html(s)
}

/// A value in the text of an RCDATA element, such as `<title>`. Go:
/// rcdataEscaper.
pub(super) fn rcdata_escaper(s: &[u8]) -> Vec<u8> {
    escape_html(s)
}

/// What a URL whose scheme isn't known to be safe is replaced with: a
/// fragment that names html/template's marker for a refused value.
const REFUSED_URL: &[u8] = b"#ZgotmplZ";

/// A value that starts a URL attribute: the value, unless it has a scheme
/// other than http, https or mailto, which is replaced with `#ZgotmplZ`.
/// A scheme is the text before the first colon, where that text holds no
/// slash, and is compared ignoring case as Unicode folds it. Go:
/// urlFilter.
pub(super) fn url_filter(s: &[u8]) -> Vec<u8> {
    if let Some(colon) = s.iter().position(|&c| c == b':') {
        let scheme = &s[..colon];
        if !scheme.contains(&b'/')
            && !["http", "https", "mailto"]
                .iter()
                .any(|safe| equal_fold(scheme, safe))
        {
            return REFUSED_URL.to_vec();
        }
    }
    s.to_vec()
}

/// Whether s, read as UTF-8, is the ASCII text `ascii` ignoring case, as
/// Unicode's simple case folding has it: a letter matches its other case,
/// and `s` matches U+017F, the long s, too. A byte that isn't UTF-8 matches
/// no letter.
fn equal_fold(s: &[u8], ascii: &str) -> bool {
    let Ok(s) = std::str::from_utf8(s) else {
        return false;
    };
    let mut want = ascii.chars();
    for c in s.chars() {
        let Some(w) = want.next() else {
            return false;
        };
        if !(c.eq_ignore_ascii_case(&w) || (w == 's' && c == '\u{17f}')) {
            return false;
        }
    }
    want.next().is_none()
}

/// A URL with each byte that a URL can't hold as it is percent-encoded,
/// leaving what is already percent-encoded alone: every byte but an ASCII
/// letter or digit, `-._~`, the reserved `!#$&*+,/:;=?@[]`, and a `%`
/// before two hex digits. Each byte encoded is `%` and its two hex digits,
/// in lower case. Go: urlNormalizer.
pub(super) fn url_normalizer(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() + 16);
    for (i, &c) in s.iter().enumerate() {
        let keep = match c {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => true,
            b'-' | b'.' | b'_' | b'~' => true,
            b'!' | b'#' | b'$' | b'&' | b'*' | b'+' | b',' | b'/' | b':' | b';' | b'=' | b'?'
            | b'@' | b'[' | b']' => true,
            b'%' => i + 2 < s.len() && s[i + 1].is_ascii_hexdigit() && s[i + 2].is_ascii_hexdigit(),
            _ => false,
        };
        if keep {
            out.push(c);
        } else {
            out.extend_from_slice(format!("%{c:02x}").as_bytes());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each want is what Go's html/template writes for the value.
    #[test]
    fn escapers() {
        let s = "a\"b&c'd+e<f>g\0h é\u{fffd}".as_bytes();
        let want = "a&#34;b&amp;c&#39;d&#43;e&lt;f&gt;g\u{fffd}h é\u{fffd}".as_bytes();
        assert_eq!(html_escaper(s), want);
        assert_eq!(attr_escaper(s), want);
        assert_eq!(rcdata_escaper(s), want);
        assert_eq!(html_escaper(b"\xff<"), b"\xff&lt;");

        for (url, want) in [
            ("https://example.com/a?b=c#d", "https://example.com/a?b=c#d"),
            ("HTTP://x", "HTTP://x"),
            ("mailto:a@b", "mailto:a@b"),
            ("javascript:alert(1)", "#ZgotmplZ"),
            ("httpſ://x", "httpſ://x"),
            ("ftp://x", "#ZgotmplZ"),
            ("a/b:c", "a/b:c"),
            ("", ""),
        ] {
            assert_eq!(
                url_filter(url.as_bytes()),
                want.as_bytes(),
                "url_filter({url:?})"
            );
        }

        for (url, want) in [
            ("https://x/a b", "https://x/a%20b"),
            ("a%41b", "a%41b"),
            ("a%4", "a%254"),
            ("%41", "%41"),
            ("a%zz", "a%25zz"),
            ("é'()\"<>", "%c3%a9%27%28%29%22%3c%3e"),
            ("!#$&*+,/:;=?@[]-._~", "!#$&*+,/:;=?@[]-._~"),
        ] {
            assert_eq!(
                url_normalizer(url.as_bytes()),
                want.as_bytes(),
                "url_normalizer({url:?})"
            );
        }
    }
}
