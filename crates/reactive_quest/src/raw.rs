//! `Raw`: embeds user-created Unity objects inside a reactive layout tree (section 2.13).

use crate::RawParent;
use reactive_quest_core::{
    AnyView, CommonProps, MountCtx, NodeKind, View, impl_common_props, view::mount_component,
};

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
}

impl_common_props!(Raw);

impl View for Raw {
    fn mount(self, ctx: &MountCtx) {
        mount_component(
            "Raw",
            CommonProps::default(),
            || {
                AnyView::from_mount(move |ctx| {
                    let node = ctx.create_node(NodeKind::Container);
                    self.common.apply(ctx, node);
                    #[cfg(target_os = "android")]
                    let parent = *ctx
                        .raw_handle(node)
                        .and_then(|h| h.downcast::<RawParent>().ok())
                        .expect("Raw requires a live RectTransform");
                    #[cfg(not(target_os = "android"))]
                    let parent = ();
                    (self.build)(parent);
                })
            },
            ctx,
        );
    }
}
