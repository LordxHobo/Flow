//! Where what is being dragged would go if it were let go now. The places that take files say so
//! while they are drawn; the label at the pointer, in Flow and in Windows, is made from it.
use flow_core::history::title;
use flow_core::names::{self, Drop};
use gpui::Modifiers;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

#[derive(Clone)]
enum Aim {
    Into(Vec<PathBuf>, PathBuf),
    Pin,
}

thread_local! {
    static AIM: RefCell<Option<Aim>> = const { RefCell::new(None) };
    /// The same for the picture before this one. What hangs on the pointer is made before the
    /// places under it are drawn.
    static BEFORE: RefCell<Option<Aim>> = const { RefCell::new(None) };
    /// From another program: whether Ctrl and Shift are down, which the window is not told then,
    /// and whether what is dragged may be moved at all.
    static OUTSIDE: Cell<(bool, bool, bool)> = const { Cell::new((false, false, true)) };
}

/// A new picture begins.
pub fn nowhere() {
    BEFORE.set(AIM.take());
}
pub fn into(from: &[PathBuf], to: &Path) {
    AIM.set(Some(Aim::Into(from.to_vec(), to.to_path_buf())));
}
pub fn pin() {
    AIM.set(Some(Aim::Pin));
}
#[cfg(windows)]
pub fn set_outside(ctrl: bool, shift: bool, may_move: bool) {
    OUTSIDE.set((ctrl, shift, may_move));
}

pub fn kind(from: &[PathBuf], to: &Path, outside: bool, keys: Modifiers) -> Drop {
    if outside && cfg!(windows) {
        let (ctrl, shift, may_move) = OUTSIDE.get();
        return names::drop_kind(from, to, ctrl, shift, may_move);
    }
    names::drop_kind(from, to, keys.control, keys.shift, true)
}

/// For a drag from another program. The second is for pinning.
#[cfg(windows)]
pub fn outside() -> (Drop, bool) {
    AIM.with_borrow(|aim| match aim {
        Some(Aim::Into(from, to)) => (kind(from, to, true, Modifiers::default()), false),
        Some(Aim::Pin) => (Drop::Nothing, true),
        None => (Drop::Nothing, false),
    })
}

/// What to write beside the pointer.
pub fn words(keys: Modifiers) -> Option<String> {
    BEFORE.with_borrow(|aim| match aim.as_ref()? {
        Aim::Into(from, to) => match kind(from, to, false, keys) {
            Drop::Copy => Some(format!("Copy to {}", title(to))),
            Drop::Move => Some(format!("Move to {}", title(to))),
            Drop::Nothing => None,
        },
        Aim::Pin => Some("Pin to sidebar".into()),
    })
}
