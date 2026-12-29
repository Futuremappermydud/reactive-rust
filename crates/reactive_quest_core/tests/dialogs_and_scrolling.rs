use reactive_quest_core::{Feedback, InputMode, prelude::*, testing};

fn long_list(position: ScrollState) -> impl View {
    ui! {
        Column(height: 40, width: 50) {
            Label("Title")
            Row(gap: 1, grow: 1, shrink: 1) {
                ScrollArea(scroll: position, grow: 1) {
                    for i in 0..20 { Label("row {i}", height: 5) }
                }
                Scrollbar(position)
            }
        }
    }
}

#[test]
fn scrolls_between_both_ends() {
    let position = scroll();
    let ui = testing::mount(|| long_list(position));
    ui.frame();
    // 20 rows of 5 in what the title (4.8) leaves of 40.
    assert!((position.max_offset() - (100.0 - 35.2)).abs() < 0.01, "{}", position.max_offset());

    let row = ui.find("row 3");
    row.scroll(0.0, -1.0);
    assert!(position.offset() > 0.0);
    row.scroll(0.0, 10.0);
    assert_eq!(position.offset(), 0.0);
    position.scroll_by(1000.0);
    assert_eq!(position.offset(), position.max_offset());
    position.scroll_to(f32::NAN);
    assert_eq!(position.offset(), position.max_offset());
}

#[test]
fn scrolling_moves_the_content_without_a_new_layout() {
    let position = scroll();
    let ui = testing::mount(|| long_list(position));
    ui.frame();
    let list = &ui.children()[0].children()[1];
    let area = &list.children()[0];
    assert!(area.data().clip);
    let content = &area.children()[0];
    let (height, places) = (content.rect().height, ui.places());

    position.scroll_to(12.0);
    ui.frame();
    assert!(ui.last_layout_roots().is_empty(), "laid out {:?}", ui.last_layout_roots());
    // The content and the thumb.
    assert_eq!(ui.places() - places, 2);
    assert_eq!(content.rect().y, -12.0);
    assert_eq!(content.rect().height, height);

    // The next real layout agrees with it.
    let mut ui = ui;
    ui.resize(Size::new(90.0, 90.0));
    let list = &ui.children()[0].children()[1];
    assert_eq!(list.children()[0].children()[0].rect().y, -12.0);
}

#[test]
fn scrollbar_thumb_follows_and_drags() {
    let position = scroll();
    let ui = testing::mount(|| long_list(position));
    ui.frame();
    ui.frame();
    let list = &ui.children()[0].children()[1];
    let bar = &list.children()[1];
    let track = bar.rect().height;
    assert!((track - 35.2).abs() < 0.01);
    let bars = bar.children();
    let thumb = &bars[1];
    assert!((thumb.rect().height - track * 35.2 / 100.0).abs() < 0.01);

    let travel = track - thumb.rect().height;
    thumb.drag(0.0, -travel / 2.0);
    assert!((position.offset() - position.max_offset() / 2.0).abs() < 0.01);
    thumb.drag(0.0, -travel);
    assert_eq!(position.offset(), position.max_offset());
    assert!((thumb.rect().y - travel).abs() < 0.01);
}

#[test]
fn what_fits_does_not_scroll() {
    let position = scroll();
    let count = signal(20);
    let ui = testing::mount(|| {
        ui! {
            Column {
                ScrollArea(scroll: position, max_height: 30, padding: 1) {
                    for i in 0..count() { Label("row {i}", height: 5) }
                }
                Label("below")
            }
        }
    });
    ui.frame();
    assert_eq!(ui.find("below").rect().y, 30.0);
    position.scroll_by(1000.0);
    ui.frame();
    assert_eq!(position.offset(), 72.0);
    count.set(3);
    ui.frame();
    ui.frame();
    assert_eq!(position.offset(), 0.0);
    assert_eq!(ui.find("below").rect().y, 17.0);
    ui.find("row 0").scroll(0.0, -5.0);
    assert_eq!(position.offset(), 0.0);
}

#[test]
fn a_growing_area_takes_only_the_space_that_is_left() {
    let position = scroll();
    let ui = testing::mount(|| {
        ui! {
            Column(height: 40) {
                ScrollArea(scroll: position, grow: 1) {
                    for i in 0..20 { Label("row {i}", height: 5) }
                }
                Label("below", height: 5)
            }
        }
    });
    assert_eq!(ui.find("below").rect().y, 35.0);
    assert_eq!(position.max_offset(), 65.0);
}

#[test]
fn modal_covers_the_screen_and_blocks_it() {
    let asking = signal(false);
    let behind = signal(0);
    let deleted = signal(false);
    let ui = testing::mount(|| {
        ui! {
            Column {
                // Deep inside something small, but it still covers everything.
                Row(width: 10, height: 5) {
                    Modal(open: asking, padding: 4, gap: 3) {
                        Label("Delete this replay?")
                        PrimaryButton("Delete", on_click: || { deleted.set(true); asking.set(false) })
                    }
                }
                Button("Behind", on_click: || behind += 1)
            }
        }
    });
    assert!(!ui.has_text("Delete this replay?"));
    ui.find("Behind").click();
    assert_eq!(behind(), 1);

    asking.set(true);
    ui.frame();
    let overlay = ui.children().pop().unwrap();
    assert_eq!(overlay.rect(), Rect::new(0.0, 0.0, 100.0, 100.0));
    assert_eq!(overlay.data().input, InputMode::Passive);
    let parts = overlay.children();
    let (backdrop, card) = (&parts[0], &parts[1]);
    assert_eq!(backdrop.rect(), overlay.rect());
    // It has to catch the pointer itself, or clicking next to its buttons would hit the backdrop.
    assert_eq!(card.data().input, InputMode::Passive);
    let r = card.rect();
    assert!(
        (r.x + r.width / 2.0 - 50.0).abs() < 0.01 && (r.y + r.height / 2.0 - 50.0).abs() < 0.01
    );

    ui.find("Behind").click();
    assert_eq!(behind(), 1);
    ui.take_feedback();
    card.hover(true);
    backdrop.hover(true);
    assert!(ui.take_feedback().is_empty());
    // On the dialog, but next to its buttons.
    card.click();
    assert!(asking());

    ui.find("Delete").click();
    assert!(deleted() && !asking());
    ui.find("Behind").click();
    assert_eq!(behind(), 2);

    asking.set(true);
    ui.frame();
    let overlay = ui.children().pop().unwrap();
    overlay.children()[0].click();
    assert!(!asking());
    assert_eq!(ui.take_feedback().last(), Some(&Feedback::Click));
}

#[test]
fn the_last_opened_modal_is_in_front_and_goes_away_with_its_view() {
    let (one, two) = (signal(false), signal(false));
    let shown = signal(true);
    let ui = testing::mount(|| {
        ui! {
            if shown() {
                Modal(open: one, dismissible: false) { Button("one", on_click: || one.set(false)) }
                Modal(open: two) { Button("two", on_click: || two.set(false)) }
            }
            Label("page")
        }
    });
    two.set(true);
    ui.frame();
    one.set(true);
    ui.frame();
    assert_eq!(ui.texts(), ["page", "two", "one"]);
    ui.find("two").click();
    assert!(two());
    // It needs an answer.
    let front = ui.children().pop().unwrap();
    front.children()[0].click();
    assert!(one());
    ui.find("one").click();
    ui.find("two").click();
    assert!(!one() && !two());

    one.set(true);
    ui.frame();
    shown.set(false);
    ui.frame();
    assert_eq!(ui.texts(), ["page"]);
    assert_eq!(ui.node_count(), 1);
    // New views still go before the dialogs.
    shown.set(true);
    ui.frame();
    assert_eq!(ui.texts(), ["page", "one"]);
}

#[test]
fn typing_into_a_text_field() {
    let search = signal(String::new());
    let submitted = signal(None);
    let ui = testing::mount_in(Size::new(140.0, 80.0), || {
        ui! {
            TextField(search, placeholder: "Search", max_length: 8,
                on_submit: |text| submitted.set(Some(text)))
        }
    });
    let count = ui.node_count();
    assert_eq!(ui.texts(), ["Search"]);
    ui.find("Search").click();
    ui.find("Shift").click();
    ui.find("H").click();
    ui.find("i").click();
    ui.find("Space").click();
    ui.find("#+=").click();
    ui.find("!").click();
    ui.find("ABC").click();
    assert_eq!(search(), "Hi !");
    assert!(ui.has_text("Hi !|"));
    ui.find("Delete").click();
    ui.find("Shift").click();
    ui.find("Shift").click();
    for key in ["B", "S", "Q", ".", "X", "Y"] {
        ui.find(key).click();
    }
    assert_eq!(search(), "Hi BSQ.X", "stops at 8 characters");
    ui.find("Done").click();
    assert_eq!(submitted(), Some("Hi BSQ.X".to_string()));
    assert_eq!(ui.texts(), ["Hi BSQ.X"]);
    assert_eq!(ui.node_count(), count, "the keyboard is gone");

    ui.find("Hi BSQ.X").click();
    ui.find("Clear").click();
    ui.find("Delete").click();
    assert_eq!(search(), "");
    submitted.set(None);
    let keyboard = ui.children().pop().unwrap();
    keyboard.children()[0].click();
    assert_eq!(ui.texts(), ["Search"]);
    assert_eq!(submitted(), None);
}

#[test]
fn long_text_stays_on_one_line_and_shows_its_end_while_typing() {
    let text = signal("a rather long search that does not fit into the field at all".to_string());
    let ui = testing::mount_in(Size::new(140.0, 80.0), || ui! { TextField(text, width: 40) });
    let label = ui.find(&text());
    assert!(label.rect().height < 5.0);
    assert_eq!(label.rect().x, 2.0);
    label.click();
    ui.frame();
    ui.frame();
    let preview = ui.find(&format!("{text}|"));
    let keyboard = ui.children().pop().unwrap();
    let parts = keyboard.children();
    let (card, box_) = (&parts[1], &parts[1].children()[0].children()[0].rect());
    assert!(preview.rect().width > box_.width);
    assert!((preview.rect().x + preview.rect().width - box_.width).abs() < 0.01);
    let card = card.rect();
    assert!(card.y >= 0.0 && card.y + card.height <= 80.0, "{card:?}");
    // Every row of keys is inside the dialog.
    let done = ui.find("Done").rect();
    assert!(done.x + done.width <= card.width);
}

#[test]
fn picking_a_color() {
    let color = signal(Color::rgba(0.5, 0.5, 0.5, 0.7));
    let ui = testing::mount(|| ui! { ColorPicker(color) });
    let swatch = &ui.children()[0];
    assert_eq!(swatch.data().color, Some(color()));
    swatch.click();
    let strips = || {
        let card = ui.children().pop().unwrap().children().pop().unwrap().id();
        let dialog = ui.children().pop().unwrap();
        let card = dialog.children().into_iter().find(|n| n.id() == card).unwrap();
        card.children()[1..4].iter().map(|n| n.id()).collect::<Vec<_>>()
    };
    let cell =
        |strip: usize, cell: usize| ui.node(strips()[strip]).children()[0].children()[cell].id();

    // Full saturation, then full brightness. The hue of a gray is red.
    ui.node(cell(1, 11)).press();
    ui.node(cell(2, 11)).press();
    assert!(ui.has_text("#FF0000"));
    assert_eq!(color().a, 0.7);
    // A third of the way along the hue strip, by dragging.
    ui.node(cell(0, 0)).press();
    ui.node(cell(0, 0)).drag(22.0, 0.0);
    assert!(ui.has_text("#00FF00"));
    // The hue survives going through black and gray.
    ui.node(cell(2, 0)).press();
    ui.node(cell(1, 0)).press();
    assert!(ui.has_text("#000000"));
    ui.node(cell(1, 11)).press();
    ui.node(cell(2, 11)).press();
    assert!(ui.has_text("#00FF00"));
    // Follows the outside, without changing what was set.
    let blue = Color::rgb(0.123, 0.2, 0.9);
    color.set(blue);
    ui.frame();
    assert_eq!(color(), blue);
    ui.node(cell(2, 11)).scroll(0.0, -1.0);
    let (h, s, v) = color().to_hsv();
    let (bh, bs, _) = blue.to_hsv();
    assert!((h - bh).abs() < 0.1 && (s - bs).abs() < 0.01 && (v - 0.89).abs() < 0.001);
    ui.find("Done").click();
    assert_eq!(ui.node_count(), 1);
}

#[test]
fn spinner_turns_around_its_middle() {
    let ui = testing::mount(|| ui! { Spinner(size: 10, width: 30, color: SKY) });
    let outer = &ui.children()[0];
    let children = outer.children();
    let ring = &children[0];
    assert!(ring.data().spinning);
    assert_eq!(ring.rect(), Rect::new(10.0, 0.0, 10.0, 10.0));
    let dots = ring.children();
    let (mut x, mut y) = (0.0, 0.0);
    for dot in &dots {
        let r = dot.rect();
        assert!(r.x >= -0.01 && r.x + r.width <= 10.01);
        x += (r.x + r.width / 2.0) / dots.len() as f32;
        y += (r.y + r.height / 2.0) / dots.len() as f32;
    }
    assert!((x - 5.0).abs() < 0.01 && (y - 5.0).abs() < 0.01);
    ui.frame();
    assert!(ui.last_layout_roots().is_empty());
}
