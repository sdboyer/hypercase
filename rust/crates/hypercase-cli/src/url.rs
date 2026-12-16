// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Whether a URL is one `report` takes as `--view-url`, as the Go
//! implementation decides it: Go's net/url.Parse of Go 1.27.3 parses it,
//! its scheme is http or https, its host isn't empty, and it has no space
//! or control character. This module follows the steps by which Parse
//! refuses such a URL, or finds no host in it, and nothing else of Parse:
//! it builds no URL.
//!
//! Its tests compare it with Go 1.27.3 over URLs that reach each of those
//! steps, Go's own tests among them. Where the two may differ untested:
//!
//! - Go reads `GODEBUG=urlstrictcolons=0` from the environment, under
//!   which Parse takes a host of more than one colon, as `example.com:1:2`,
//!   reading the last colon's digits as its port. This reads no
//!   environment, and refuses such a host, as Go does by default.
//! - A host in brackets is an IPv6 address, as Go's net/netip.ParseAddr
//!   reads one, with a zone after `%25`. This reads the address with
//!   [`std::net::Ipv6Addr`]'s parser, and takes any zone but an empty one,
//!   as netip does. The tests find the two agree on every address they
//!   give, of each form RFC 4291 writes; an address on which the two
//!   parsers differ would be taken by one and refused by the other.
//! - Go reads the command's arguments as bytes, and the command reads them
//!   lossily as UTF-8 (see `main`), so a byte that isn't UTF-8 reaches this
//!   as U+FFFD. Go 1.27.3 takes or refuses such a byte as it does U+FFFD,
//!   in each part of a URL, so the two take the same URLs; the report's
//!   link then has U+FFFD where Go's has the byte.

use std::net::Ipv6Addr;

/// Whether `s` is an absolute http or https URL, with a host, and no space
/// or control character. Go: absoluteURL.
pub(crate) fn absolute(s: &str) -> bool {
    if s.bytes().any(|c| c <= b' ' || c == 0x7f) {
        return false;
    }
    // Parse cuts the fragment off first, then the scheme, then the query.
    let (u, fragment) = s.split_once('#').unwrap_or((s, ""));
    let Some((scheme, rest)) = scheme(u) else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let rest = rest.split('?').next().unwrap_or(rest);
    // Without //, the URL is opaque or has a path alone, and no host.
    let Some(rest) = rest.strip_prefix("//") else {
        return false;
    };
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (user, host) = match authority.rfind('@') {
        Some(i) => (Some(&authority[..i]), &authority[i + 1..]),
        None => (None, authority),
    };
    !host.is_empty()
        && host_ok(host)
        && user.is_none_or(user_ok)
        && unescape(path, Mode::Other).is_some()
        && unescape(fragment, Mode::Other).is_some()
}

/// The scheme that starts `u`, and what follows its colon: letters, digits,
/// `+`, `-` and `.`, the first a letter. Go: getScheme, where `None` is its
/// error or its empty scheme.
fn scheme(u: &str) -> Option<(&str, &str)> {
    let end = u.find(|c: char| !(c.is_ascii_alphanumeric() || "+-.".contains(c)))?;
    let first = u.as_bytes().first()?;
    if end == 0 || u.as_bytes()[end] != b':' || !first.is_ascii_alphabetic() {
        return None;
    }
    Some((&u[..end], &u[end + 1..]))
}

/// Whether a host, with its port, is one Parse takes for an http or https
/// URL: an IPv6 address in brackets, or a name of the bytes a host may
/// have, and either with a port of digits after a colon, or none. Go:
/// parseHost.
fn host_ok(host: &str) -> bool {
    match host.rfind('[') {
        Some(0) => ip_literal_ok(host),
        Some(_) => false,
        None => {
            // A second colon is no port's, under Go 1.26's urlstrictcolons=1
            // for http and https.
            host.find(':').is_none_or(|i| port_ok(&host[i..]))
                && unescape(host, Mode::Host).is_some()
        }
    }
}

/// Whether a host that starts with `[` is an IPv6 address in brackets, with
/// a zone after `%25` or none, then a port or none. Go: parseHost's IP
/// literal, and net/netip.ParseAddr.
fn ip_literal_ok(host: &str) -> bool {
    let Some(close) = host.rfind(']') else {
        return false;
    };
    if !port_ok(&host[close + 1..]) {
        return false;
    }
    let name = &host[1..close];
    let unescaped = match name.find("%25") {
        Some(z) => unescape(&name[..z], Mode::Host)
            .zip(unescape(&name[z..], Mode::Zone))
            .map(|(addr, zone)| [addr, zone].concat()),
        None => unescape(name, Mode::Host),
    };
    let Some(unescaped) = unescaped else {
        return false;
    };
    // netip splits the zone off at the first %, and refuses an empty one.
    let (addr, zone) = match unescaped.iter().position(|&c| c == b'%') {
        Some(i) => (&unescaped[..i], Some(&unescaped[i + 1..])),
        None => (&unescaped[..], None),
    };
    zone.is_none_or(|z| !z.is_empty())
        && std::str::from_utf8(addr).is_ok_and(|a| a.parse::<Ipv6Addr>().is_ok())
}

/// Whether `p` is a port after a host: empty, or a colon and digits. Go:
/// validOptionalPort.
fn port_ok(p: &str) -> bool {
    p.is_empty()
        || p.strip_prefix(':')
            .is_some_and(|d| d.bytes().all(|c| c.is_ascii_digit()))
}

/// Whether a user's name and password, before the host's `@`, have only the
/// bytes Parse takes there, each `%` starting an escape. Go:
/// validUserinfo, and unescape of the name and the password.
fn user_ok(user: &str) -> bool {
    user.bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"-._:~!$&'()*+,;=%@".contains(&c))
        && unescape(user, Mode::Other).is_some()
}

/// Which part of a URL [`unescape`] reads. Go: encoding, of which Parse's
/// unescape tells only these apart.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// A host, or the address of an IPv6 address in brackets, before its
    /// zone. Go: encodeHost.
    Host,
    /// The zone of an IPv6 address in brackets, from its `%25`. Go:
    /// encodeZone.
    Zone,
    /// A path, a fragment, or a user's name or password. Go: encodePath,
    /// encodeFragment and encodeUserPassword.
    Other,
}

/// `s` with each escape, `%` and two hex digits, the byte they spell, or
/// `None` where Parse refuses it: a `%` not followed by two hex digits; in
/// a host, a byte a host may not have, or an escape of an ASCII byte but
/// `%25`; in a zone, a byte a host may not have, or an escape of one, but
/// `%25` and `%20`. Go: unescape.
fn unescape(s: &str, mode: Mode) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c != b'%' {
            if mode != Mode::Other && c.is_ascii() && !host_byte(c) {
                return None;
            }
            out.push(c);
            i += 1;
            continue;
        }
        let digits = b.get(i + 1..i + 3)?;
        let v = hex(digits[0])? << 4 | hex(digits[1])?;
        let pct25 = digits == b"25";
        match mode {
            Mode::Host if v.is_ascii() && !pct25 => return None,
            Mode::Zone if !pct25 && v != b' ' && !(v.is_ascii() && host_byte(v)) => return None,
            _ => {}
        }
        out.push(v);
        i += 3;
    }
    Some(out)
}

/// The value of a hex digit.
fn hex(c: u8) -> Option<u8> {
    char::from(c)
        .to_digit(16)
        .and_then(|d| u8::try_from(d).ok())
}

/// Whether a host may have the ASCII byte `c` as it is: a letter, a digit,
/// or one of `-._~!$&'()*+,;=:[]<>"`. Go: shouldEscape(c, encodeHost),
/// false.
fn host_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:[]<>\"".contains(&c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each want is what Go 1.27.3's absoluteURL, of cmd/hypercase, gives,
    /// with GODEBUG unset.
    #[test]
    fn absolute_urls() {
        let table: &[(&str, bool)] = &[
            // TestMarkdownUsage's, TestMarkdown's and TestMarkdownCut's.
            ("https://example.com/v", true),
            ("https://example.com/view/sheets.html", true),
            ("view.html", false),
            ("javascript:alert(1)", false),
            ("https://example.com/a b", false),
            ("", false),
            // The scheme.
            ("http://example.com", true),
            ("HTTP://example.com/", true),
            ("HtTpS://example.com/", true),
            ("ftp://example.com/", false),
            (":foo", false),
            ("1https://x", false),
            ("https//example.com", false),
            ("https:://example.com", false),
            ("http+s://example.com", false),
            // No host.
            ("https:example.com", false),
            ("https:/example.com", false),
            ("https:///example.com", false),
            ("https://", false),
            ("https:", false),
            ("https://?x", false),
            ("https://#x", false),
            ("https://user@/", false),
            // The query, the fragment and the path.
            ("https://example.com?x=1", true),
            ("https://example.com#frag", true),
            ("https://example.com/#%zz", false),
            ("https://example.com/#%41", true),
            ("https://example.com#a#b", true),
            ("https://example.com#%", false),
            ("https://example.com/a?b#c", true),
            ("https://example.com/%zz", false),
            ("https://example.com/%4", false),
            ("https://example.com/%41", true),
            ("https://example.com/a%20b", true),
            ("https://example.com/?%zz", true),
            ("https://example.com/?", true),
            ("https://example.com/??", true),
            ("https://example.com/é", true),
            ("https://example.com/é#é", true),
            ("https://example.com/path:with:colons", true),
            // Spaces and control characters.
            ("https://example.com/a\x7fb", false),
            ("https://example.com/\ta", false),
            ("https://ex ample.com", false),
            // The host's bytes and escapes.
            ("https://exämple.com/", true),
            ("https://exa%C3%A4mple.com/", true),
            ("https://exa%c3%a4mple.com/", true),
            ("https://exa%41mple.com/", false),
            ("https://exa%8gmple.com/", false),
            ("https://exa%25mple.com/", true),
            ("https://%80/", true),
            ("https://%25/", true),
            ("https://ex%", false),
            ("https://ex%4", false),
            ("https://exa{mple.com/", false),
            ("https://exa|mple.com/", false),
            ("https://exa\\mple.com/", false),
            ("https://exa^mple.com/", false),
            ("https://exa`mple.com/", false),
            ("https://exa}mple.com/", false),
            ("https://exa<mple>.com/", true),
            ("https://exa\"mple.com/", true),
            ("https://exa!$&'()*+,;=mple.com/", true),
            ("https://ex-a_m.p~le.com/", true),
            // The port.
            ("https://example.com:8080/", true),
            ("https://example.com:/", true),
            ("https://example.com:x/", false),
            ("https://example.com:80:90/", false),
            ("https://example.com:8080:/", false),
            ("https://::1/", false),
            ("https://:80/", true),
            ("https://:/", true),
            // A user's name and password.
            ("https://user@example.com/", true),
            ("https://user:pass@example.com/", true),
            ("https://user:pa:ss@example.com/", true),
            ("https://us%zzer@example.com/", false),
            ("https://us%41er@example.com/", true),
            ("https://us{er@example.com/", false),
            ("https://usér@example.com/", false),
            ("https://u-._~!$&'()*+,;=%41@example.com/", true),
            ("https://a@b@example.com/", true),
            ("https://@example.com/", true),
            // An IPv6 address in brackets, and its port.
            ("https://[::1]/", true),
            ("https://[::1]:8080/", true),
            ("https://[::1]:/", true),
            ("https://[::1]x/", false),
            ("https://[::1]%41/", false),
            ("https://[::1]:80:90/", false),
            ("https://[::1/", false),
            ("https://a[::1]/", false),
            ("https://[::1]]/", false),
            ("https://[]/", false),
            ("https://[%3A%3A1]/", false),
            ("https://[::1%C3%A4]/", false),
            // Its zone.
            ("https://[fe80::1%25en0]/", true),
            ("https://[fe80::1%25]/", false),
            ("https://[fe80::1%en0]/", false),
            ("https://[fe80::1%25en%200]/", true),
            ("https://[fe80::1%25en%2f0]/", false),
            ("https://[fe80::1%25en{]/", false),
            ("https://[::1%2525]/", true),
            ("https://[::1%25%41]/", true),
            ("https://[::1%25%C3%A4]/", false),
            ("https://[::1%25%25]/", true),
            ("https://[::1%25é]/", true),
            ("https://[::1%41]/", false),
            ("https://[1.2.3.4%25x]/", false),
            // The address, as netip reads it.
            ("https://[1.2.3.4]/", false),
            ("https://[::ffff:1.2.3.4]/", true),
            ("https://[::ffff:01.2.3.4]/", false),
            ("https://[::ffff:256.2.3.4]/", false),
            ("https://[::1.2.3.4]/", true),
            ("https://[1:2:3:4:5:6:1.2.3.4]/", true),
            ("https://[1:2:3:4:5:6:7:1.2.3.4]/", false),
            ("https://[1.2.3.4::]/", false),
            ("https://[::]/", true),
            ("https://[FE80::A]/", true),
            ("https://[1:2:3:4:5:6:7:8]/", true),
            ("https://[1:2:3:4:5:6:7:8:9]/", false),
            ("https://[1:2:3:4:5:6:7::8]/", false),
            ("https://[1::2:3:4:5:6:7]/", true),
            ("https://[::2:3:4:5:6:7:8]/", true),
            ("https://[1:2:3:4:5:6:7::]/", true),
            ("https://[12345::]/", false),
            ("https://[01234::]/", false),
            ("https://[0000::]/", true),
            ("https://[1::2::3]/", false),
            ("https://[:1]/", false),
            ("https://[1:]/", false),
            ("https://[:::]/", false),
            ("https://[::1::]/", false),
            ("https://[v1.fe]/", false),
            ("https://[g::1]/", false),
            ("https://[ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff]/", true),
            // U+FFFD, which a byte that isn't UTF-8 reaches this as.
            ("https://ex\u{fffd}ample.com/", true),
            ("https://example.com/\u{fffd}", true),
            ("https://example.com/?\u{fffd}", true),
            ("https://example.com/#\u{fffd}", true),
            ("https://us\u{fffd}@example.com/", false),
            ("https://[::1%25\u{fffd}]/", true),
            ("https://[::1\u{fffd}]/", false),
            ("\u{fffd}https://x/", false),
            ("https://example.com:\u{fffd}/", false),
        ];
        let wrong: Vec<String> = table
            .iter()
            .filter(|&&(s, want)| absolute(s) != want)
            .map(|&(s, want)| format!("{s:?}: want {want}"))
            .collect();
        assert!(wrong.is_empty(), "absolute differs from Go on {wrong:#?}");
    }
}
