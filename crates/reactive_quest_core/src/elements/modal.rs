//! `Modal`, a dialog on top of the screen it's written in.
use super::*;
use crate::{BLACK, Callback, INK, Signal, views};

/// A dialog that covers its whole screen, wherever you write it. It stacks its children downward,
/// and nothing behind it can be used while it's open.
///
/// The children are built once and keep their state while the dialog is closed. Without `open` it
/// always shows, which suits an `if` around it.
pub struct Modal {
    common: CommonProps,
    open: Option<Signal<bool>>,
    dismissible: bool,
    backdrop: Prop<Color>,
    gap: Option<Prop<f32>>,
    align: Option<Prop<Align>>,
    justify: Option<Prop<Justify>>,
    color: Prop<Color>,
    radius: Prop<f32>,
    children: Children,
}

impl Default for Modal {
    fn default() -> Self {
        Self::new()
    }
}

impl Modal {
    pub fn new() -> Self {
        Modal {
            common: CommonProps::default(),
            open: None,
            dismissible: true,
            backdrop: Prop::constant(BLACK.alpha(0.6)),
            gap: None,
            align: None,
            justify: None,
            color: Prop::constant(INK.alpha(0.98)),
            radius: Prop::constant(3.0),
            children: Children::empty(),
        }
    }

    /// Shows the dialog while this is true. Clicking next to the dialog sets it to false.
    pub fn open(mut self, open: Signal<bool>) -> Self {
        self.open = Some(open);
        self
    }

    /// Pass false for a dialog that needs an answer, so clicking next to it does nothing.
    pub fn dismissible(mut self, dismissible: bool) -> Self {
        self.dismissible = dismissible;
        self
    }

    /// The color laid over the rest of the screen.
    pub fn backdrop(mut self, v: impl IntoProp<Color>) -> Self {
        self.backdrop = v.into_prop();
        self
    }

    pub fn color(mut self, v: impl IntoProp<Color>) -> Self {
        self.color = v.into_prop();
        self
    }

    pub fn radius(mut self, v: impl IntoProp<f32>) -> Self {
        self.radius = v.into_prop();
        self
    }
}
impl_common_props!(Modal);
impl_container_props!(Modal);

impl View for Modal {
    fn mount(mut self, ctx: &MountCtx) {
        let node = ctx.create_overlay();
        // Without these, scrolling or dragging here would go on to a list of the game's behind it.
        let block = Handlers {
            on_scroll: Callback::from_handler(|_| {}),
            on_drag: Callback::from_handler(|_| {}),
            passive: true,
            ..Handlers::default()
        };
        ctx.host.borrow_mut().set_handlers(node, block);
        if let Some(open) = self.open {
            let host = ctx.host.clone();
            open.into_prop().apply(move |open| {
                let mut host = host.borrow_mut();
                host.set(node, Change::Visible(open));
                if open {
                    host.raise_overlay(node);
                }
            });
        }

        let mut backdrop = Panel::new().pin(Pin::Fill).color(self.backdrop);
        if let Some(open) = self.open.filter(|_| self.dismissible) {
            backdrop = backdrop.on_click(move || open.set(false));
            backdrop.common.handlers.passive = true;
        }

        self.common.pin.get_or_insert(Prop::constant(Some(Pin::Center)));
        // Keeps clicks on the dialog itself away from the backdrop.
        self.common.handlers.passive = true;
        let card = Panel {
            common: self.common,
            gap: self.gap,
            align: self.align,
            justify: self.justify,
            color: Some(self.color),
            radius: Some(self.radius),
            children: self.children,
        };
        views![backdrop, card].mount(&ctx.child_of(node));
    }
}
