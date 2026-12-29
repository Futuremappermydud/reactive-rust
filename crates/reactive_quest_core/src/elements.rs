//! Basic UI elements: containers (`Column`, `Row`, `Panel`, `Stack`, `Grid`), `Label`, `Image`,
//! `Button`, and `PrimaryButton`, plus shared element properties.

use crate::{
    backend::{Change, ContainerMode, Handlers, NodeId, NodeKind},
    prop::{IntoProp, IntoText, Prop, Text},
    types::{Align, Color, Edges, FontStyle, ImageSource, Justify, Length, Pin, Size},
    view::{AnyView, Children, MountCtx, View},
};
use std::rc::Rc;

/// Shared properties accepted by every element and every `#[component]`.
#[derive(Default)]
pub struct CommonProps {
    pub width: Option<Prop<Length>>,
    pub height: Option<Prop<Length>>,
    pub min_width: Option<Prop<Length>>,
    pub max_width: Option<Prop<Length>>,
    pub min_height: Option<Prop<Length>>,
    pub max_height: Option<Prop<Length>>,
    pub margin: Option<Prop<Edges>>,
    pub padding: Option<Prop<Edges>>,
    pub grow: Option<Prop<f32>>,
    pub shrink: Option<Prop<f32>>,
    pub pin: Option<Prop<Option<Pin>>>,
    pub x: Option<Prop<f32>>,
    pub y: Option<Prop<f32>>,
    pub visible: Option<Prop<bool>>,
    pub alpha: Option<Prop<f32>>,
    pub scale: Option<Prop<f32>>,
    pub tooltip: Option<Text>,
    pub handlers: Handlers,
    /// For our own controls: called with the size that layout gave the element.
    pub(crate) on_size: Option<Rc<dyn Fn(Size)>>,
}

impl CommonProps {
    pub fn is_empty(&self) -> bool {
        self.width.is_none()
            && self.height.is_none()
            && self.min_width.is_none()
            && self.max_width.is_none()
            && self.min_height.is_none()
            && self.max_height.is_none()
            && self.margin.is_none()
            && self.padding.is_none()
            && self.grow.is_none()
            && self.shrink.is_none()
            && self.pin.is_none()
            && self.x.is_none()
            && self.y.is_none()
            && self.visible.is_none()
            && self.alpha.is_none()
            && self.scale.is_none()
            && self.tooltip.is_none()
            && !self.handlers.any()
            && self.on_size.is_none()
    }

    pub fn apply(self, ctx: &MountCtx, node: NodeId) {
        macro_rules! layout_prop {
            ($prop:expr, |$l:ident, $v:ident| $body:expr) => {
                if let Some(prop) = $prop {
                    let host = ctx.host.clone();
                    prop.apply(move |$v| {
                        host.borrow_mut().set_layout(node, Box::new(move |$l| $body));
                    });
                }
            };
        }
        layout_prop!(self.width, |l, v| l.width = v);
        layout_prop!(self.height, |l, v| l.height = v);
        layout_prop!(self.min_width, |l, v| l.min_width = v);
        layout_prop!(self.max_width, |l, v| l.max_width = v);
        layout_prop!(self.min_height, |l, v| l.min_height = v);
        layout_prop!(self.max_height, |l, v| l.max_height = v);
        layout_prop!(self.margin, |l, v| l.margin = v);
        layout_prop!(self.padding, |l, v| l.padding = v);
        layout_prop!(self.grow, |l, v| l.grow = v);
        layout_prop!(self.shrink, |l, v| l.shrink = v);
        layout_prop!(self.pin, |l, v| l.pin = v);
        layout_prop!(self.x, |l, v| l.x = v);
        layout_prop!(self.y, |l, v| l.y = v);

        if let Some(visible) = self.visible {
            let host = ctx.host.clone();
            visible.apply(move |v| host.borrow_mut().set(node, Change::Visible(v)));
        }
        if let Some(alpha) = self.alpha {
            let host = ctx.host.clone();
            alpha.apply(move |v| host.borrow_mut().set(node, Change::Alpha(v)));
        }
        if let Some(scale) = self.scale {
            let host = ctx.host.clone();
            scale.apply(move |v| host.borrow_mut().set(node, Change::Scale(v)));
        }
        if let Some(tooltip) = self.tooltip {
            let host = ctx.host.clone();
            tooltip.apply(move |s| {
                let value = if s.is_empty() { None } else { Some(s) };
                host.borrow_mut().set(node, Change::Tooltip(value));
            });
        }
        if self.handlers.any() {
            ctx.host.borrow_mut().set_handlers(node, self.handlers);
        }
        if let Some(on_size) = self.on_size {
            ctx.host.borrow_mut().watch_size(node, on_size);
        }
    }
}

/// Wraps a component's root view in a container when shared properties (`grow`, `width`, `on_click`,
/// etc.) were passed on the component call site.
pub fn apply_common_to_view(common: CommonProps, inner: AnyView) -> AnyView {
    if common.is_empty() {
        return inner;
    }
    AnyView::from_mount(move |ctx| {
        let node = ctx.create_node(NodeKind::Container);
        common.apply(ctx, node);
        let child_ctx = ctx.child_of(node);
        inner.mount(&child_ctx);
    })
}

impl AnyView {
    pub fn from_mount(f: impl FnOnce(&MountCtx) + 'static) -> Self {
        struct FnView<F>(F);
        impl<F: FnOnce(&MountCtx) + 'static> View for FnView<F> {
            fn mount(self, ctx: &MountCtx) {
                (self.0)(ctx);
            }
        }
        FnView(f).into_any()
    }
}

/// Generates all shared element builder methods on any element or `#[component]` struct that has a
/// `common: CommonProps` field.
#[macro_export]
macro_rules! impl_common_props {
    ($ty:ident $(<$($gen:ident $(: $bound:path)?),*>)?) => {
        impl $(<$($gen $(: $bound)?),*>)? $ty $(<$($gen),*>)? {
            pub fn width(mut self, v: impl $crate::IntoProp<$crate::Length>) -> Self {
                self.common.width = Some(v.into_prop());
                self
            }
            pub fn height(mut self, v: impl $crate::IntoProp<$crate::Length>) -> Self {
                self.common.height = Some(v.into_prop());
                self
            }
            pub fn min_width(mut self, v: impl $crate::IntoProp<$crate::Length>) -> Self {
                self.common.min_width = Some(v.into_prop());
                self
            }
            pub fn max_width(mut self, v: impl $crate::IntoProp<$crate::Length>) -> Self {
                self.common.max_width = Some(v.into_prop());
                self
            }
            pub fn min_height(mut self, v: impl $crate::IntoProp<$crate::Length>) -> Self {
                self.common.min_height = Some(v.into_prop());
                self
            }
            pub fn max_height(mut self, v: impl $crate::IntoProp<$crate::Length>) -> Self {
                self.common.max_height = Some(v.into_prop());
                self
            }
            pub fn margin(mut self, v: impl $crate::IntoProp<$crate::Edges>) -> Self {
                self.common.margin = Some(v.into_prop());
                self
            }
            pub fn padding(mut self, v: impl $crate::IntoProp<$crate::Edges>) -> Self {
                self.common.padding = Some(v.into_prop());
                self
            }
            pub fn grow(mut self, v: impl $crate::IntoProp<f32>) -> Self {
                self.common.grow = Some(v.into_prop());
                self
            }
            pub fn shrink(mut self, v: impl $crate::IntoProp<f32>) -> Self {
                self.common.shrink = Some(v.into_prop());
                self
            }
            pub fn pin(mut self, v: impl $crate::IntoProp<Option<$crate::Pin>>) -> Self {
                self.common.pin = Some(v.into_prop());
                self
            }
            pub fn x(mut self, v: impl $crate::IntoProp<f32>) -> Self {
                self.common.x = Some(v.into_prop());
                self
            }
            pub fn y(mut self, v: impl $crate::IntoProp<f32>) -> Self {
                self.common.y = Some(v.into_prop());
                self
            }
            pub fn visible(mut self, v: impl $crate::IntoProp<bool>) -> Self {
                self.common.visible = Some(v.into_prop());
                self
            }
            pub fn alpha(mut self, v: impl $crate::IntoProp<f32>) -> Self {
                self.common.alpha = Some(v.into_prop());
                self
            }
            pub fn scale(mut self, v: impl $crate::IntoProp<f32>) -> Self {
                self.common.scale = Some(v.into_prop());
                self
            }
            pub fn tooltip(mut self, v: impl $crate::IntoText) -> Self {
                self.common.tooltip = Some(v.into_text());
                self
            }
            pub fn on_click(mut self, f: impl FnMut() + 'static) -> Self {
                self.common.handlers.on_click = $crate::Callback::from_action(f);
                self
            }
            pub fn on_hover(mut self, f: impl FnMut(bool) + 'static) -> Self {
                self.common.handlers.on_hover = $crate::Callback::from_handler(f);
                self
            }
            pub fn on_press(mut self, f: impl FnMut() + 'static) -> Self {
                self.common.handlers.on_press = $crate::Callback::from_action(f);
                self
            }
            pub fn on_release(mut self, f: impl FnMut() + 'static) -> Self {
                self.common.handlers.on_release = $crate::Callback::from_action(f);
                self
            }
            pub fn on_drag(mut self, f: impl FnMut((f32, f32)) + 'static) -> Self {
                self.common.handlers.on_drag = $crate::Callback::from_handler(f);
                self
            }
            pub fn on_scroll(mut self, f: impl FnMut((f32, f32)) + 'static) -> Self {
                self.common.handlers.on_scroll = $crate::Callback::from_handler(f);
                self
            }
        }
    };
}

macro_rules! impl_container_props {
    ($ty:ident) => {
        impl $ty {
            pub fn gap(mut self, v: impl IntoProp<f32>) -> Self {
                self.gap = Some(v.into_prop());
                self
            }
            pub fn align(mut self, v: impl IntoProp<Align>) -> Self {
                self.align = Some(v.into_prop());
                self
            }
            pub fn justify(mut self, v: impl IntoProp<Justify>) -> Self {
                self.justify = Some(v.into_prop());
                self
            }
            pub fn children(mut self, children: impl Into<Children>) -> Self {
                self.children = children.into();
                self
            }
        }
    };
}

#[allow(clippy::too_many_arguments)]
fn mount_container(
    ctx: &MountCtx,
    kind: NodeKind,
    mode: ContainerMode,
    common: CommonProps,
    gap: Option<Prop<f32>>,
    align: Option<Prop<Align>>,
    justify: Option<Prop<Justify>>,
    color: Option<Prop<Color>>,
    radius: Option<Prop<f32>>,
    children: Children,
) -> NodeId {
    let node = ctx.create_node(kind);
    ctx.host.borrow_mut().set_layout(node, Box::new(move |l| l.mode = mode));
    common.apply(ctx, node);
    if let Some(gap) = gap {
        let host = ctx.host.clone();
        gap.apply(move |v| host.borrow_mut().set_layout(node, Box::new(move |l| l.gap = v)));
    }
    if let Some(align) = align {
        let host = ctx.host.clone();
        align.apply(move |v| host.borrow_mut().set_layout(node, Box::new(move |l| l.align = v)));
    }
    if let Some(justify) = justify {
        let host = ctx.host.clone();
        justify
            .apply(move |v| host.borrow_mut().set_layout(node, Box::new(move |l| l.justify = v)));
    }
    if let Some(color) = color {
        let host = ctx.host.clone();
        color.apply(move |v| host.borrow_mut().set(node, Change::Color(v)));
    }
    if let Some(radius) = radius {
        let host = ctx.host.clone();
        radius.apply(move |v| host.borrow_mut().set(node, Change::Radius(v)));
    }
    let child_ctx = ctx.child_of(node);
    children.mount(&child_ctx);
    node
}

/// Stacks its children downward.
#[derive(Default)]
pub struct Column {
    common: CommonProps,
    gap: Option<Prop<f32>>,
    align: Option<Prop<Align>>,
    justify: Option<Prop<Justify>>,
    children: Children,
}

impl Column {
    pub fn new() -> Self {
        Self::default()
    }
}
impl_common_props!(Column);
impl_container_props!(Column);

impl Column {
    /// Mounts it and returns its node, for our own controls.
    fn mount_node(self, ctx: &MountCtx) -> NodeId {
        mount_container(
            ctx,
            NodeKind::Container,
            ContainerMode::Column,
            self.common,
            self.gap,
            self.align,
            self.justify,
            None,
            None,
            self.children,
        )
    }
}

impl View for Column {
    fn mount(self, ctx: &MountCtx) {
        self.mount_node(ctx);
    }
}

/// Places its children side by side.
#[derive(Default)]
pub struct Row {
    common: CommonProps,
    gap: Option<Prop<f32>>,
    align: Option<Prop<Align>>,
    justify: Option<Prop<Justify>>,
    children: Children,
}

impl Row {
    pub fn new() -> Self {
        Self::default()
    }
}
impl_common_props!(Row);
impl_container_props!(Row);

impl Row {
    /// Mounts it and returns its node, for our own controls.
    fn mount_node(self, ctx: &MountCtx) -> NodeId {
        mount_container(
            ctx,
            NodeKind::Container,
            ContainerMode::Row,
            self.common,
            self.gap,
            self.align,
            self.justify,
            None,
            None,
            self.children,
        )
    }
}

impl View for Row {
    fn mount(self, ctx: &MountCtx) {
        self.mount_node(ctx);
    }
}

/// A colored/rounded container that stacks its children downward by default.
#[derive(Default)]
pub struct Panel {
    common: CommonProps,
    gap: Option<Prop<f32>>,
    align: Option<Prop<Align>>,
    justify: Option<Prop<Justify>>,
    color: Option<Prop<Color>>,
    radius: Option<Prop<f32>>,
    children: Children,
}

impl Panel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn color(mut self, v: impl IntoProp<Color>) -> Self {
        self.color = Some(v.into_prop());
        self
    }

    pub fn radius(mut self, v: impl IntoProp<f32>) -> Self {
        self.radius = Some(v.into_prop());
        self
    }
}
impl_common_props!(Panel);
impl_container_props!(Panel);

impl View for Panel {
    fn mount(self, ctx: &MountCtx) {
        mount_container(
            ctx,
            NodeKind::Panel,
            ContainerMode::Column,
            self.common,
            self.gap,
            self.align,
            self.justify,
            self.color,
            self.radius,
            self.children,
        );
    }
}

/// Places its children on top of each other; children can use `pin` to anchor to edges or center.
#[derive(Default)]
pub struct Stack {
    common: CommonProps,
    gap: Option<Prop<f32>>,
    align: Option<Prop<Align>>,
    justify: Option<Prop<Justify>>,
    children: Children,
}

impl Stack {
    pub fn new() -> Self {
        Self::default()
    }
}
impl_common_props!(Stack);
impl_container_props!(Stack);

impl Stack {
    /// Mounts it and returns its node, for our own controls.
    fn mount_node(self, ctx: &MountCtx) -> NodeId {
        mount_container(
            ctx,
            NodeKind::Container,
            ContainerMode::Stack,
            self.common,
            self.gap,
            self.align,
            self.justify,
            None,
            None,
            self.children,
        )
    }
}

impl View for Stack {
    fn mount(self, ctx: &MountCtx) {
        self.mount_node(ctx);
    }
}

/// Arranges its children in a grid with a fixed number of columns.
#[derive(Default)]
pub struct Grid {
    common: CommonProps,
    columns: Option<Prop<usize>>,
    gap: Option<Prop<f32>>,
    align: Option<Prop<Align>>,
    justify: Option<Prop<Justify>>,
    children: Children,
}

impl Grid {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn columns(mut self, v: impl IntoProp<usize>) -> Self {
        self.columns = Some(v.into_prop());
        self
    }
}
impl_common_props!(Grid);
impl_container_props!(Grid);

impl View for Grid {
    fn mount(self, ctx: &MountCtx) {
        let node = mount_container(
            ctx,
            NodeKind::Container,
            ContainerMode::Grid { columns: 1 },
            self.common,
            self.gap,
            self.align,
            self.justify,
            None,
            None,
            self.children,
        );
        if let Some(columns) = self.columns {
            let host = ctx.host.clone();
            columns.apply(move |cols| {
                host.borrow_mut().set_layout(
                    node,
                    Box::new(move |l| l.mode = ContainerMode::Grid { columns: cols.max(1) }),
                );
            });
        }
    }
}

/// Displays text.
pub struct Label {
    text: Text,
    common: CommonProps,
    font_size: Option<Prop<f32>>,
    color: Option<Prop<Color>>,
    style: Option<Prop<FontStyle>>,
}

impl Label {
    pub fn new(text: impl IntoText) -> Self {
        Label {
            text: text.into_text(),
            common: CommonProps::default(),
            font_size: None,
            color: None,
            style: None,
        }
    }

    pub fn font_size(mut self, v: impl IntoProp<f32>) -> Self {
        self.font_size = Some(v.into_prop());
        self
    }

    pub fn color(mut self, v: impl IntoProp<Color>) -> Self {
        self.color = Some(v.into_prop());
        self
    }

    pub fn style(mut self, v: impl IntoProp<FontStyle>) -> Self {
        self.style = Some(v.into_prop());
        self
    }
}
impl_common_props!(Label);

impl View for Label {
    fn mount(self, ctx: &MountCtx) {
        let node = ctx.create_node(NodeKind::Label);
        self.common.apply(ctx, node);
        let host = ctx.host.clone();
        self.text.apply(move |s| host.borrow_mut().set(node, Change::Text(s)));
        if let Some(font_size) = self.font_size {
            let host = ctx.host.clone();
            font_size.apply(move |v| host.borrow_mut().set(node, Change::FontSize(v)));
        }
        if let Some(color) = self.color {
            let host = ctx.host.clone();
            color.apply(move |v| host.borrow_mut().set(node, Change::Color(v)));
        }
        if let Some(style) = self.style {
            let host = ctx.host.clone();
            style.apply(move |v| host.borrow_mut().set(node, Change::FontStyle(v)));
        }
    }
}

/// Displays an image or sprite.
pub struct Image {
    source: Prop<ImageSource>,
    common: CommonProps,
    color: Option<Prop<Color>>,
    radius: Option<Prop<f32>>,
}

impl Image {
    pub fn new(source: impl IntoProp<ImageSource>) -> Self {
        Image {
            source: source.into_prop(),
            common: CommonProps::default(),
            color: None,
            radius: None,
        }
    }

    pub fn color(mut self, v: impl IntoProp<Color>) -> Self {
        self.color = Some(v.into_prop());
        self
    }

    pub fn radius(mut self, v: impl IntoProp<f32>) -> Self {
        self.radius = Some(v.into_prop());
        self
    }
}
impl_common_props!(Image);

impl View for Image {
    fn mount(self, ctx: &MountCtx) {
        let node = ctx.create_node(NodeKind::Image);
        self.common.apply(ctx, node);
        let host = ctx.host.clone();
        self.source.apply(move |src| host.borrow_mut().set(node, Change::Image(src)));
        if let Some(color) = self.color {
            let host = ctx.host.clone();
            color.apply(move |v| host.borrow_mut().set(node, Change::Color(v)));
        }
        if let Some(radius) = self.radius {
            let host = ctx.host.clone();
            radius.apply(move |v| host.borrow_mut().set(node, Change::Radius(v)));
        }
    }
}

/// A standard Beat Saber-styled button.
pub struct Button {
    text: Text,
    common: CommonProps,
    font_size: Option<Prop<f32>>,
    color: Option<Prop<Color>>,
    radius: Prop<f32>,
}

impl Button {
    pub fn new(text: impl IntoText) -> Self {
        Button {
            text: text.into_text(),
            common: CommonProps::default(),
            font_size: None,
            color: None,
            radius: Prop::constant(1.5),
        }
    }

    pub fn font_size(mut self, v: impl IntoProp<f32>) -> Self {
        self.font_size = Some(v.into_prop());
        self
    }

    /// Corner radius in UI units. Use zero for square corners.
    pub fn radius(mut self, radius: impl IntoProp<f32>) -> Self {
        self.radius = radius.into_prop();
        self
    }

    pub fn color(mut self, v: impl IntoProp<Color>) -> Self {
        self.color = Some(v.into_prop());
        self
    }
}
impl_common_props!(Button);

impl View for Button {
    fn mount(self, ctx: &MountCtx) {
        let node = ctx.create_node(NodeKind::Button);
        self.common.apply(ctx, node);
        let host = ctx.host.clone();
        self.radius.apply(move |v| host.borrow_mut().set(node, Change::Radius(v)));
        let host = ctx.host.clone();
        self.text.apply(move |s| host.borrow_mut().set(node, Change::Text(s)));
        if let Some(font_size) = self.font_size {
            let host = ctx.host.clone();
            font_size.apply(move |v| host.borrow_mut().set(node, Change::FontSize(v)));
        }
        if let Some(color) = self.color {
            let host = ctx.host.clone();
            color.apply(move |v| host.borrow_mut().set(node, Change::Color(v)));
        }
    }
}

/// A highlighted primary Beat Saber-styled button.
pub struct PrimaryButton {
    text: Text,
    common: CommonProps,
    font_size: Option<Prop<f32>>,
    color: Option<Prop<Color>>,
    radius: Prop<f32>,
}

impl PrimaryButton {
    pub fn new(text: impl IntoText) -> Self {
        PrimaryButton {
            text: text.into_text(),
            common: CommonProps::default(),
            font_size: None,
            color: None,
            radius: Prop::constant(1.5),
        }
    }

    pub fn font_size(mut self, v: impl IntoProp<f32>) -> Self {
        self.font_size = Some(v.into_prop());
        self
    }

    /// Corner radius in UI units. Use zero for square corners.
    pub fn radius(mut self, radius: impl IntoProp<f32>) -> Self {
        self.radius = radius.into_prop();
        self
    }

    pub fn color(mut self, v: impl IntoProp<Color>) -> Self {
        self.color = Some(v.into_prop());
        self
    }
}
impl_common_props!(PrimaryButton);

impl View for PrimaryButton {
    fn mount(self, ctx: &MountCtx) {
        let node = ctx.create_node(NodeKind::PrimaryButton);
        self.common.apply(ctx, node);
        let host = ctx.host.clone();
        self.radius.apply(move |v| host.borrow_mut().set(node, Change::Radius(v)));
        let host = ctx.host.clone();
        self.text.apply(move |s| host.borrow_mut().set(node, Change::Text(s)));
        if let Some(font_size) = self.font_size {
            let host = ctx.host.clone();
            font_size.apply(move |v| host.borrow_mut().set(node, Change::FontSize(v)));
        }
        if let Some(color) = self.color {
            let host = ctx.host.clone();
            color.apply(move |v| host.borrow_mut().set(node, Change::Color(v)));
        }
    }
}

/// Arranges its children using a custom [`LayoutRule`](crate::LayoutRule).
pub struct Custom {
    rule: crate::layout::RuleProp,
    common: CommonProps,
    children: Children,
}

impl Custom {
    pub fn new<M>(rule: impl crate::layout::IntoLayoutRule<M>) -> Self {
        Custom {
            rule: rule.into_rule(),
            common: CommonProps::default(),
            children: Children::empty(),
        }
    }

    pub fn children(mut self, children: impl Into<Children>) -> Self {
        self.children = children.into();
        self
    }
}
impl_common_props!(Custom);

impl View for Custom {
    fn mount(self, ctx: &MountCtx) {
        let node = ctx.create_node(NodeKind::Container);
        self.common.apply(ctx, node);
        match self.rule {
            crate::layout::RuleProp::Static(rule) => {
                ctx.host.borrow_mut().set_layout_rule(node, rule);
            }
            crate::layout::RuleProp::Dynamic(get_rule) => {
                let host = ctx.host.clone();
                crate::effect(move || {
                    let rule = get_rule();
                    host.borrow_mut().set_layout_rule(node, rule);
                });
            }
        }
        let child_ctx = ctx.child_of(node);
        self.children.mount(&child_ctx);
    }
}

mod color_picker;
mod controls;
mod modal;
mod scroll;
mod spinner;
mod text_field;
pub use color_picker::*;
pub use controls::*;
pub use modal::*;
pub use scroll::*;
pub use spinner::*;
pub use text_field::*;
