//! `Floating`: a world-space curved VR panel with its own `Canvas`, `CurvedCanvasSettings`, and
//! `VRGraphicRaycaster` (sections 2.13 and 5.8).

use crate::{
    bsml,
    log::error,
    mount::MountHandle,
    runtime::{self, Game, guard},
    unity::add_component,
};
use bs_cordl::{
    HMUI::CurvedCanvasSettings,
    UnityEngine::{Canvas, GameObject, Quaternion, RectTransform, RenderMode, Vector2, Vector3},
    VRUIControls::VRGraphicRaycaster,
};
use quest_hook::libil2cpp::Il2CppString;
use reactive_quest_core::{AnyView, View};
use std::rc::Rc;

/// Beat Saber's standard UI canvas scale: 1 UI unit = 0.02 meters (2 cm).
const UI_SCALE: f32 = 0.02;

/// A floating reactive UI panel placed in 3D VR world space.
pub struct Floating {
    width: f32,
    height: f32,
    position: (f32, f32, f32),
    euler: (f32, f32, f32),
    radius: f32,
    build: Rc<dyn Fn() -> AnyView>,
}

impl Floating {
    pub fn new<V: View>(width: f32, height: f32, build: impl Fn() -> V + 'static) -> Self {
        Floating {
            width,
            height,
            position: (0.0, 1.5, 2.0),
            euler: (0.0, 0.0, 0.0),
            radius: 140.0,
            build: Rc::new(move || build().into_any()),
        }
    }

    /// Sets the world-space position in meters.
    pub fn at(mut self, x: f32, y: f32, z: f32) -> Self {
        self.position = (x, y, z);
        self
    }

    /// Sets the world-space rotation in Euler degrees.
    pub fn rotation(mut self, x: f32, y: f32, z: f32) -> Self {
        self.euler = (x, y, z);
        self
    }

    /// Sets the curve radius (default `140.0`; `0.0` for a flat panel).
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// Spawns the floating panel in the world and returns a [`MountHandle`].
    ///
    /// Dropping the returned handle does nothing; call [`MountHandle::unmount`] to remove the
    /// panel.
    pub fn show(&self) -> MountHandle {
        let mut root_id = None;
        guard("Floating::show", || {
            root_id = Some(self.show_inner()?);
            Ok(())
        });
        match root_id {
            Some(id) => MountHandle::from_root(id),
            None => {
                error!("Floating::show: failed to spawn floating panel");
                MountHandle::empty()
            }
        }
    }

    fn show_inner(&self) -> Game<runtime::RootId> {
        let go = GameObject::New_Il2CppString0(Il2CppString::new("RQ_Floating"))?;
        let mut rect = add_component::<RectTransform>(go)?;
        rect.set_sizeDelta(Vector2 { x: self.width, y: self.height })?;
        rect.set_localScale(Vector3 { x: UI_SCALE, y: UI_SCALE, z: UI_SCALE })?;
        rect.set_position(Vector3 { x: self.position.0, y: self.position.1, z: self.position.2 })?;
        rect.set_rotation(Quaternion::Euler_f32_f32_f32_0(
            self.euler.0,
            self.euler.1,
            self.euler.2,
        )?)?;

        let mut canvas = add_component::<Canvas>(go)?;
        canvas.set_renderMode(RenderMode::WorldSpace)?;

        let mut curve = add_component::<CurvedCanvasSettings>(go)?;
        curve.SetRadius(self.radius)?;

        let mut raycaster = add_component::<VRGraphicRaycaster>(go)?;
        raycaster._physicsRaycaster = bsml::physics_raycaster();

        let view = (self.build)();
        runtime::mount_root_with_options(go.into_safe_ptr(), rect.into_safe_ptr(), view, true)
    }
}
