// Slash-separated paths, after Go's path package (Go 1.27.3): Clean, Join,
// Split, Base, Dir, Ext, IsAbs and Match follow Go's.
// Copyright The Go Authors. Licensed under the BSD 3-Clause License, as Go is.

use std::error::Error as StdError;
use std::fmt;

use crate::Error;

/// The shortest path equivalent to p by purely lexical processing. Go:
/// `path.Clean`.
///
/// Clean drops empty and "." elements, and each ".." element together with
/// the element before it. A ".." at the start of a rooted path is dropped;
/// at the start of an unrooted one, it is kept. The result has no trailing
/// slash, except for "/" itself, and it is "." where nothing else remains.
pub fn clean(p: &str) -> String {
    let rooted = p.starts_with('/');
    let mut elems: Vec<&str> = Vec::new();
    for elem in p.split('/') {
        match elem {
            "" | "." => {}
            ".." => match elems.last() {
                Some(&last) if last != ".." => {
                    elems.pop();
                }
                _ if rooted => {}
                _ => elems.push(".."),
            },
            _ => elems.push(elem),
        }
    }
    let joined = elems.join("/");
    match (rooted, joined.is_empty()) {
        (true, _) => format!("/{joined}"),
        (false, true) => ".".to_owned(),
        (false, false) => joined,
    }
}

/// The elements joined with slashes, and cleaned. Empty elements are
/// ignored, and if all are empty, the result is empty. Go: `path.Join`.
pub fn join(elems: &[&str]) -> String {
    let nonempty: Vec<&str> = elems.iter().copied().filter(|e| !e.is_empty()).collect();
    if nonempty.is_empty() {
        return String::new();
    }
    clean(&nonempty.join("/"))
}

/// p split immediately after its final slash, into a directory and a file
/// name; the directory is empty where p has no slash. Go: `path.Split`.
pub fn split(p: &str) -> (&str, &str) {
    let i = p.rfind('/').map_or(0, |i| i + 1);
    p.split_at(i)
}

/// The last element of p, after trailing slashes are removed. Base is "."
/// for an empty path, and "/" for a path of only slashes. Go: `path.Base`.
pub fn base(p: &str) -> &str {
    if p.is_empty() {
        return ".";
    }
    let trimmed = p.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/";
    }
    split(trimmed).1
}

/// All but the last element of p, cleaned: "." where p has no slash. Go:
/// `path.Dir`.
pub fn dir(p: &str) -> String {
    clean(split(p).0)
}

/// The file name extension of p: the suffix of its last element from the
/// last dot, or empty where that element has no dot. Go: `path.Ext`.
pub fn ext(p: &str) -> &str {
    let name = split(p).1;
    name.rfind('.').map_or("", |i| &name[i..])
}

/// Whether p is rooted. Go: `path.IsAbs`.
pub fn is_abs(p: &str) -> bool {
    p.starts_with('/')
}

/// "syntax error in pattern": the error of `r#match` for a malformed
/// pattern. Go: `path.ErrBadPattern`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BadPattern;

impl fmt::Display for BadPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("syntax error in pattern")
    }
}

impl StdError for BadPattern {}

impl From<BadPattern> for Error {
    fn from(e: BadPattern) -> Error {
        Error::typed(e)
    }
}

/// Whether name matches the shell pattern, the whole of name. Go:
/// `path.Match`. The pattern syntax is:
///
/// ```text
/// pattern:
///     { term }
/// term:
///     '*'         matches any sequence of non-/ characters
///     '?'         matches any single non-/ character
///     '[' [ '^' ] { character-range } ']'
///                 character class (must be non-empty)
///     c           matches character c (c != '*', '?', '\\', '[')
///     '\\' c      matches character c
///
/// character-range:
///     c           matches character c (c != '\\', '-', ']')
///     '\\' c      matches character c
///     lo '-' hi   matches character c for lo <= c <= hi
/// ```
///
/// The only error is [`BadPattern`], for a malformed pattern, which match
/// reports whether name matches or not.
///
/// As Go's does, match matches the pattern a chunk at a time, a chunk being
/// the terms between one star and the next, and takes the first place in
/// name where each chunk matches. Where a character class that matches a
/// slash follows a star, it can fail to find a match that a later place
/// would give: `*[^z]*c` does not match `ab/c`.
pub fn r#match(pattern: &str, name: &str) -> Result<bool, Error> {
    let mut pattern = pattern.as_bytes();
    let mut name = name.as_bytes();
    'chunks: while !pattern.is_empty() {
        let (star, chunk, rest) = scan_chunk(pattern);
        pattern = rest;
        if star && chunk.is_empty() {
            // A trailing star matches the rest of name, unless it has a
            // slash.
            return Ok(!name.contains(&b'/'));
        }
        // The last chunk must match all that's left of name.
        let fits = |t: &[u8]| t.is_empty() || !pattern.is_empty();

        // The chunk where name starts.
        if let Some(t) = match_chunk(chunk, name)?
            && fits(t)
        {
            name = t;
            continue;
        }
        // After a star, the chunk past any bytes but a slash, the fewest
        // first.
        if star {
            let run = name.iter().position(|&b| b == b'/').unwrap_or(name.len());
            for i in 1..=run {
                if let Some(t) = match_chunk(chunk, &name[i..])?
                    && fits(t)
                {
                    name = t;
                    continue 'chunks;
                }
            }
        }
        // No match. The rest of the pattern must still be well formed.
        while !pattern.is_empty() {
            let (_, chunk, rest) = scan_chunk(pattern);
            pattern = rest;
            match_chunk(chunk, b"")?;
        }
        return Ok(false);
    }
    Ok(name.is_empty())
}

/// The leading stars of pattern, whether there are any, the chunk after
/// them up to the next star outside a character class, and the rest.
fn scan_chunk(pattern: &[u8]) -> (bool, &[u8], &[u8]) {
    let stars = pattern.iter().take_while(|&&b| b == b'*').count();
    let pattern = &pattern[stars..];
    let mut in_class = false;
    let mut i = 0;
    while i < pattern.len() {
        match pattern[i] {
            // An escaped byte is part of the chunk; a trailing backslash is
            // reported by match_chunk.
            b'\\' if i + 1 < pattern.len() => i += 1,
            b'[' => in_class = true,
            b']' => in_class = false,
            b'*' if !in_class => break,
            _ => {}
        }
        i += 1;
    }
    (stars > 0, &pattern[..i], &pattern[i..])
}

/// What remains of s after chunk matches its start, `None` where chunk
/// doesn't match there, or [`BadPattern`] where chunk is malformed. The
/// whole chunk is checked, even after it is known not to match.
fn match_chunk<'s>(mut chunk: &[u8], mut s: &'s [u8]) -> Result<Option<&'s [u8]>, Error> {
    let mut failed = false;
    while let Some(&c) = chunk.first() {
        failed = failed || s.is_empty();
        match c {
            b'[' => {
                let mut r = '\0';
                if !failed {
                    let n;
                    (r, n) = decode(s);
                    s = &s[n..];
                }
                chunk = &chunk[1..];
                let negated = chunk.first() == Some(&b'^');
                if negated {
                    chunk = &chunk[1..];
                }
                let mut matched = false;
                let mut ranges = 0;
                loop {
                    if chunk.first() == Some(&b']') && ranges > 0 {
                        chunk = &chunk[1..];
                        break;
                    }
                    let lo;
                    (lo, chunk) = class_char(chunk)?;
                    let mut hi = lo;
                    if chunk[0] == b'-' {
                        (hi, chunk) = class_char(&chunk[1..])?;
                    }
                    matched = matched || (lo <= r && r <= hi);
                    ranges += 1;
                }
                failed = failed || matched == negated;
            }
            b'?' => {
                if !failed {
                    failed = s[0] == b'/';
                    s = &s[decode(s).1..];
                }
                chunk = &chunk[1..];
            }
            _ => {
                if c == b'\\' {
                    chunk = &chunk[1..];
                    if chunk.is_empty() {
                        return Err(BadPattern.into());
                    }
                }
                if !failed {
                    failed = chunk[0] != s[0];
                    s = &s[1..];
                }
                chunk = &chunk[1..];
            }
        }
    }
    Ok((!failed).then_some(s))
}

/// The character of a character range at the start of chunk, unescaped,
/// and the rest of chunk, which must not be empty: a class is closed by a
/// `]` after it.
fn class_char(chunk: &[u8]) -> Result<(char, &[u8]), Error> {
    let chunk = match chunk {
        [] | [b'-' | b']', ..] => return Err(BadPattern.into()),
        [b'\\', rest @ ..] if !rest.is_empty() => rest,
        [b'\\'] => return Err(BadPattern.into()),
        _ => chunk,
    };
    let (r, n) = decode(chunk);
    let rest = &chunk[n..];
    if rest.is_empty() {
        return Err(BadPattern.into());
    }
    Ok((r, rest))
}

/// The character at the start of the non-empty s and its length in bytes,
/// or U+FFFD and 1 where s doesn't start with valid UTF-8, as at a byte
/// in the middle of a character.
fn decode(s: &[u8]) -> (char, usize) {
    let head = &s[..s.len().min(4)];
    let valid = match std::str::from_utf8(head) {
        Ok(v) => v,
        Err(e) => std::str::from_utf8(&head[..e.valid_up_to()]).unwrap_or_default(),
    };
    valid
        .chars()
        .next()
        .map_or((char::REPLACEMENT_CHARACTER, 1), |c| (c, c.len_utf8()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_cases() {
        // Go's path_test.go cleantests, and more.
        for (p, want) in [
            ("", "."),
            ("abc", "abc"),
            ("abc/def", "abc/def"),
            ("a/b/c", "a/b/c"),
            (".", "."),
            ("..", ".."),
            ("../..", "../.."),
            ("../../abc", "../../abc"),
            ("/abc", "/abc"),
            ("/", "/"),
            ("abc/", "abc"),
            ("abc/def/", "abc/def"),
            ("/abc/", "/abc"),
            ("abc//def//ghi", "abc/def/ghi"),
            ("//abc", "/abc"),
            ("///abc", "/abc"),
            ("abc/./def", "abc/def"),
            ("/./abc/def", "/abc/def"),
            ("abc/.", "abc"),
            ("abc/def/ghi/../jkl", "abc/def/jkl"),
            ("abc/def/../ghi/../jkl", "abc/jkl"),
            ("abc/def/..", "abc"),
            ("abc/def/../..", "."),
            ("/abc/def/../..", "/"),
            ("abc/def/../../..", ".."),
            ("/abc/def/../../..", "/"),
            ("abc/def/../../../ghi/jkl/../../../mno", "../../mno"),
            ("abc/./../def", "def"),
            ("abc//./../def", "def"),
            ("abc/../../././../def", "../../def"),
        ] {
            assert_eq!(clean(p), want, "clean({p:?})");
        }
    }

    #[test]
    fn join_split_base_dir_ext() {
        assert_eq!(join(&[]), "");
        assert_eq!(join(&["", ""]), "");
        assert_eq!(join(&["a", "b", "c"]), "a/b/c");
        assert_eq!(join(&["a", "", "c"]), "a/c");
        assert_eq!(join(&["", "b"]), "b");
        assert_eq!(join(&["/", "a"]), "/a");
        assert_eq!(join(&["a/", "../b"]), "b");
        assert_eq!(join(&["d", "."]), "d");
        assert_eq!(split("a/b"), ("a/", "b"));
        assert_eq!(split("a/b/"), ("a/b/", ""));
        assert_eq!(split("a"), ("", "a"));
        assert_eq!(split("/"), ("/", ""));
        for (p, want) in [
            ("", "."),
            (".", "."),
            ("/.", "."),
            ("/", "/"),
            ("////", "/"),
            ("x/", "x"),
            ("abc", "abc"),
            ("abc/def", "def"),
            ("a/b/.x", ".x"),
            ("a/b/c.", "c."),
            ("a/b/c.x", "c.x"),
        ] {
            assert_eq!(base(p), want, "base({p:?})");
        }
        for (p, want) in [
            ("", "."),
            (".", "."),
            ("/.", "/"),
            ("/", "/"),
            ("////", "/"),
            ("/foo", "/"),
            ("x/", "x"),
            ("abc", "."),
            ("abc/def", "abc"),
            ("abc////def", "abc"),
            ("a/b/.x", "a/b"),
            ("a/b/c.", "a/b"),
            ("a/b/c.x", "a/b"),
        ] {
            assert_eq!(dir(p), want, "dir({p:?})");
        }
        for (p, want) in [
            ("path.go", ".go"),
            ("path.pb.go", ".go"),
            ("a.dir/b", ""),
            ("a.dir/b.go", ".go"),
            ("a.dir/", ""),
        ] {
            assert_eq!(ext(p), want, "ext({p:?})");
        }
        assert!(is_abs("/a") && !is_abs("a") && !is_abs(""));
    }

    #[test]
    fn match_cases() {
        // Go's match_test.go matchTests: pattern, name, match, bad pattern.
        for (pattern, s, want, bad) in [
            ("abc", "abc", true, false),
            ("*", "abc", true, false),
            ("*c", "abc", true, false),
            ("a*", "a", true, false),
            ("a*", "abc", true, false),
            ("a*", "ab/c", false, false),
            ("a*/b", "abc/b", true, false),
            ("a*/b", "a/c/b", false, false),
            ("a*b*c*d*e*/f", "axbxcxdxe/f", true, false),
            ("a*b*c*d*e*/f", "axbxcxdxexxx/f", true, false),
            ("a*b*c*d*e*/f", "axbxcxdxe/xxx/f", false, false),
            ("a*b*c*d*e*/f", "axbxcxdxexxx/fff", false, false),
            ("a*b?c*x", "abxbbxdbxebxczzx", true, false),
            ("a*b?c*x", "abxbbxdbxebxczzy", false, false),
            ("ab[c]", "abc", true, false),
            ("ab[b-d]", "abc", true, false),
            ("ab[e-g]", "abc", false, false),
            ("ab[^c]", "abc", false, false),
            ("ab[^b-d]", "abc", false, false),
            ("ab[^e-g]", "abc", true, false),
            ("a\\*b", "a*b", true, false),
            ("a\\*b", "ab", false, false),
            ("a?b", "a☺b", true, false),
            ("a[^a]b", "a☺b", true, false),
            ("a???b", "a☺b", false, false),
            ("a[^a][^a][^a]b", "a☺b", false, false),
            ("[a-ζ]*", "α", true, false),
            ("*[a-ζ]", "A", false, false),
            ("a?b", "a/b", false, false),
            ("a*b", "a/b", false, false),
            ("[\\]a]", "]", true, false),
            ("[\\-]", "-", true, false),
            ("[x\\-]", "x", true, false),
            ("[x\\-]", "-", true, false),
            ("[x\\-]", "z", false, false),
            ("[\\-x]", "x", true, false),
            ("[\\-x]", "-", true, false),
            ("[\\-x]", "a", false, false),
            ("[]a]", "]", false, true),
            ("[-]", "-", false, true),
            ("[x-]", "x", false, true),
            ("[x-]", "-", false, true),
            ("[x-]", "z", false, true),
            ("[-x]", "x", false, true),
            ("[-x]", "-", false, true),
            ("[-x]", "a", false, true),
            ("\\", "a", false, true),
            ("[a-b-c]", "a", false, true),
            ("[", "a", false, true),
            ("[^", "a", false, true),
            ("[^bc", "a", false, true),
            ("a[", "a", false, true),
            ("a[", "ab", false, true),
            ("a[", "x", false, true),
            ("a/b[", "x", false, true),
            ("*x", "xxx", true, false),
            // A class that matches a slash after a star: the first place
            // the chunk matches is taken.
            ("*[^z]*c", "ab/c", false, false),
            ("a[/]b", "a/b", true, false),
            // A chunk tried from the middle of a character sees U+FFFD.
            ("*[\u{fffd}]", "é", true, false),
        ] {
            let got = r#match(pattern, s);
            match got {
                Ok(m) => {
                    assert!(!bad, "match({pattern:?}, {s:?}) = {m}, want a bad pattern");
                    assert_eq!(m, want, "match({pattern:?}, {s:?})");
                }
                Err(err) => {
                    assert!(bad, "match({pattern:?}, {s:?}): {err}");
                    assert!(err.downcast_ref::<BadPattern>().is_some());
                    assert_eq!(err.to_string(), "syntax error in pattern");
                }
            }
        }
    }
}
