//! `Raw`: embeds user-created Unity objects inside a reactive layout tree (section 2.13).

use crate::RawParent;
use reactive_quest_core::{
    Callback, CommonProps, Edges, IntoProp, IntoText, Length, MountCtx, NodeKind, Pin, View,
};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Embeds custom Unity objects built by a closure inside a reactive layout tree.
///
/// The closure receives the container's `Gc<RectTransform>` on Quest (or `()` on desktop), so any
/// objects parented to it are laid out inside `Raw`'s box and destroyed automatically when `Raw`
/// unmounts.
pub struct Raw {
    build: Box<dyn FnOnce(RawParent)>,
    common: CommonProps,
}

impl Raw {
    pub fn new(build: impl FnOnce(RawParent) + 'static) -> Self {
        Raw { build: Box::new(build), common: CommonProps::default() }
    }

    pub fn width(mut self, v: impl IntoProp<Length>) -> Self {
        self.common.width = Some(v.into_prop());
        self
    }

    pub fn height(mut self, v: impl IntoProp<Length>) -> Self {
        self.common.height = Some(v.into_prop());
        self
    }

    pub fn min_width(mut self, v: impl IntoProp<Length>) -> Self {
        self.common.min_width = Some(v.into_prop());
        self
    }

    pub fn max_width(mut self, v: impl IntoProp<Length>) -> Self {
        self.common.max_width = Some(v.into_prop());
        self
    }

    pub fn min_height(mut self, v: impl IntoProp<Length>) -> Self {
        self.common.min_height = Some(v.into_prop());
        self
    }

    pub fn max_height(mut self, v: impl IntoProp<Length>) -> Self {
        self.common.max_height = Some(v.into_prop());
        self
    }

    pub fn margin(mut self, v: impl IntoProp<Edges>) -> Self {
        self.common.margin = Some(v.into_prop());
        self
    }

    pub fn padding(mut self, v: impl IntoProp<Edges>) -> Self {
        self.common.padding = Some(v.into_prop());
        self
    }

    pub fn grow(mut self, v: impl IntoProp<f32>) -> Self {
        self.common.grow = Some(v.into_prop());
        self
    }

    pub fn shrink(mut self, v: impl IntoProp<f32>) -> Self {
        self.common.shrink = Some(v.into_prop());
        self
    }

    pub fn pin(mut self, v: impl IntoProp<Option<Pin>>) -> Self {
        self.common.pin = Some(v.into_prop());
        self
    }

    pub fn x(mut self, v: impl IntoProp<f32>) -> Self {
        self.common.x = Some(v.into_prop());
        self
    }

    pub fn y(mut self, v: impl IntoProp<f32>) -> Self {
        self.common.y = Some(v.into_prop());
        self
    }

    pub fn visible(mut self, v: impl IntoProp<bool>) -> Self {
        self.common.visible = Some(v.into_prop());
        self
    }

    pub fn alpha(mut self, v: impl IntoProp<f32>) -> Self {
        self.common.alpha = Some(v.into_prop());
        self
    }

    pub fn scale(mut self, v: impl IntoProp<f32>) -> Self {
        self.common.scale = Some(v.into_prop());
        self
    }

    pub fn tooltip(mut self, v: impl IntoText) -> Self {
        self.common.tooltip = Some(v.into_text());
        self
    }

    pub fn on_click(mut self, f: impl FnMut() + 'static) -> Self {
        self.common.handlers.on_click = Callback::from_action(f);
        self
    }

    pub fn on_hover(mut self, f: impl FnMut(bool) + 'static) -> Self {
        self.common.handlers.on_hover = Callback::from_handler(f);
        self
    }

    pub fn on_press(mut self, f: impl FnMut() + 'static) -> Self {
        self.common.handlers.on_press = Callback::from_action(f);
        self
    }

    pub fn on_release(mut self, f: impl FnMut() + 'static) -> Self {
        self.common.handlers.on_release = Callback::from_action(f);
        self
    }

    pub fn on_drag(mut self, f: impl FnMut((f32, f32)) + 'static) -> Self {
        self.common.handlers.on_drag = Callback::from_handler(f);
        self
    }

    pub fn on_scroll(mut self, f: impl FnMut((f32, f32)) + 'static) -> Self {
        self.common.handlers.on_scroll = Callback::from_handler(f);
        self
    }
}

impl View for Raw {
    fn mount(self, ctx: &MountCtx) {
        let node = ctx.create_node(NodeKind::Container);
        self.common.apply(ctx, node);

        #[cfg(target_os = "android")]
        let parent: Option<RawParent> =
            ctx.raw_handle(node).and_then(|h| h.downcast::<RawParent>().ok().map(|b| *b));

        #[cfg(not(target_os = "android"))]
        let parent: Option<RawParent> = Some(());

        if let Some(parent) = parent {
            let build = self.build;
            let _ = catch_unwind(AssertUnwindSafe(move || build(parent)));
        }
    }
}
