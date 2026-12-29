//! `TextField` and the keyboard it opens.
use super::*;
use crate::{BLUE, Callback, GRAY, INK, Signal, WHITE, signal, view::dynamic_branch, views};

/// One line of text. Clicking it opens a keyboard, and every key writes the signal right away.
pub struct TextField {
    common: CommonProps,
    value: Signal<String>,
    placeholder: Text,
    max_length: usize,
    on_submit: Callback<String>,
}

impl TextField {
    pub fn new(value: Signal<String>) -> Self {
        TextField {
            common: CommonProps::default(),
            value,
            placeholder: Text::constant(""),
            max_length: usize::MAX,
            on_submit: Callback::none(),
        }
    }

    /// Shown while the text is empty.
    pub fn placeholder(mut self, text: impl IntoText) -> Self {
        self.placeholder = text.into_text();
        self
    }

    /// The most characters that can be typed. Text set from code isn't cut.
    pub fn max_length(mut self, characters: usize) -> Self {
        self.max_length = characters;
        self
    }

    /// Called with the text when "Done" is clicked, but not when the keyboard is dismissed.
    pub fn on_submit(mut self, f: impl FnMut(String) + 'static) -> Self {
        self.on_submit = Callback::from_handler(f);
        self
    }
}
impl_common_props!(TextField);

impl View for TextField {
    fn mount(mut self, ctx: &MountCtx) {
        let value = self.value;
        let open = signal(false);
        let on_click = self.common.handlers.on_click.clone();
        self.common.handlers.on_click = Callback::from_action(move || {
            open.set(true);
            on_click.call(());
        });
        self.common.min_width.get_or_insert(Prop::constant(Length::Px(30.0)));
        self.common.height.get_or_insert(Prop::constant(Length::Px(7.0)));
        self.common.padding.get_or_insert(Prop::constant(Edges::xy(0.0, 2.0)));

        let is_empty = move || value.with(String::is_empty);
        let (hint, placeholder) = (self.placeholder.clone(), self.placeholder);
        let node = mount_container(
            ctx,
            NodeKind::Panel,
            // A row, because text in a column wraps to its width.
            ContainerMode::Row,
            self.common,
            None,
            Some(Prop::constant(Align::Center)),
            None,
            Some(Prop::dynamic(move || if open() { BLUE.alpha(0.35) } else { INK })),
            Some(Prop::constant(1.5)),
            views![
                Label::new(move || if is_empty() { hint.get() } else { value() })
                    .color(move || if is_empty() { GRAY } else { WHITE })
            ],
        );
        ctx.host.borrow_mut().set(node, Change::Clip(true));

        // A keyboard has about 45 buttons, so it only exists while it's open.
        let (max_length, on_submit) = (self.max_length, self.on_submit);
        dynamic_branch(
            move || usize::from(open()),
            move |shown| match shown {
                0 => ().into_any(),
                _ => keyboard(value, open, placeholder.clone(), max_length, on_submit.clone()),
            },
        )
        .mount(ctx);
    }
}

/// Letters, then symbols. Both have the same number of keys in each row, so switching between them
/// only changes the text on the keys.
const KEYS: [[&str; 4]; 2] = [
    ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"],
    ["!@#$%^&*()", "-_=+[]{}\\|", ";:'\"<>/?~", "`éñüöäß"],
];
const KEY: f32 = 8.0;
const GAP: f32 = 0.8;
const WIDTH: f32 = 10.0 * KEY + 9.0 * GAP;
/// Fills what the seven keys of the last row leave on each side.
const SIDE_KEY: f32 = (WIDTH - 7.0 * KEY - 8.0 * GAP) / 2.0;

#[derive(Clone, Copy, PartialEq)]
enum Shift {
    Off,
    /// For the next letter.
    Once,
    Locked,
}

fn upper(c: char) -> char {
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(one), None) => one,
        // `ß` would become two letters.
        _ => c,
    }
}

fn keyboard(
    value: Signal<String>,
    open: Signal<bool>,
    placeholder: Text,
    max_length: usize,
    on_submit: Callback<String>,
) -> AnyView {
    let symbols = signal(false);
    let shift = signal(Shift::Off);

    let insert = move |c: char| {
        if value.with(|text| text.chars().count() < max_length) {
            value.update(|text| text.push(c));
        }
    };
    let key_width = |text: &'static str, width: f32| {
        Button::new(text).width(width).height(7).font_size(3).radius(1)
    };
    let row = |row: usize| {
        let mut keys = Children::empty();
        for column in 0..KEYS[0][row].chars().count() {
            let key = move || {
                let c = KEYS[usize::from(symbols())][row].chars().nth(column).unwrap_or(' ');
                if shift() == Shift::Off { c } else { upper(c) }
            };
            keys.push(Button::new(key).width(KEY).height(7).radius(1).on_click(move || {
                insert(key());
                if shift.peek() == Shift::Once {
                    shift.set(Shift::Off);
                }
            }));
        }
        keys
    };
    let line = |keys: Children| Row::new().gap(GAP).justify(Justify::Center).children(keys);

    // Shows the end of a text that doesn't fit, because that's where the typing happens.
    let text_width = signal(0.0f32);
    let box_width = signal(0.0f32);
    let mut text = Label::new(move || {
        if value.with(String::is_empty) { placeholder.get() } else { format!("{value}|") }
    })
    .color(move || if value.with(String::is_empty) { GRAY } else { WHITE });
    text.common.on_size = Some(Rc::new(move |size: Size| text_width.set(size.width)));
    let preview = AnyView::from_mount(move |ctx| {
        let mut common = CommonProps {
            on_size: Some(Rc::new(move |size: Size| box_width.set(size.width))),
            ..CommonProps::default()
        };
        common.grow = Some(Prop::constant(1.0));
        common.shrink = Some(Prop::constant(1.0));
        let too_long = move || text_width() > box_width();
        let node = Row { common, ..Row::new() }
            .align(Align::Center)
            .justify(move || if too_long() { Justify::End } else { Justify::Start })
            .children(views![text])
            .mount_node(ctx);
        ctx.host.borrow_mut().set(node, Change::Clip(true));
    });

    Modal::new()
        .open(open)
        .backdrop(crate::BLACK.alpha(0.3))
        .width(WIDTH + 4.0)
        .padding(2)
        .gap(GAP)
        .children(views![
            Row::new().height(7).gap(2).children(views![
                preview,
                key_width("Clear", SIDE_KEY).on_click(move || value.set(String::new())),
            ]),
            line(row(0)),
            line(row(1)),
            line(row(2)),
            line(views![
                Button::new(move || if shift() == Shift::Locked { "CAPS" } else { "Shift" })
                    .width(SIDE_KEY)
                    .height(7)
                    .font_size(3)
                    .radius(1)
                    .color(move || if shift() == Shift::Off { INK } else { BLUE })
                    .on_click(move || shift.set(match shift.peek() {
                        Shift::Off => Shift::Once,
                        Shift::Once => Shift::Locked,
                        Shift::Locked => Shift::Off,
                    })),
                Row::new().gap(GAP).children(row(3)),
                key_width("Delete", SIDE_KEY).on_click(move || {
                    if value.with(|text| !text.is_empty()) {
                        value.update(|text| {
                            text.pop();
                        });
                    }
                }),
            ]),
            line(views![
                Button::new(move || if symbols() { "ABC" } else { "#+=" })
                    .width(SIDE_KEY)
                    .height(7)
                    .font_size(3)
                    .radius(1)
                    .on_click(move || symbols.toggle()),
                key_width(",", KEY).on_click(move || insert(',')),
                key_width("Space", KEY).grow(1).on_click(move || insert(' ')),
                key_width(".", KEY).on_click(move || insert('.')),
                PrimaryButton::new("Done")
                    .width(SIDE_KEY)
                    .height(7)
                    .font_size(3)
                    .radius(1)
                    .on_click(move || {
                        open.set(false);
                        on_submit.call(value.peek());
                    }),
            ]),
        ])
        .into_any()
}

#[cfg(test)]
mod tests {
    use super::KEYS;

    #[test]
    fn both_pages_have_the_same_keys_and_cover_ascii() {
        for (letters, symbols) in KEYS[0].iter().zip(KEYS[1]) {
            assert_eq!(letters.chars().count(), symbols.chars().count());
        }
        let all = format!("{},. ", KEYS.concat().concat());
        for c in (' '..='~').filter(|c| !c.is_ascii_uppercase()) {
            assert!(all.contains(c), "{c:?} can't be typed");
        }
    }
}
