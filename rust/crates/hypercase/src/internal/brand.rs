// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! hypercase's mark, as the view's page takes it: the one file of it,
//! `internal/brand/hypercase.svg`, which Go's internal/brand embeds too.
//! The report doesn't show it: it writes what Go's report wrote at the
//! commit `third_party/hypercase` vendors, whose goldens it is compared
//! with. Go: package brand.

use std::sync::LazyLock;

/// The mark, a standalone SVG of 120 × 120 with no fonts and nothing it
/// loads. Go: brand.SVG.
pub const SVG: &str = include_str!("../../../../../internal/brand/hypercase.svg");

/// The link element that makes the mark a page's icon, with the mark in
/// the link as a data URL, so that a page of one file stays one file.
/// Go: brand.IconLink.
pub static ICON_LINK: LazyLock<String> = LazyLock::new(|| {
    format!(
        r#"<link rel="icon" type="image/svg+xml" href="data:image/svg+xml,{}">"#,
        escape(SVG)
    )
});

/// Writes s for a data URL in a double-quoted attribute: it keeps ASCII
/// letters and digits and -._~!$'()*+,;=:@/?, and writes every other byte
/// as % and two uppercase hex digits. Go: brand.escape.
fn escape(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut b = String::with_capacity(s.len() * 3 / 2);
    for &c in s.as_bytes() {
        if c.is_ascii_alphanumeric() || b"-._~!$'()*+,;=:@/?".contains(&c) {
            b.push(c as char);
            continue;
        }
        b.push('%');
        b.push(HEX[(c >> 4) as usize] as char);
        b.push(HEX[(c & 15) as usize] as char);
    }
    b
}

#[cfg(test)]
mod brand_test;
