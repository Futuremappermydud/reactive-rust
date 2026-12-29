//! `Spinner`, shown while something loads.
use super::*;
use crate::WHITE;

const DOTS: usize = 8;

/// A turning ring of dots.
pub struct Spinner {
    common: CommonProps,
    size: f32,
    color: Prop<Color>,
}

impl Default for Spinner {
    fn default() -> Self {
        Self::new()
    }
}

impl Spinner {
    pub fn new() -> Self {
        Spinner { common: CommonProps::default(), size: 8.0, color: Prop::constant(WHITE) }
    }

    /// The width and height of the ring, 8 by default.
    pub fn size(mut self, size: impl Into<f64>) -> Self {
        self.size = size.into() as f32;
        self
    }

    pub fn color(mut self, v: impl IntoProp<Color>) -> Self {
        self.color = v.into_prop();
        self
    }
}
impl_common_props!(Spinner);

impl View for Spinner {
    fn mount(self, ctx: &MountCtx) {
        let size = self.size;
        let dot = size * 0.18;
        let mut dots = Children::empty();
        for i in 0..DOTS {
            let turn = i as f32 / DOTS as f32;
            let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
            let color = self.color.clone();
            dots.push(
                Panel::new()
                    .pin(Pin::Center)
                    .x(sin * (size - dot) / 2.0)
                    .y(-cos * (size - dot) / 2.0)
                    .width(dot)
                    .height(dot)
                    .radius(dot / 2.0)
                    // Clockwise, the way it turns, the dots get brighter.
                    .color(move || {
                        let color = color.get();
                        color.alpha(color.a * (0.15 + 0.85 * turn))
                    }),
            );
        }
        // The ring turns inside of a box, so another width can't move its center.
        let outer = Column { common: self.common, ..Column::new() }
            .align(Align::Center)
            .justify(Justify::Center)
            .mount_node(ctx);
        let ring = ctx.child_of(outer);
        let ring_node = Stack::new().width(size).height(size).children(dots).mount_node(&ring);
        ctx.host.borrow_mut().set(ring_node, Change::Spin(true));
    }
}
