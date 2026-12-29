//! `mount` and `MountHandle`: mounting a reactive UI inside any existing Unity `GameObject`
//! (sections 2.13 and 5.8).

use crate::{
    runtime::{self, Game, RootId, guard},
    unity::{PendingObject, add_component, get_or_add_component},
};
use bs_cordl::UnityEngine::{GameObject, RectTransform, Transform, Vector2};
use quest_hook::libil2cpp::{Gc, Il2CppString};
use reactive_quest_core::{AnyView, View};
use std::{cell::Cell, rc::Rc};

/// Handle returned by [`mount`] and [`Floating::show`](crate::Floating::show).
///
/// Dropping a `MountHandle` does nothing; call [`MountHandle::unmount`] to remove the UI.
#[derive(Clone)]
pub struct MountHandle {
    root: Rc<Cell<Option<RootId>>>,
}

impl MountHandle {
    pub(crate) fn from_root(id: RootId) -> Self {
        MountHandle { root: Rc::new(Cell::new(Some(id))) }
    }

    pub(crate) fn empty() -> Self {
        MountHandle { root: Rc::new(Cell::new(None)) }
    }

    /// Removes the mounted UI and disposes its scope. Safe to call more than once.
    pub fn unmount(&self) {
        if let Some(id) = self.root.take() {
            guard("MountHandle::unmount", || {
                runtime::unmount_root(id);
                Ok(())
            });
        }
    }

    /// Returns whether the mounted UI is still alive.
    pub fn is_alive(&self) -> bool {
        self.root.get().is_some_and(runtime::is_root_alive)
    }
}

/// Mounts a reactive UI inside an existing Unity `GameObject` (creating a child `RQ_Mount`
/// container that stretches to fill `parent`, so [`MountHandle::unmount`] never destroys
/// `parent`).
pub fn mount<V: View>(parent: Gc<GameObject>, build: impl FnOnce() -> V) -> MountHandle {
    let mut handle = MountHandle::empty();
    let mut build = Some(build);
    guard("mount", || {
        if parent.is_null() {
            return Ok(());
        }
        let build = build.take().expect("called once");
        let id = mount_inner(parent, build().into_any())?;
        handle = MountHandle::from_root(id);
        Ok(())
    });
    handle
}

fn mount_inner(parent: Gc<GameObject>, view: AnyView) -> Game<RootId> {
    let parent_rect = get_or_add_component::<RectTransform>(parent)?;
    let parent_tf: Gc<Transform> = parent_rect.cast().expect("RectTransform is a Transform");

    let wrapper = GameObject::New_Il2CppString0(Il2CppString::new("RQ_Mount"))?;
    let pending = PendingObject(wrapper);
    let mut rect = add_component::<RectTransform>(wrapper)?;
    rect.SetParent__cordl_bool1(parent_tf, false)?;
    rect.set_anchorMin(Vector2 { x: 0.0, y: 0.0 })?;
    rect.set_anchorMax(Vector2 { x: 1.0, y: 1.0 })?;
    rect.set_offsetMin(Vector2 { x: 0.0, y: 0.0 })?;
    rect.set_offsetMax(Vector2 { x: 0.0, y: 0.0 })?;

    let id = runtime::mount_root_with_options(
        wrapper.into_safe_ptr(),
        rect.into_safe_ptr(),
        view,
        true,
    )?;
    pending.commit();
    Ok(id)
}
