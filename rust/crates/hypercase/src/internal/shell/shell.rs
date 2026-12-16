// Ported from github.com/sdboyer/hypercase/internal/shell/shell.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

/// `s` as one word of a shell command: as it is when it is not empty, each
/// of its bytes is one no shell reads specially, and its first isn't `=`,
/// which zsh reads as a command to look up; and otherwise in single quotes,
/// with each single quote in it written as
///
/// ```text
/// '\''
/// ```
///
/// It quotes for a shell with its default options. zsh with
/// magicequalsubst set, which is off by default, reads `x==ls`, which
/// quote leaves as it is, as `x=` and the path of ls.
pub fn quote(s: &str) -> String {
    if !s.is_empty() && !s.starts_with('=') && !s.chars().any(special) {
        return s.to_owned();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Whether a shell may read `r` as other than itself.
fn special(r: char) -> bool {
    !(r.is_ascii_alphanumeric() || "%+,-./:=@_".contains(r))
}

#[cfg(test)]
mod shell_test;
