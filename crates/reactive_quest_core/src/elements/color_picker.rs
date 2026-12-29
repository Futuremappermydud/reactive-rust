//! `ColorPicker`, a color swatch that opens a dialog.
use super::*;
use crate::{Callback, Signal, WHITE, effect, signal, view::dynamic_branch, views};

const STRIP: f32 = 66.0;
const MARKER: f32 = 1.0;

/// Shows a color. Clicking it opens strips for the hue, saturation and brightness, and every
/// change writes the signal right away. The color keeps its alpha.
pub struct ColorPicker {
    common: CommonProps,
    value: Signal<Color>,
}

impl ColorPicker {
    pub fn new(value: Signal<Color>) -> Self {
        ColorPicker { common: CommonProps::default(), value }
    }
}
impl_common_props!(ColorPicker);

impl View for ColorPicker {
    fn mount(mut self, ctx: &MountCtx) {
        let value = self.value;
        let open = signal(false);
        let on_click = self.common.handlers.on_click.clone();
        self.common.handlers.on_click = Callback::from_action(move || {
            open.set(true);
            on_click.call(());
        });
        self.common.width.get_or_insert(Prop::constant(Length::Px(14.0)));
        self.common.height.get_or_insert(Prop::constant(Length::Px(7.0)));
        let swatch = Panel { common: self.common, ..Panel::new() }.color(value).radius(1.5);
        let dialog = dynamic_branch(
            move || usize::from(open()),
            move |shown| if shown == 0 { ().into_any() } else { dialog(value, open) },
        );
        views![swatch, dialog].mount(ctx);
    }
}

fn hex(color: Color) -> String {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", byte(color.r), byte(color.g), byte(color.b))
}

fn same_rgb(a: Color, b: Color) -> bool {
    [a.r - b.r, a.g - b.g, a.b - b.b].iter().all(|d| d.abs() < 1e-3)
}

/// The three strips, each from 0 to 1. They're kept apart from the color, because a gray has no
/// hue and black has no saturation, and the strips shouldn't jump when you pass through one.
#[derive(Clone, Copy)]
struct Hsv([Signal<f32>; 3]);

impl Hsv {
    fn new(color: Color) -> Self {
        let (h, s, v) = color.to_hsv();
        Hsv([signal(h / 360.0), signal(s), signal(v)])
    }

    /// The color with one strip somewhere else.
    fn with(self, strip: usize, at: f32) -> Color {
        let mut hsv = self.0.map(|part| part());
        hsv[strip] = at;
        Color::hsv(hsv[0] * 360.0, hsv[1], hsv[2])
    }
}

fn dialog(value: Signal<Color>, open: Signal<bool>) -> AnyView {
    let hsv = Hsv::new(value.peek());
    // Follow a color that's set from somewhere else while the dialog is open.
    effect(move || {
        let color = value();
        let [h, s, v] = hsv.0.map(|part| part.peek());
        if !same_rgb(color, Color::hsv(h * 360.0, s, v)) {
            let (h, s, v) = color.to_hsv();
            for (part, new) in hsv.0.into_iter().zip([h / 360.0, s, v]) {
                part.set(new);
            }
        }
    });

    Modal::new()
        .open(open)
        .padding(4)
        .gap(2)
        .children(views![
            Row::new().gap(3).align(Align::Center).children(views![
                Panel::new().color(value).width(14).height(9).radius(1.5),
                Label::new(move || hex(value())),
            ]),
            strip(value, hsv, 0, 24),
            strip(value, hsv, 1, 12),
            strip(value, hsv, 2, 12),
            PrimaryButton::new("Done").on_click(move || open.set(false)),
        ])
        .into_any()
}

fn strip(value: Signal<Color>, hsv: Hsv, index: usize, cells: usize) -> impl View {
    let at = hsv.0[index];
    let pick = move |new: f32| {
        if new.is_finite() {
            let new = new.clamp(0.0, 1.0);
            let color = hsv.with(index, new).alpha(value.peek().a);
            at.set(new);
            value.set(color);
        }
    };
    let mut row = Children::empty();
    for i in 0..cells {
        let here = i as f32 / (cells - 1) as f32;
        let mut cell = Panel::new()
            .grow(1)
            // The hue strip always shows full colors, or it would be all gray for a gray.
            .color(move || {
                if index == 0 { Color::hsv(here * 360.0, 1.0, 1.0) } else { hsv.with(index, here) }
            })
            // On press, so that a drag goes on from here.
            .on_press(move || pick(here));
        cell.common.handlers.passive = true;
        row.push(cell);
    }
    Stack::new()
        .width(STRIP)
        .height(7)
        .on_drag(move |(dx, _)| pick(at.peek() + dx / STRIP))
        .on_scroll(move |(_, dy)| {
            if dy != 0.0 {
                pick(at.peek() + dy.signum() * 0.01);
            }
        })
        .children(views![
            Row::new().pin(Pin::Fill).children(row),
            Panel::new().color(WHITE).width(MARKER).height(7).x(move || at() * (STRIP - MARKER)),
        ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_round_trips() {
        for (color, text) in [
            (Color::rgb(1.0, 0.0, 0.0), "#FF0000"),
            (Color::rgb(0.2, 0.6, 0.4), "#339966"),
            (Color::rgb(0.8, 0.0, 1.0), "#CC00FF"),
            (Color::rgb(0.0, 0.0, 0.0), "#000000"),
            (Color::rgb(0.6, 0.6, 0.6), "#999999"),
        ] {
            let (h, s, v) = color.to_hsv();
            assert!(same_rgb(color, Color::hsv(h, s, v)), "{color:?}");
            assert_eq!(hex(color), text);
        }
        assert!(same_rgb(Color::hsv(360.0, 1.0, 1.0), Color::hsv(0.0, 1.0, 1.0)));
    }
}
