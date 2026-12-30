// Ported from github.com/sdboyer/hypercase/internal/hooks/hooks.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// Go's hooks are package variables of func type, which a test that sets
// one keeps from running in parallel. Here each is a thread-local cell:
// tests run on threads of their own, so a hook is seen only by the code on
// the thread of the test that set it.

use std::cell::RefCell;
use std::rc::Rc;

/// A hook that is told a step, or a path.
pub type StepHook = Rc<dyn Fn(&str)>;

/// A hook that is told a path, and may fail the write there.
pub type FailHook = Rc<dyn Fn(&str) -> Result<(), jenny::Error>>;

thread_local! {
    /// When set, called at each step of `archive::modify`: `lock`, which
    /// comes just before the lock is taken, `locked`, `read`, `renamed` and
    /// `unlock`, which comes just before the lock is released. It is called
    /// at each step of `archive::remove_file` too: `lock`, `locked`,
    /// `removed` and `unlock`; and of `archive::create_file`: `lock`,
    /// `locked`, `renamed` and `unlock`. Go: Modify.
    pub static MODIFY: RefCell<Option<StepHook>> = const { RefCell::new(None) };

    /// When set, runs in each write of `tempwrite` once the temp file is
    /// written, and synced where the write syncs, and before it is renamed
    /// over the file, and so in `archive::write_file` and
    /// `archive::create_file`, which write through it. In a write of
    /// `tempwrite::unsynced_with_dir` that makes the file's directory, it
    /// runs once the file is written in the temp directory, with the temp
    /// directory's path, before the temp directory is renamed. An error it
    /// returns fails the write before the rename. Go: AfterTemp.
    pub static AFTER_TEMP: RefCell<Option<FailHook>> = const { RefCell::new(None) };

    /// When set, runs in `snapshot::create` once it has made or found the
    /// input's directory, and before it takes the corpus root's lock to
    /// write the input there. Go: AfterMkdir.
    pub static AFTER_MKDIR: RefCell<Option<StepHook>> = const { RefCell::new(None) };

    /// When set, runs in `snapshot::extract` once each file is written. An
    /// error it returns fails the extract at that point. Go: ExtractFile.
    pub static EXTRACT_FILE: RefCell<Option<FailHook>> = const { RefCell::new(None) };
}
