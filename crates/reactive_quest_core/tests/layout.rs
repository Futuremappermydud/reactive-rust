//! Layout tests for Milestone 4: Taffy with ReactiveUI defaults, units, Grid, Stack/Pin,
//! custom `LayoutRule` (`Ring` + `fit`), text measurement caching, and fixed-size layout
//! boundaries.

use reactive_quest_core::{prelude::*, testing};

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn assert_rect(actual: Rect, x: f32, y: f32, w: f32, h: f32) {
    assert!(
        approx(actual.x, x)
            && approx(actual.y, y)
            && approx(actual.width, w)
            && approx(actual.height, h),
        "expected Rect({x}, {y}, {w}, {h}), got {actual:?}"
    );
}

// --- Section 2.12: Row with fixed, grow, percentage, and Grid ---

#[test]
fn section_2_12_row_units_and_grid() {
    const PALETTE: [Color; 8] = [RED, GREEN, BLUE, SKY, WHITE, GRAY, INK, BLACK];
    let ui = testing::mount_in(Size::new(100.0, 100.0), || {
        ui! {
            Column(width: 100.pct()) {
                Row(gap: 2, width: 100.pct(), height: 20) {
                    Panel(width: 30, color: INK) { "Fixed" }
                    Panel(grow: 1, color: INK) { "Takes what's left" }
                    Panel(width: 25.pct(), color: INK) { "A quarter" }
                }
                Grid(columns: 4, gap: 1, width: 100.pct()) {
                    for color in PALETTE {
                        Panel(height: 8, color: color, radius: 1)
                    }
                }
            }
        }
    });

    let root_col = &ui.children()[0];
    let row = &root_col.children()[0];
    let row_items = row.children();
    assert_eq!(row_items.len(), 3);
    // Row width = 100, gap = 2 (two gaps = 4), Fixed = 30, Quarter = 25 -> Grow = 100 - 4 - 30 - 25 = 41.
    assert_rect(row_items[0].rect(), 0.0, 0.0, 30.0, 20.0);
    assert_rect(row_items[1].rect(), 32.0, 0.0, 41.0, 20.0);
    assert_rect(row_items[2].rect(), 75.0, 0.0, 25.0, 20.0);

    // Grid: 4 columns over width 100 with 3 gaps of 1 => each cell width = (100 - 3) / 4 = 24.25 (fractional, NOT rounded!).
    let grid = &root_col.children()[1];
    let cells = grid.children();
    assert_eq!(cells.len(), 8);
    let cell_w = 97.0 / 4.0;
    assert_rect(cells[0].rect(), 0.0, 0.0, cell_w, 8.0);
    assert_rect(cells[1].rect(), cell_w + 1.0, 0.0, cell_w, 8.0);
    assert_rect(cells[3].rect(), 3.0 * (cell_w + 1.0), 0.0, cell_w, 8.0);
    // Second row starts at y = 8 + 1 = 9.
    assert_rect(cells[4].rect(), 0.0, 9.0, cell_w, 8.0);
    assert_rect(cells[7].rect(), 3.0 * (cell_w + 1.0), 9.0, cell_w, 8.0);
}

// --- Section 5.5: ReactiveUI defaults (no shrink, no rounding, padding/margin/align/justify) ---

#[test]
fn reactive_ui_defaults_no_shrink_and_no_rounding() {
    let ui = testing::mount_in(Size::new(50.0, 50.0), || {
        ui! {
            Row(width: 50, height: 10) {
                Panel(width: 30.5, height: 10)
                Panel(width: 30.5, height: 10)
            }
        }
    });

    let row = &ui.children()[0];
    let items = row.children();
    // Web flex would shrink each item to 25.0; ReactiveUI default has flex_shrink = 0.0 and no rounding.
    assert_rect(items[0].rect(), 0.0, 0.0, 30.5, 10.0);
    assert_rect(items[1].rect(), 30.5, 0.0, 30.5, 10.0);
}

#[test]
fn column_padding_margin_align_and_justify() {
    let ui = testing::mount_in(Size::new(100.0, 100.0), || {
        ui! {
            Column(width: 100, height: 60, padding: (5, 10), align: Center, justify: SpaceBetween) {
                Panel(width: 20, height: 10)
                Panel(width: 40, height: 10, margin: (2, 0, 2, 0))
            }
        }
    });

    let col = &ui.children()[0];
    let items = col.children();
    // Inner width = 100 - 20 = 80, centered -> x = 10 + (80 - w) / 2.
    assert_rect(items[0].rect(), 40.0, 5.0, 20.0, 10.0);
    // Bottom of inner box = 60 - 5 = 55; margin bottom = 2 -> y = 55 - 2 - 10 = 43.
    assert_rect(items[1].rect(), 30.0, 43.0, 40.0, 10.0);
}

// --- Section 2.8 & 5.5: Stack, Pin, x/y offsets, visible vs alpha ---

#[test]
fn stack_and_pin_positions_and_offsets() {
    let ui = testing::mount_in(Size::new(100.0, 100.0), || {
        ui! {
            Stack(width: 80, height: 40, padding: 4) {
                Panel(pin: Fill, color: INK)
                Panel(pin: Center, width: 20, height: 10)
                Panel(pin: TopLeft, width: 10, height: 6)
                Panel(pin: BottomRight, width: 10, height: 6)
                Panel(pin: Top, width: 12, height: 4, y: 2)
            }
        }
    });

    let stack = &ui.children()[0];
    let items = stack.children();
    // Inner area: x=4..76 (w=72), y=4..36 (h=32).
    assert_rect(items[0].rect(), 4.0, 4.0, 72.0, 32.0); // Fill
    assert_rect(items[1].rect(), 4.0 + 26.0, 4.0 + 11.0, 20.0, 10.0); // Center
    assert_rect(items[2].rect(), 4.0, 4.0, 10.0, 6.0); // TopLeft
    assert_rect(items[3].rect(), 80.0 - 4.0 - 10.0, 40.0 - 4.0 - 6.0, 10.0, 6.0); // BottomRight
    assert_rect(items[4].rect(), 4.0 + 30.0, 4.0 + 2.0, 12.0, 4.0); // Top + y: 2
}

#[test]
fn visible_false_frees_space_while_alpha_zero_keeps_space() {
    let vis = signal(true);
    let ui = testing::mount_in(Size::new(100.0, 100.0), move || {
        ui! {
            Column(width: 100) {
                Panel(height: 10, visible: vis)
                Panel(height: 10, alpha: 0)
                Panel(height: 10)
            }
        }
    });

    let col = &ui.children()[0];
    assert_rect(col.children()[2].rect(), 0.0, 20.0, 100.0, 10.0);

    vis.set(false);
    ui.frame();
    // Panel 0 freed its space; Panel 1 (alpha: 0) kept its 10 units -> Panel 2 moves to y = 10.
    assert_rect(col.children()[2].rect(), 0.0, 10.0, 100.0, 10.0);
}

// --- Section 2.12: Custom LayoutRule (`Ring` + `fit`) and centering ---

struct Ring {
    radius: f32,
}

impl LayoutRule for Ring {
    fn arrange(&self, space: Space, items: &mut [Item]) -> Size {
        let turn = std::f32::consts::TAU / items.len() as f32;

        for (i, item) in items.iter_mut().enumerate() {
            let size = item.measure(space);
            let (sin, cos) = (turn * i as f32).sin_cos();
            item.place(
                self.radius * sin - size.width / 2.0,
                -self.radius * cos - size.height / 2.0,
            );
        }
        fit(items)
    }
}

#[test]
fn custom_ring_layout_rule_and_reactive_radius() {
    let radius = signal(20.0f32);
    let ui = testing::mount_in(Size::new(100.0, 100.0), move || {
        ui! {
            Column(align: Start) {
                Custom(Ring { radius: radius() }) {
                    for _ in 0..4 {
                        Panel(width: 4, height: 4)
                    }
                }
            }
        }
    });

    let root_children = ui.children();
    let col_children = root_children[0].children();
    let custom = &col_children[0];
    // 4 items of 4×4 at radius 20 -> centers at (0,-20), (20,0), (0,20), (-20,0); box size 44×44.
    assert_rect(custom.rect(), 0.0, 0.0, 44.0, 44.0);
    let items = custom.children();
    assert_rect(items[0].rect(), 20.0, 0.0, 4.0, 4.0); // top
    assert_rect(items[1].rect(), 40.0, 20.0, 4.0, 4.0); // right
    assert_rect(items[2].rect(), 20.0, 40.0, 4.0, 4.0); // bottom
    assert_rect(items[3].rect(), 0.0, 20.0, 4.0, 4.0); // left

    // Updating the radius signal re-runs the Ring layout rule.
    radius.set(10.0);
    ui.frame();
    assert_rect(custom.rect(), 0.0, 0.0, 24.0, 24.0);
    assert_rect(custom.children()[1].rect(), 20.0, 10.0, 4.0, 4.0);
}

#[test]
fn custom_layout_centers_result_when_allocated_larger() {
    let ui = testing::mount_in(Size::new(100.0, 100.0), || {
        ui! {
            Custom(Ring { radius: 10.0 }, width: 64, height: 64) {
                for _ in 0..4 {
                    Panel(width: 4, height: 4)
                }
            }
        }
    });

    let custom = &ui.children()[0];
    // Ring asks for 24×24, element is 64×64 -> centered with offset (20, 20).
    assert_rect(custom.rect(), 0.0, 0.0, 64.0, 64.0);
    assert_rect(custom.children()[0].rect(), 20.0 + 10.0, 20.0 + 0.0, 4.0, 4.0);
}

// --- Section 5.5 & Milestone 4 "Done when": fixed-size layout boundary & text caching ---

#[test]
fn changing_item_inside_fixed_size_panel_lays_out_only_that_panel() {
    let inner_text = signal(String::from("Hi"));
    let ui = testing::mount_in(Size::new(100.0, 100.0), move || {
        ui! {
            Row(gap: 4, width: 100, height: 40) {
                Panel(width: 40, height: 20, padding: 2) {
                    Label("{inner_text}")
                }
                Label("Outside")
            }
        }
    });

    assert_eq!(ui.last_layout_roots(), vec![ui.root_id()]);
    let row = &ui.children()[0];
    let fixed_panel_id = row.children()[0].id();
    let outside_rect_before = ui.find("Outside").rect();
    let places_before = ui.places();

    inner_text.set(String::from("Much longer text"));
    ui.frame();

    // Only the fixed-size Panel was re-laid out — NOT the root!
    assert_eq!(ui.last_layout_roots(), vec![fixed_panel_id]);
    assert_eq!(ui.find("Outside").rect(), outside_rect_before);
    // Only the inner Label's rect changed (1 place call), nothing outside was touched.
    assert_eq!(ui.places() - places_before, 1);
}

#[test]
fn text_measurement_is_cached() {
    let extra = signal(0.0f32);
    let ui = testing::mount_in(Size::new(100.0, 100.0), move || {
        ui! {
            Column(gap: extra) {
                Label("Same")
                Label("Same")
                Label("Same")
            }
        }
    });

    let misses_after_first = ui.measure_misses();
    assert_eq!(misses_after_first, 1, "identical text specs should share one cached measurement");

    extra.set(4.0);
    ui.frame();
    assert_eq!(ui.measure_misses(), misses_after_first, "relayout with same text should hit cache");
}
