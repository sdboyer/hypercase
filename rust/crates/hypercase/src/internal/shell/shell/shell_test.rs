// Ported from github.com/sdboyer/hypercase/internal/shell/shell_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::io::ErrorKind;
use std::process::Command;

use super::quote;

/// A word that needs no quotes is left as it is, and every other word is
/// quoted as each of quote's rules says, checked by the word it returns,
/// which needs no shell: the empty word, a leading =, which zsh reads as a
/// command to look up, a byte a shell reads specially, non-ASCII among
/// them, and a single quote, which ends the quotes, is escaped, and reopens
/// them. Then every word, quoted, reads back as itself, one argument, in a
/// POSIX shell and in zsh. That half runs sh, which a POSIX system has, and
/// zsh with no startup files, and skips the half of a shell that isn't
/// there, saying why. Go: TestQuote, whose words "\xff" and "a\xffb", which
/// aren't UTF-8, no `&str` holds.
#[test]
fn test_quote() {
    let plain = [
        "corp",
        "../a/b",
        "walkthrough/step05",
        "--root",
        "x=1,y:2@%+_",
        "a=b",
        "%x",
        "+x",
        "@x",
        ",x",
        ":x",
    ];
    for s in plain {
        assert_eq!(quote(s), s, "quote({s:?}) should leave it as it is");
    }
    let quoted = [
        ("", "''"),
        ("=corp", "'=corp'"),
        ("=", "'='"),
        ("my corp", "'my corp'"),
        ("../my corp", "'../my corp'"),
        (r#"a"b"#, r#"'a"b'"#),
        (r"a\b", r"'a\b'"),
        ("$HOME", "'$HOME'"),
        ("`date`", "'`date`'"),
        ("*", "'*'"),
        ("~", "'~'"),
        ("a;b", "'a;b'"),
        ("a|b&c", "'a|b&c'"),
        ("(x)", "'(x)'"),
        ("#x", "'#x'"),
        ("tab\there", "'tab\there'"),
        ("new\nline", "'new\nline'"),
        ("café", "'café'"),
        ("日本", "'日本'"),
        ("it's", r"'it'\''s'"),
        ("''", r"''\'''\'''"),
    ];
    let mut words: Vec<&str> = plain.to_vec();
    for (s, want) in quoted {
        assert_eq!(quote(s), want, "quote({s:?})");
        words.push(s);
    }
    // One shell reads every word back, each by a command of its own,
    // the commands' outputs ended by a NUL, as starting a shell for each
    // word can take a while. Go starts one for each.
    for (name, flags) in [("sh", &[][..]), ("zsh", &["-f"][..])] {
        let mut script = String::new();
        for s in &words {
            script += &format!(
                r#"set -- {}; printf '%s\n' "$#"; for a; do printf '[%s]' "$a"; done; printf '\0'
"#,
                quote(s)
            );
        }
        let out = match Command::new(name)
            .args(flags)
            .arg("-c")
            .arg(&script)
            .output()
        {
            Ok(out) => out,
            Err(err) if err.kind() == ErrorKind::NotFound => {
                eprintln!("test_quote: skipping {name}: no {name} to read the words back: {err}");
                continue;
            }
            Err(err) => panic!("{name} -c {script:?}: {err}"),
        };
        assert!(out.status.success(), "{name} -c {script:?}: {}", out.status);
        let outs: Vec<&[u8]> = out.stdout.split(|&c| c == 0).collect();
        assert_eq!(
            outs.len(),
            words.len() + 1,
            "{name} -c {script:?} gives {:?}, the output of other than one command for each word",
            String::from_utf8_lossy(&out.stdout)
        );
        for (s, got) in words.iter().zip(outs) {
            let want = format!("1\n[{s}]");
            assert_eq!(
                String::from_utf8_lossy(got),
                want,
                "quote({s:?}) = {}, which {name} reads as other than the one argument",
                quote(s)
            );
        }
    }
}
