// Ported from github.com/sdboyer/hypercase/internal/registrytest/registrytest.go (8359db6).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// Go builds the every-field value by reflection (Populated), and fails the
// test on an unexported field, a field tagged json:"-" or a kind a registry
// can't hold. Here each registry type gives that value itself, as a struct
// literal with no `..`, so a field added to the type and not to its value
// fails to compile, and reflection's failures can't arise: Go's
// TestPopulatedRefuses has no counterpart.

use serde::Serialize;
use serde_json::Value;

use crate::internal::json;
use crate::internal::registry::{
    Check, Classifier, CrossCheck, Flaw, Format, Hypothesis, IssueLink, Morphism, Output, Path,
    Perturbation, Predicate, Prediction, Property, Registry, Suite, TypeName, Update,
};
use crate::internal::root::parse_repo_dir;

/// A registry type with a value whose every field is set: each string
/// `"x"`, each value the encoding reads and writes as a string read from
/// `"x"`, each map's one key `"*"`, each bool true and each number 1, each
/// list and map holding one element, and each optional value present. What
/// the registry's encoding writes for it is its `Serialize`. Go: Populated,
/// by reflection.
pub trait Populated: Sized + Serialize {
    /// The value with every field set, written as a struct literal with no
    /// `..`.
    fn populated() -> Self;
}

/// What the registry's encoding writes for `T` with every field set, read
/// back as Go's `any`: every key, with one element in each list and map.
pub fn full<T: Populated>() -> Value {
    let data = json::marshal(&T::populated()).expect("a populated value encodes");
    serde_json::from_slice(&data).expect("serde_json reads what it writes")
}

/// The key paths of what the registry's encoding writes for `T` with every
/// field set, sorted, each once: a key, under its parent's as
/// `parent.key`, `parent[].key` under a list, and `parent.*.key` under a
/// map.
pub fn key_paths<T: Populated>() -> Vec<String> {
    // STACK: recursion as deep as the value's nesting.
    fn walk(v: &Value, prefix: &str, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                for (k, c) in m {
                    out.push(format!("{prefix}{k}"));
                    walk(c, &format!("{prefix}{k}."), out);
                }
            }
            Value::Array(l) => {
                let under = format!("{}[].", prefix.strip_suffix('.').unwrap_or(prefix));
                for c in l {
                    walk(c, &under, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(&full::<T>(), "", &mut out);
    out.sort();
    out.dedup();
    out
}

impl Populated for Registry {
    fn populated() -> Registry {
        Registry {
            version: 1,
            corpus_root: parse_repo_dir("x").expect("x is a directory of a repository"),
            test_files: vec!["x".to_owned()],
            target: "x".to_owned(),
            update: Update::populated(),
            root_package: true,
            codes: true,
            positions: true,
            issue_links: vec![IssueLink::populated()],
            flaws: vec![Flaw::populated()],
            properties: vec![Property::populated()],
            formats: vec![Format::populated()],
            morphisms: vec![Morphism::populated()],
            suites: vec![Suite::populated()],
            checks: Some(vec![Check::populated()]),
        }
    }
}

impl Populated for Update {
    fn populated() -> Update {
        Update {
            dir: parse_repo_dir("x").expect("x is a directory of a repository"),
            command: "x".to_owned(),
        }
    }
}

impl Populated for IssueLink {
    fn populated() -> IssueLink {
        IssueLink {
            pattern: "x".to_owned(),
            url: "x".to_owned(),
        }
    }
}

impl Populated for Flaw {
    fn populated() -> Flaw {
        Flaw {
            name: "x".to_owned(),
            description: "x".to_owned(),
        }
    }
}

impl Populated for Property {
    fn populated() -> Property {
        Property {
            name: "x".to_owned(),
            description: "x".to_owned(),
        }
    }
}

impl Populated for Format {
    fn populated() -> Format {
        Format {
            dir: "x".to_owned(),
            description: "x".to_owned(),
            r#type: TypeName::populated(),
            perturbations: vec![Perturbation::populated()],
        }
    }
}

impl Populated for Perturbation {
    fn populated() -> Perturbation {
        Perturbation {
            name: "x".to_owned(),
            description: "x".to_owned(),
            gives: vec!["x".to_owned()],
            keeps: vec!["x".to_owned()],
            probe: true,
            owned: true,
        }
    }
}

impl Populated for Morphism {
    fn populated() -> Morphism {
        Morphism {
            name: "x".to_owned(),
            description: "x".to_owned(),
            input: TypeName::populated(),
            product: TypeName::populated(),
            owned: true,
            file: true,
            corpora: vec!["x".to_owned()],
            paths: vec![Path::populated()],
            outputs: vec![Output::populated()],
            product_files: vec![Output::populated()],
        }
    }
}

impl Populated for Suite {
    fn populated() -> Suite {
        Suite {
            name: "x".to_owned(),
            description: "x".to_owned(),
            consumes: TypeName::populated(),
            corpora: vec!["x".to_owned()],
            paths: vec![Path::populated()],
            probe: Some(true),
            outputs: vec![Output::populated()],
            classifier: Some(Classifier::populated()),
        }
    }
}

impl Populated for TypeName {
    fn populated() -> TypeName {
        TypeName {
            spelling: "x".to_owned(),
            path: "x".to_owned(),
        }
    }
}

impl Populated for Path {
    fn populated() -> Path {
        Path {
            corpus: "x".to_owned(),
            morphisms: vec!["x".to_owned()],
        }
    }
}

impl Populated for Check {
    fn populated() -> Check {
        Check {
            name: "x".to_owned(),
            description: "x".to_owned(),
            hypothesis: Some(Hypothesis::populated()),
            cross_check: Some(CrossCheck::populated()),
        }
    }
}

impl Populated for CrossCheck {
    fn populated() -> CrossCheck {
        CrossCheck {
            tests: vec!["x".to_owned()],
            files: vec!["x".to_owned()],
        }
    }
}

impl Populated for Hypothesis {
    fn populated() -> Hypothesis {
        Hypothesis {
            property: "x".to_owned(),
            predicate: Some(Predicate::populated()),
            predictions: vec![Prediction::populated()],
        }
    }
}

impl Populated for Predicate {
    fn populated() -> Predicate {
        Predicate {
            description: "x".to_owned(),
            consumes: TypeName::populated(),
            corpora: vec!["x".to_owned()],
            paths: vec![Path::populated()],
        }
    }
}

impl Populated for Prediction {
    fn populated() -> Prediction {
        Prediction {
            test: "x".to_owned(),
            p: "x".to_owned(),
            anti_p: "x".to_owned(),
            same_outcome: true,
        }
    }
}

impl Populated for Classifier {
    fn populated() -> Classifier {
        Classifier {
            name: "x".to_owned(),
            description: "x".to_owned(),
        }
    }
}

impl Populated for Output {
    fn populated() -> Output {
        Output {
            pattern: "x".to_owned(),
            description: "x".to_owned(),
            inputs: "x".to_owned(),
        }
    }
}

#[cfg(test)]
mod registrytest_test;
