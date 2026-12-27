//! `SetupTab`: registers a reactive UI tab inside Beat Saber's Gameplay Setup panel via BSML
//! (sections 2.13 and 5.8).

use crate::{
    bsml,
    runtime::{self, RootId},
    unity::get_or_add_component,
};
use bs_cordl::UnityEngine::RectTransform;
use reactive_quest_core::{AnyView, View};
use std::{cell::Cell, rc::Rc};

/// A tab registered in BSML's Gameplay Setup menu next to the song list.
#[derive(Clone)]
pub struct SetupTab {
    name: String,
    menu_type: u32,
    build: Rc<dyn Fn() -> AnyView>,
    root: Rc<Cell<Option<RootId>>>,
}

impl SetupTab {
    pub fn new<V: View>(name: impl Into<String>, build: impl Fn() -> V + 'static) -> Self {
        SetupTab {
            name: name.into(),
            menu_type: bsml::MENU_TYPE_ALL,
            build: Rc::new(move || build().into_any()),
            root: Rc::new(Cell::new(None)),
        }
    }

    /// Registers this tab in BSML's Gameplay Setup menu.
    pub fn add(&self) -> &Self {
        let build = self.build.clone();
        let root_slot = self.root.clone();
        bsml::gameplay_setup_tab(&self.name, self.menu_type, move |go, first_activation| {
            if go.is_null() {
                return Ok(());
            }
            let alive = root_slot.get().is_some_and(runtime::is_root_alive);
            if first_activation || !alive {
                if let Some(old) = root_slot.take() {
                    runtime::unmount_root(old);
                }
                let rect = get_or_add_component::<RectTransform>(go)?;
                let view = build();
                let id = runtime::mount_root(go.into_safe_ptr(), rect.into_safe_ptr(), view)?;
                root_slot.set(Some(id));
            } else if let Some(id) = root_slot.get() {
                runtime::set_root_active(id, true);
            }
            Ok(())
        });
        self
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}
