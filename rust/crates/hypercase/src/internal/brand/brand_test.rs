// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::*;

/// Go: TestIconLink. The icon link's data URL holds the mark, byte for
/// byte, and none of the bytes a double-quoted attribute or a URL gives a
/// meaning of its own.
#[test]
fn test_icon_link() {
    const PRE: &str = r#"<link rel="icon" type="image/svg+xml" href="data:image/svg+xml,"#;
    const POST: &str = r#"">"#;
    let data = ICON_LINK
        .strip_prefix(PRE)
        .and_then(|d| d.strip_suffix(POST))
        .unwrap_or_else(|| panic!("the icon link is {:?}, want {PRE}…{POST}", &ICON_LINK[..80]));
    if let Some(i) = data.find(|c| "\"&<># \n\t".contains(c)) {
        panic!(
            "the icon link's data URL has {:?} at byte {i}",
            &data[i..i + 1]
        );
    }
    let bytes = data.as_bytes();
    let mut got = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap();
            got.push(u8::from_str_radix(hex, 16).unwrap());
            i += 3;
        } else {
            got.push(bytes[i]);
            i += 1;
        }
    }
    assert!(
        got == SVG.as_bytes(),
        "the icon link's data URL decodes to {} bytes, want hypercase.svg's {}",
        got.len(),
        SVG.len()
    );
}
