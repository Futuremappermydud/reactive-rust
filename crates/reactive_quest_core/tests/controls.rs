use reactive_quest_core::{
    prelude::*,
    testing,
    view::{dynamic_branch, dynamic_for, dynamic_view},
};

#[test]
fn settings_round_trip() {
    let enabled = signal(true);
    let volume = signal(70.0);
    let language = signal("English");
    let ui = testing::mount(|| {
        ui! {
            Column(gap: 1, width: 70) {
                Setting("Menu button enabled") { Toggle(enabled) }
                Setting("Volume") { Slider(volume, range: 0.0..=100.0, step: 5) }
                Setting("Language") { Dropdown(language, options: ["English", "French"]) }
                Label("Volume is at {volume:.0}%")
            }
        }
    });
    assert!(ui.find("70").rect().width > 0.0);
    ui.find("On").click();
    assert!(!enabled());
    assert!(ui.has_text("Off"));
    ui.find("+").click();
    ui.find("75").scroll(0.0, -1.0);
    ui.find("70").drag(-2.0, 0.0);
    assert!(ui.has_text("Volume is at 60%"));
    let count = ui.node_count();
    for _ in 0..20 {
        ui.find("English").click();
        ui.find("French").click();
        assert_eq!(language(), "French");
        assert_eq!(ui.node_count(), count);
        language.set("English");
        ui.frame();
    }
    assert!(!ui.has_text("French"));
}

#[test]
fn slider_bounds_and_fractional_steps() {
    let value = signal(-1.0);
    let ui = testing::mount(|| Slider::new(value).range(-1.0..=0.3).step(0.5));
    ui.find("-").click();
    assert_eq!(value(), -1.0);
    ui.find("-1").drag(10.0, 0.0);
    assert_eq!(value(), 0.3);
    ui.find("-").click();
    assert_eq!(value(), 0.0);
    value.set(f32::NAN);
    ui.find("+").click();
    assert_eq!(value(), -0.5);
}

#[test]
fn custom_hit_target_and_input_lifetime() {
    let state = press_state();
    let clicks = signal(0);
    let shown = signal(true);
    let ui = testing::mount(|| {
        ui! {
            Pressable(state: state, visible: shown, on_click: || clicks += 1) {
                Label("Like", color: state.pick(INK, SKY, WHITE))
            }
        }
    });
    let label = ui.find("Like");
    label.hover(true);
    assert_eq!(label.data().color, Some(SKY));
    label.press();
    assert_eq!(label.data().color, Some(WHITE));
    label.release();
    label.click();
    ui.pause();
    assert!(!state.hovered());
    label.click();
    ui.resume();
    label.hover(true);
    label.press();
    shown.set(false);
    ui.frame();
    label.click();
    assert!(!state.pressed());
    assert!(!state.hovered());
    assert_eq!(clicks(), 1);
    ui.unmount();
    assert!(!state.hovered());
}

#[test]
fn dynamic_view_rebuilds_and_disposes() {
    let n = signal(1);
    let ui = testing::mount(|| dynamic_view(move || n().to_string()));
    n.set(2);
    ui.frame();
    assert_eq!(ui.texts(), ["2"]);
    assert_eq!(ui.node_count(), 1);
}

#[test]
fn moved_rows_insert_nested_views_in_their_new_positions() {
    let items = signal(vec![1, 2]);
    let expanded = signal(false);
    let ui = testing::mount(|| {
        dynamic_for(items, move |id| {
            views![
                format!("row {id}"),
                dynamic_branch(
                    move || usize::from(expanded()),
                    move |show| {
                        if show == 1 { format!("detail {id}").into_any() } else { ().into_any() }
                    }
                )
            ]
        })
    });
    items.set(vec![2, 1]);
    ui.frame();
    expanded.set(true);
    ui.frame();
    assert_eq!(ui.texts(), ["row 2", "detail 2", "row 1", "detail 1"]);
}

#[test]
fn panicking_row_does_not_orphan_rows_on_next_diff() {
    let rows = signal(vec![1, 2]);
    let ui = testing::mount(|| {
        dynamic_for(rows, |id| {
            assert_ne!(id, 3, "bad row");
            id.to_string()
        })
    });
    rows.set(vec![1, 3, 2]);
    assert_eq!(ui.frame().panics.len(), 1);
    assert!(ui.contains_text("bad row"));
    rows.set(vec![2]);
    ui.frame();
    assert_eq!(ui.texts(), ["2"]);
    assert_eq!(ui.node_count(), 1);
}

#[test]
fn invalid_grid_count_uses_one_column() {
    let ui = testing::mount(|| {
        ui! {
            Grid(columns: -1, width: 60) {
                Label("first")
                Label("second")
            }
        }
    });
    assert!(ui.find("first").rect().y < ui.find("second").rect().y);
}

#[test]
fn slider_tracks_decimal_steps_and_resets_drag_between_presses() {
    let value = signal(0.0);
    let ui = testing::mount(|| Slider::new(value).range(0.0..=1.0).step(0.1));
    let track = ui.find("0");
    track.press();
    track.drag(0.6, 0.0);
    track.release();
    track.press();
    track.drag(0.6, 0.0);
    assert_eq!(value(), 0.0);
    track.drag(0.5, 0.0);
    assert_eq!(value(), 0.1);
    for _ in 0..9 {
        ui.find("+").click();
    }
    assert_eq!(value(), 1.0);
}

#[test]
fn live_button_chrome_and_feedback_follow_visibility() {
    use reactive_quest_core::Feedback;
    let hint = signal("Start");
    let radius = signal(2.0f32);
    let visible = signal(true);
    let ui = testing::mount(|| {
        ui! {
            PrimaryButton("Play", radius: radius, tooltip: hint, visible: visible, on_click: || {})
        }
    });
    let button = ui.find("Play");
    assert_eq!(button.data().tooltip.as_deref(), Some("Start"));
    assert_eq!(button.data().radius, 2.0);
    button.hover(true);
    button.click();
    button.hover(false);
    assert_eq!(ui.take_feedback(), [Feedback::Hover, Feedback::Click]);
    radius.set(0.0);
    hint.set("");
    ui.frame();
    assert_eq!(button.data().tooltip, None);
    assert_eq!(button.data().radius, 0.0);
    visible.set(false);
    ui.frame();
    button.hover(true);
    button.click();
    assert!(ui.take_feedback().is_empty());
}

#[test]
fn image_source_changes_without_remounting() {
    let source = signal(ImageSource::Asset("Cover"));
    let ui = testing::mount(|| ui! { Image(source, width: 10, height: 10, radius: 2) });
    let image = &ui.children()[0];
    assert_eq!(image.data().image, Some(ImageSource::Asset("Cover")));
    source.set(ImageSource::Named("Updated".into()));
    ui.frame();
    assert_eq!(image.data().image, Some(source()));
    // Exercise the embed macro without decoding in the in-memory backend.
    source.set(asset!("controls.rs"));
    ui.frame();
    assert!(matches!(image.data().image, Some(ImageSource::Bytes(bytes)) if !bytes.is_empty()));
    assert_eq!(image.data().radius, 2.0);
    assert_eq!(ui.creates(), 1);
}

#[test]
fn slider_thumb_tracks_the_bound_value() {
    let value = signal(0.0);
    let ui = testing::mount(|| Slider::new(value).width(64));
    let row = &ui.children()[0];
    let track = &row.children()[1];
    let rail = &track.children()[1];
    let fill = &rail.children()[0];
    let thumb = &fill.children()[0];
    for v in [0.0, 25.0, 50.0, 100.0] {
        value.set(v);
        ui.frame();
        let center = thumb.rect().x + thumb.rect().width / 2.0;
        assert!((center - rail.rect().width * v / 100.0).abs() < 0.01);
    }
}
