use crate::runtime::rt;

/// Runs `f` without following what it reads.
pub fn untracked<R>(f: impl FnOnce() -> R) -> R {
    let rt = rt();
    rt.within(None, rt.owner(), f)
}
