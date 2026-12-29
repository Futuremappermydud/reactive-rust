//! `ScrollArea`, `Scrollbar` and the state they share.
use super::*;
use crate::{BLUE, Callback, Signal, TRANSPARENT, WHITE, signal, views};

/// How far one full thumbstick event moves the content. Holding the stick sends one per frame.
const SCROLL_STEP: f32 = 0.8;
/// Shorter thumbs are hard to hit with a controller.
const MIN_THUMB: f32 = 5.0;

/// Where a [`ScrollArea`] is. Make one with [`scroll`] to share it with a [`Scrollbar`] or to move
/// it from code. It has to live at least as long as the area that uses it.
#[derive(Clone, Copy)]
pub struct ScrollState {
    wanted: Signal<f32>,
    view: Signal<f32>,
    content: Signal<f32>,
}

/// Creates a scroll position at the top.
pub fn scroll() -> ScrollState {
    ScrollState { wanted: signal(0.0), view: signal(0.0), content: signal(0.0) }
}

/// Rounding in the layout must not make something scroll that fits.
fn room(content: f32, view: f32) -> f32 {
    let room = content - view;
    if room > 0.01 { room } else { 0.0 }
}

impl ScrollState {
    /// The distance from the top, in UI units. It stays in range when the content shrinks.
    pub fn offset(self) -> f32 {
        (self.wanted)().min(self.max_offset())
    }

    /// The offset at the very end, or 0 if everything fits.
    pub fn max_offset(self) -> f32 {
        room((self.content)(), (self.view)())
    }

    /// Moves to a distance from the top. Before the first layout, this sets where it starts.
    pub fn scroll_to(self, offset: f32) {
        if offset.is_finite() {
            self.wanted.set(offset.max(0.0));
        }
    }

    /// Moves down by `distance`, or up if it's negative, and stops at both ends.
    pub fn scroll_by(self, distance: f32) {
        let max = room(self.content.peek(), self.view.peek());
        self.scroll_to((self.wanted.peek().min(max) + distance).clamp(0.0, max));
    }

    fn on_stick(self, (_, dy): (f32, f32)) {
        if dy.is_finite() {
            self.scroll_by(-dy * SCROLL_STEP);
        }
    }
}

/// Stacks its children downward and scrolls when they don't fit. Give it a `height`, a
/// `max_height`, or let it `grow` inside something with a height.
#[derive(Default)]
pub struct ScrollArea {
    common: CommonProps,
    gap: Option<Prop<f32>>,
    align: Option<Prop<Align>>,
    justify: Option<Prop<Justify>>,
    children: Children,
    state: Option<ScrollState>,
}

impl ScrollArea {
    pub fn new() -> Self {
        Self::default()
    }

    /// Shares the position. Without this, the area keeps its own.
    pub fn scroll(mut self, state: ScrollState) -> Self {
        self.state = Some(state);
        self
    }
}
impl_common_props!(ScrollArea);
impl_container_props!(ScrollArea);

impl View for ScrollArea {
    fn mount(mut self, ctx: &MountCtx) {
        let state = self.state.unwrap_or_else(scroll);
        let content = CommonProps {
            // Padding scrolls along with the content.
            padding: self.common.padding.take(),
            y: Some(Prop::dynamic(move || -state.offset())),
            on_size: Some(Rc::new(move |size: Size| state.content.set(size.height))),
            ..CommonProps::default()
        };
        self.common.on_size = Some(Rc::new(move |size: Size| state.view.set(size.height)));
        self.common.shrink.get_or_insert(Prop::constant(1.0));
        let on_scroll = self.common.handlers.on_scroll.clone();
        self.common.handlers.on_scroll = Callback::from_handler(move |delta| {
            state.on_stick(delta);
            on_scroll.call(delta);
        });
        let node = Column { common: self.common, ..Column::new() }.mount_node(ctx);
        ctx.host.borrow_mut().set(node, Change::Clip(true));
        Column {
            common: content,
            gap: self.gap,
            align: self.align,
            justify: self.justify,
            children: self.children,
        }
        .mount(&ctx.child_of(node));
    }
}

/// Shows where a [`ScrollArea`] is, and moves it when dragged. It's empty while everything fits,
/// but keeps its place, so the content next to it doesn't change its width.
pub struct Scrollbar {
    common: CommonProps,
    state: ScrollState,
}

impl Scrollbar {
    pub fn new(state: ScrollState) -> Self {
        Scrollbar { common: CommonProps::default(), state }
    }
}
impl_common_props!(Scrollbar);

impl View for Scrollbar {
    fn mount(mut self, ctx: &MountCtx) {
        let state = self.state;
        let track = signal(0.0f32);
        let thumb = move || {
            let (track, content) = (track(), (state.content)());
            if content <= 0.0 {
                return track;
            }
            (track * (state.view)() / content).max(MIN_THUMB).min(track)
        };
        let shown = move |color| if state.max_offset() > 0.0 { color } else { TRANSPARENT };

        self.common.on_size = Some(Rc::new(move |size: Size| track.set(size.height)));
        self.common.width.get_or_insert(Prop::constant(Length::Px(3.0)));
        let handlers = &mut self.common.handlers;
        let on_scroll = handlers.on_scroll.clone();
        handlers.on_scroll = Callback::from_handler(move |delta| {
            state.on_stick(delta);
            on_scroll.call(delta);
        });
        let on_drag = handlers.on_drag.clone();
        handlers.on_drag = Callback::from_handler(move |(dx, dy): (f32, f32)| {
            let travel = track() - thumb();
            if dy.is_finite() && travel > 0.0 {
                // Up is positive for the pointer.
                state.scroll_by(-dy * state.max_offset() / travel);
            }
            on_drag.call((dx, dy));
        });

        let bar = || Panel::new().pin(Pin::Top).width(1.2).radius(0.6);
        Stack { common: self.common, ..Stack::new() }
            .children(views![
                bar().height(Length::Pct(100.0)).color(move || shown(WHITE.alpha(0.15))),
                bar().height(move || Length::Px(thumb())).color(move || shown(BLUE)).y(move || {
                    let max = state.max_offset();
                    if max > 0.0 { state.offset() / max * (track() - thumb()) } else { 0.0 }
                }),
            ])
            .mount(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::room;

    #[test]
    fn rounding_errors_do_not_scroll() {
        assert_eq!(room(35.200005, 35.2), 0.0);
        assert_eq!(room(10.0, 35.2), 0.0);
        assert_eq!(room(40.0, 35.0), 5.0);
    }
}
