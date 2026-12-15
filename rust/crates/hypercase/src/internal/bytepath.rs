// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Slash paths held as bytes, as git records them: [`jenny::fs`]'s path
//! functions, Go's `path` package, for paths that need not be UTF-8.

/// The shortest path equivalent to p, by its text alone: empty and "."
/// elements are dropped, and each ".." with the element before it; a ".."
/// at the start of a rooted path is dropped, and kept at the start of an
/// unrooted one. The result has no trailing slash, unless it is "/", and is
/// "." where nothing else remains. Go: `path.Clean`.
pub fn clean(p: &[u8]) -> Vec<u8> {
    let rooted = p.first() == Some(&b'/');
    let mut elems: Vec<&[u8]> = Vec::new();
    for elem in p.split(|&c| c == b'/') {
        match elem {
            b"" | b"." => {}
            b".." => match elems.last() {
                Some(&last) if last != b".." => {
                    elems.pop();
                }
                _ if rooted => {}
                _ => elems.push(elem),
            },
            _ => elems.push(elem),
        }
    }
    let joined = elems.join(&b'/');
    match (rooted, joined.is_empty()) {
        (true, _) => [b"/", joined.as_slice()].concat(),
        (false, true) => b".".to_vec(),
        (false, false) => joined,
    }
}

/// The elements joined with slashes, and cleaned. Empty elements are
/// ignored, and if all are empty, the result is empty. Go: `path.Join`.
pub fn join(elems: &[&[u8]]) -> Vec<u8> {
    let nonempty: Vec<&[u8]> = elems.iter().copied().filter(|e| !e.is_empty()).collect();
    if nonempty.is_empty() {
        return Vec::new();
    }
    clean(&nonempty.join(&b'/'))
}

/// The last element of p, after trailing slashes are removed: "." for an
/// empty path, and "/" for one of slashes alone. Go: `path.Base`.
pub fn base(p: &[u8]) -> &[u8] {
    if p.is_empty() {
        return b".";
    }
    let end = p.iter().rposition(|&c| c != b'/').map_or(0, |i| i + 1);
    if end == 0 {
        return b"/";
    }
    let p = &p[..end];
    let start = p.iter().rposition(|&c| c == b'/').map_or(0, |i| i + 1);
    &p[start..]
}

/// All but the last element of p, cleaned: "." where p has no slash. Go:
/// `path.Dir`.
pub fn dir(p: &[u8]) -> Vec<u8> {
    let cut = p.iter().rposition(|&c| c == b'/').map_or(0, |i| i + 1);
    clean(&p[..cut])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each answer is the str function's of jenny::fs, which follows Go's,
    /// and bytes that aren't UTF-8 are elements like any other.
    #[test]
    fn as_jenny_fs() {
        for p in [
            "",
            ".",
            "..",
            "/",
            "//",
            "a",
            "a/",
            "/a",
            "a/b",
            "a//b/",
            "a/./b",
            "a/../b",
            "../../a",
            "/../a",
            "a/b/../..",
            "a/b/../../..",
            "abc/./../def",
            "x/.",
        ] {
            let b = p.as_bytes();
            assert_eq!(clean(b), jenny::fs::clean(p).as_bytes(), "clean({p:?})");
            assert_eq!(base(b), jenny::fs::base(p).as_bytes(), "base({p:?})");
            assert_eq!(dir(b), jenny::fs::dir(p).as_bytes(), "dir({p:?})");
            for q in ["", "c", "../d", "/e"] {
                assert_eq!(
                    join(&[b, q.as_bytes()]),
                    jenny::fs::join(&[p, q]).as_bytes(),
                    "join({p:?}, {q:?})"
                );
            }
        }
        assert_eq!(join(&[b"d\xff", b"x"]), b"d\xff/x");
        assert_eq!(base(b"d\xff/y\xfe"), b"y\xfe");
        assert_eq!(dir(b"d\xff/y\xfe"), b"d\xff");
    }
}
