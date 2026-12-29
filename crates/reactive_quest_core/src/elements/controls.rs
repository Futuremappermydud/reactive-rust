//! Signal-bound controls built from the same elements used by application views.
use super::*;
use crate::{BLUE, Callback, INK, NumExt, Signal, WHITE, on_cleanup, signal, views};
use std::{fmt::Display, ops::RangeInclusive, rc::Rc};

/// Pointer state for one [`Pressable`]. Read it from reactive properties.
#[derive(Clone, Copy)]
pub struct PressState {
    hovered: Signal<bool>,
    pressed: Signal<bool>,
}

/// Creates an idle state. Give each pressable its own state.
pub fn press_state() -> PressState {
    PressState { hovered: signal(false), pressed: signal(false) }
}

impl PressState {
    pub fn hovered(self) -> bool {
        (self.hovered)()
    }
    pub fn pressed(self) -> bool {
        (self.pressed)()
    }

    /// Selects a property value with pressed taking precedence over hovered.
    pub fn pick<T>(self, idle: T, hovered: T, pressed: T) -> T {
        if (self.pressed)() {
            pressed
        } else if (self.hovered)() {
            hovered
        } else {
            idle
        }
    }

    fn reset(self) {
        self.pressed.set(false);
        self.hovered.set(false);
    }
}

/// A custom hit target. Use [`press_state`] to style the children on hover or press.
#[derive(Default)]
pub struct Pressable {
    common: CommonProps,
    state: Option<PressState>,
    children: Children,
}

impl Pressable {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn state(mut self, state: PressState) -> Self {
        self.state = Some(state);
        self
    }
    pub fn children(mut self, children: impl Into<Children>) -> Self {
        self.children = children.into();
        self
    }
}
impl_common_props!(Pressable);

impl View for Pressable {
    fn mount(mut self, ctx: &MountCtx) {
        if let Some(state) = self.state {
            let handlers = &mut self.common.handlers;
            let hover = handlers.on_hover.clone();
            handlers.on_hover = Callback::from_handler(move |inside: bool| {
                state.hovered.set(inside);
                if !inside {
                    state.pressed.set(false);
                }
                hover.call(inside);
            });
            let press = handlers.on_press.clone();
            handlers.on_press = Callback::from_action(move || {
                state.pressed.set(true);
                press.call(());
            });
            let release = handlers.on_release.clone();
            handlers.on_release = Callback::from_action(move || {
                state.pressed.set(false);
                release.call(());
            });
            on_cleanup(move || state.reset());
        }
        Column { common: self.common, children: self.children, ..Column::new() }.mount(ctx);
    }
}

/// A caption and one or more controls arranged in a row.
pub struct Setting {
    common: CommonProps,
    caption: Text,
    children: Children,
}
impl Setting {
    pub fn new(caption: impl IntoText) -> Self {
        Self {
            caption: caption.into_text(),
            common: CommonProps::default(),
            children: Children::empty(),
        }
    }
    pub fn children(mut self, children: impl Into<Children>) -> Self {
        self.children = children.into();
        self
    }
}
impl_common_props!(Setting);
impl View for Setting {
    fn mount(self, ctx: &MountCtx) {
        Row { common: self.common, ..Row::new() }
            .align(Align::Center)
            .gap(2)
            .children(views![Label::new(self.caption).grow(1).shrink(1), self.children])
            .mount(ctx);
    }
}

/// A two-way boolean button. The optional click callback sees the updated value.
pub struct Toggle {
    common: CommonProps,
    value: Signal<bool>,
    labels: (String, String),
}
impl Toggle {
    pub fn new(value: Signal<bool>) -> Self {
        Self { common: CommonProps::default(), value, labels: ("Off".into(), "On".into()) }
    }
    /// Replaces the off and on captions, in that order.
    pub fn labels(mut self, labels: (impl Into<String>, impl Into<String>)) -> Self {
        self.labels = (labels.0.into(), labels.1.into());
        self
    }
}
impl_common_props!(Toggle);
impl View for Toggle {
    fn mount(mut self, ctx: &MountCtx) {
        let value = self.value;
        let click = self.common.handlers.on_click.clone();
        self.common.handlers.on_click = Callback::from_action(move || {
            value.toggle();
            click.call(());
        });
        self.common.min_width.get_or_insert(Prop::constant(Length::Px(14.0)));
        let (off, on) = self.labels;
        let mut button = Button::new(move || if value() { on.clone() } else { off.clone() })
            .radius(3.5)
            .color(move || if value() { BLUE } else { INK });
        button.common = self.common;
        button.mount(ctx);
    }
}

/// A stepped slider with drag, scroll and increment/decrement buttons.
/// Defaults to 0..=100 in steps of 1. External writes are displayed without mutating the signal.
pub struct Slider {
    common: CommonProps,
    value: Signal<f32>,
    range: RangeInclusive<f32>,
    step: f32,
    format: Rc<dyn Fn(f32) -> String>,
}
impl Slider {
    pub fn new(value: Signal<f32>) -> Self {
        Self {
            common: CommonProps::default(),
            value,
            range: 0.0..=100.0,
            step: 1.0,
            format: Rc::new(|v| v.to_string()),
        }
    }
    /// Sets finite inclusive bounds. A single-value range is allowed.
    #[track_caller]
    pub fn range(mut self, range: RangeInclusive<f32>) -> Self {
        assert!(
            !range.is_empty() && (range.end() - range.start()).is_finite(),
            "expected a finite ascending slider range"
        );
        self.range = range;
        self
    }
    /// Sets the positive increment for each button click or scroll tick.
    #[track_caller]
    pub fn step(mut self, step: impl Into<f64>) -> Self {
        self.step = step.into() as f32;
        assert!(self.step.is_finite() && self.step > 0.0, "expected a finite positive slider step");
        self
    }
    pub fn format(mut self, format: impl Fn(f32) -> String + 'static) -> Self {
        self.format = Rc::new(format);
        self
    }
}
impl_common_props!(Slider);
impl View for Slider {
    fn mount(self, ctx: &MountCtx) {
        let (lo, hi) = self.range.into_inner();
        let value = self.value;
        let step = self.step;
        let adjust = move |ticks: f32| {
            if !ticks.is_finite() || ticks == 0.0 {
                return;
            }
            let current = value.peek().max(lo).min(hi);
            let offset = (f64::from(current) - f64::from(lo)) / f64::from(step);
            let nearest = offset.round();
            let index = if (nearest - offset).abs() < 1e-6 {
                nearest
            } else if ticks > 0.0 {
                offset.floor()
            } else {
                offset.ceil()
            };
            let next = f64::from(lo) + (index + f64::from(ticks)) * f64::from(step);
            value.set((next as f32).clamp(lo, hi));
        };
        let progress = move || {
            if hi == lo {
                return 100.pct();
            }
            ((value().max(lo).min(hi) - lo) / (hi - lo) * 100.0).pct()
        };
        let remainder = Rc::new(std::cell::Cell::new(0.0f32));
        let reset = remainder.clone();
        let track = Column::new()
            .min_width(16)
            .grow(1)
            .on_press(move || reset.set(0.0))
            .on_drag(move |(dx, _)| {
                if dx.is_finite() {
                    let distance = remainder.get() + dx;
                    adjust(distance.trunc());
                    remainder.set(distance.fract());
                }
            })
            .on_scroll(move |(_, dy)| {
                if dy != 0.0 {
                    adjust(dy.signum())
                }
            })
            .children(views![
                Label::new(move || (self.format)(value())),
                Panel::new().color(WHITE.alpha(0.22)).radius(0.6).height(1.2).children(views![
                    Panel::new().color(BLUE).width(progress).height(1.2).radius(0.6).children(
                        views![
                            Panel::new()
                                .color(WHITE)
                                .width(2.2)
                                .height(2.2)
                                .radius(1.1)
                                .pin(Pin::Right)
                                .x(1.1)
                        ]
                    )
                ])
            ]);
        Row { common: self.common, ..Row::new() }
            .align(Align::Center)
            .gap(1)
            .children(views![
                Button::new("-")
                    .width(8)
                    .radius(3.4)
                    .tooltip("Decrease")
                    .on_click(move || adjust(-1.0)),
                track,
                Button::new("+")
                    .width(8)
                    .radius(3.4)
                    .tooltip("Increase")
                    .on_click(move || adjust(1.0))
            ])
            .mount(ctx);
    }
}

/// An inline single-choice menu. Selecting an option writes the signal and closes the list.
pub struct Dropdown<T: 'static> {
    common: CommonProps,
    value: Signal<T>,
    options: Vec<T>,
    format: Rc<dyn Fn(&T) -> String>,
}
impl<T: Display + 'static> Dropdown<T> {
    pub fn new(value: Signal<T>) -> Self {
        Self {
            common: CommonProps::default(),
            value,
            options: Vec::new(),
            format: Rc::new(ToString::to_string),
        }
    }
}
impl<T: Clone> Dropdown<T> {
    /// Sets the choices in display order.
    pub fn options(mut self, choices: impl AsRef<[T]>) -> Self {
        self.options = choices.as_ref().to_vec();
        self
    }
    pub fn format(mut self, format: impl Fn(&T) -> String + 'static) -> Self {
        self.format = Rc::new(format);
        self
    }
}
impl_common_props!(Dropdown<T>);
impl<T: Clone + PartialEq + 'static> View for Dropdown<T> {
    fn mount(self, ctx: &MountCtx) {
        let open = signal(false);
        let value = self.value;
        let format = self.format;
        let caption = format.clone();
        let empty = self.options.is_empty();
        let header = Button::new(move || value.with(|v| caption(v)))
            .color(move || if open() { BLUE } else { INK })
            .min_width(22)
            .on_click(move || {
                if !empty {
                    open.toggle()
                }
            });
        let options = crate::view::dynamic_branch(
            move || usize::from(open()),
            move |show| {
                let mut children = Children::empty();
                if show != 0 {
                    for option in &self.options {
                        let choice = option.clone();
                        let selected = choice.clone();
                        children.push(
                            Button::new(format(option))
                                .color(move || {
                                    if value.with(|v| *v == selected) {
                                        BLUE.alpha(0.55)
                                    } else {
                                        INK
                                    }
                                })
                                .on_click(move || {
                                    value.set(choice.clone());
                                    open.set(false);
                                }),
                        );
                    }
                }
                children.into_any()
            },
        );
        Column { common: self.common, ..Column::new() }
            .gap(0.5)
            .children(views![header, options])
            .mount(ctx);
    }
}
