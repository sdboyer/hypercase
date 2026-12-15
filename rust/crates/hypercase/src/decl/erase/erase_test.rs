// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The erased forms of decl's generic declarations, run as the runner runs
//! them. Go has no test of erase.go of its own: the root package's tests
//! run the forms through registrations.

use std::any::{TypeId, type_name};
use std::collections::BTreeMap;
use std::rc::Rc;

use jenny::fs::Fs;
use jenny::{Files, Jenny, r#for, new_file};

use crate::archive::{Name, View};
use crate::decl::{CorpusType, CorpusView, Perturbation, Property, Type};

struct Sheet(CorpusView);

impl CorpusType for Sheet {
    fn from_view(view: CorpusView) -> Sheet {
        Sheet(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

fn view(files: &[(&str, &str)]) -> View {
    View::new(
        files
            .iter()
            .map(|(p, d)| (p.to_string(), d.as_bytes().to_vec()))
            .collect::<BTreeMap<_, _>>(),
    )
}

fn property(name: &'static str) -> Property {
    Property {
        name: Name::new(name),
        description: "A fact.".to_owned(),
    }
}

/// The perturbation the corpus type lists: it doubles sheet/A1, and its probe
/// declines a base without one.
fn doubled() -> Perturbation<Sheet> {
    Perturbation {
        name: Name::new("doubled"),
        description: "Doubles A1.".to_owned(),
        gives: vec![property("doubled")],
        keeps: vec![property("circular")],
        probe: Some(Rc::new(|s: &Sheet| match s.view().read_file("sheet/A1") {
            Ok(_) => Ok(()),
            Err(_) => Err("it has no A1".to_owned()),
        })),
        jenny: r#for::<Sheet>([]).new("doubled", |s: &Sheet| -> Result<Files, jenny::Error> {
            let a1 = s.view().read_file("sheet/A1")?;
            Ok(Files(vec![
                new_file("sheet/A1", [a1.clone(), a1].concat(), &[]).into(),
            ]))
        }),
    }
}

/// A corpus type's erased form makes a case of the type from an input view,
/// and erases its perturbations, whose probe and jenny receive that case.
#[test]
fn test_erased_type() {
    let t = Type {
        dir: Name::new("sheet"),
        description: "A sheet.".to_owned(),
        perturbations: vec![doubled()],
    }
    .erase();
    assert_eq!(
        (t.dir.as_str(), t.description.as_str()),
        ("sheet", "A sheet.")
    );
    assert_eq!(t.type_id, TypeId::of::<Sheet>());
    assert_eq!(t.type_name, type_name::<Sheet>());
    let case = (t.new)(view(&[("sheet/A1", "1\n")]));
    let sheet = case.downcast_ref::<Sheet>().expect("a case of the type");
    assert_eq!(sheet.view().read_file("sheet/A1").unwrap(), b"1\n");

    let [tr] = &t.perturbations[..] else {
        panic!(
            "the type lists one perturbation, and erases {}",
            t.perturbations.len()
        );
    };
    assert_eq!(tr.name.as_str(), "doubled");
    assert_eq!(tr.type_id, TypeId::of::<Sheet>());
    assert_eq!(tr.type_name, type_name::<Sheet>());
    assert_eq!(tr.gives, vec![property("doubled")]);
    assert_eq!(tr.keeps, vec![property("circular")]);
    let probe = tr.probe.as_ref().expect("the perturbation's probe");
    assert_eq!(probe(&view(&[("sheet/A1", "1\n")])), Ok(()));
    assert_eq!(
        probe(&view(&[("sheet/B1", "1\n")])),
        Err("it has no A1".to_owned())
    );
    let generate = tr.generate.as_ref().expect("the perturbation's jenny");
    let made = generate(&view(&[("sheet/A1", "1\n")])).expect("the variant's files");
    assert_eq!(made.read_file("sheet/A1").unwrap(), b"1\n1\n");
    assert!(generate(&view(&[])).is_err());

    let bare = Perturbation {
        probe: None,
        ..doubled()
    }
    .erase();
    assert!(bare.probe.is_none());
}

/// A perturbation whose jenny is the zero Jenny erases to one with no jenny,
/// which registration refuses, as Go's erases a zero Jenny to a nil
/// Generate.
#[test]
fn test_erased_perturbation_zero_jenny() {
    let tr = Perturbation {
        jenny: Jenny::default(),
        ..doubled()
    }
    .erase();
    assert!(tr.generate.is_none());
}
