//! Core UI value types: colors, lengths, edges, alignment, geometry, and image sources.

/// An RGBA color with components in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Color { r, g, b, a: 1.0 }
    }

    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Color { r, g, b, a }
    }

    pub const fn alpha(self, a: f32) -> Self {
        Color { a, ..self }
    }

    /// An opaque color from its hue in degrees, and its saturation and brightness in `0.0..=1.0`.
    pub fn hsv(hue: f32, saturation: f32, brightness: f32) -> Self {
        let channel = |n: f32| {
            let k = (n + hue.rem_euclid(360.0) / 60.0) % 6.0;
            brightness * (1.0 - saturation * k.min(4.0 - k).clamp(0.0, 1.0))
        };
        Color::rgb(channel(5.0), channel(3.0), channel(1.0))
    }

    /// The hue in degrees, and the saturation and brightness in `0.0..=1.0`. The hue of a gray is
    /// 0, and so is the saturation of black.
    pub fn to_hsv(self) -> (f32, f32, f32) {
        let max = self.r.max(self.g).max(self.b);
        let range = max - self.r.min(self.g).min(self.b);
        let hue = if range <= 0.0 {
            0.0
        } else if max == self.r {
            60.0 * ((self.g - self.b) / range).rem_euclid(6.0)
        } else if max == self.g {
            60.0 * ((self.b - self.r) / range + 2.0)
        } else {
            60.0 * ((self.r - self.g) / range + 4.0)
        };
        (hue, if max <= 0.0 { 0.0 } else { range / max }, max)
    }
}

pub const WHITE: Color = Color::rgb(1.0, 1.0, 1.0);
pub const BLACK: Color = Color::rgb(0.0, 0.0, 0.0);
pub const GRAY: Color = Color::rgb(0.6, 0.6, 0.6);
pub const RED: Color = Color::rgb(0.95, 0.25, 0.25);
pub const GREEN: Color = Color::rgb(0.25, 0.85, 0.4);
pub const BLUE: Color = Color::rgb(0.2, 0.5, 1.0);
pub const SKY: Color = Color::rgb(0.35, 0.72, 1.0);
pub const INK: Color = Color::rgba(0.08, 0.09, 0.13, 0.9);
pub const TRANSPARENT: Color = Color::rgba(0.0, 0.0, 0.0, 0.0);

/// A layout dimension: automatic, UI units, or a percentage of the parent.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Length {
    #[default]
    Auto,
    Px(f32),
    Pct(f32),
}

impl From<f32> for Length {
    fn from(v: f32) -> Self {
        Length::Px(v)
    }
}

impl From<i32> for Length {
    fn from(v: i32) -> Self {
        Length::Px(v as f32)
    }
}

impl From<u32> for Length {
    fn from(v: u32) -> Self {
        Length::Px(v as f32)
    }
}

/// Extension methods for numeric units like `50.pct()`.
pub trait NumExt {
    fn pct(self) -> Length;
}

impl NumExt for f32 {
    fn pct(self) -> Length {
        Length::Pct(self)
    }
}

impl NumExt for i32 {
    fn pct(self) -> Length {
        Length::Pct(self as f32)
    }
}

impl NumExt for u32 {
    fn pct(self) -> Length {
        Length::Pct(self as f32)
    }
}

/// Insets around an element (margin or padding), in UI units.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Edges {
    pub const ZERO: Self = Edges { top: 0.0, right: 0.0, bottom: 0.0, left: 0.0 };

    pub const fn all(v: f32) -> Self {
        Edges { top: v, right: v, bottom: v, left: v }
    }

    pub const fn xy(vertical: f32, horizontal: f32) -> Self {
        Edges { top: vertical, right: horizontal, bottom: vertical, left: horizontal }
    }

    pub const fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Edges { top, right, bottom, left }
    }
}

impl From<f32> for Edges {
    fn from(v: f32) -> Self {
        Edges::all(v)
    }
}

impl From<i32> for Edges {
    fn from(v: i32) -> Self {
        Edges::all(v as f32)
    }
}

impl From<(f32, f32)> for Edges {
    fn from((v, h): (f32, f32)) -> Self {
        Edges::xy(v, h)
    }
}

impl From<(i32, i32)> for Edges {
    fn from((v, h): (i32, i32)) -> Self {
        Edges::xy(v as f32, h as f32)
    }
}

impl From<(f32, f32, f32, f32)> for Edges {
    fn from((top, right, bottom, left): (f32, f32, f32, f32)) -> Self {
        Edges::new(top, right, bottom, left)
    }
}

impl From<(i32, i32, i32, i32)> for Edges {
    fn from((top, right, bottom, left): (i32, i32, i32, i32)) -> Self {
        Edges::new(top as f32, right as f32, bottom as f32, left as f32)
    }
}

/// Cross-axis alignment inside a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Stretch,
    Start,
    Center,
    End,
}

/// Main-axis distribution inside a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

/// Absolute pinning inside a parent (especially a `Stack`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pin {
    Fill,
    Center,
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Shorthand alignment/pin marker that works in `align: Center`, `justify: Center`, and
/// `pin: Center`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Center;

/// Shorthand alignment marker that works in `align: Start` and `justify: Start`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Start;

/// Shorthand alignment marker that works in `align: End` and `justify: End`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct End;

impl From<Center> for Align {
    fn from(_: Center) -> Self {
        Align::Center
    }
}
impl From<Center> for Justify {
    fn from(_: Center) -> Self {
        Justify::Center
    }
}
impl From<Center> for Pin {
    fn from(_: Center) -> Self {
        Pin::Center
    }
}
impl From<Start> for Align {
    fn from(_: Start) -> Self {
        Align::Start
    }
}
impl From<Start> for Justify {
    fn from(_: Start) -> Self {
        Justify::Start
    }
}
impl From<End> for Align {
    fn from(_: End) -> Self {
        Align::End
    }
}
impl From<End> for Justify {
    fn from(_: End) -> Self {
        Justify::End
    }
}

/// Font style for `Label`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum FontStyle {
    #[default]
    Normal,
    Bold,
    Italic,
    BoldItalic,
}

/// A 2D size in UI units.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const ZERO: Self = Size { width: 0.0, height: 0.0 };

    pub const fn new(width: f32, height: f32) -> Self {
        Size { width, height }
    }
}

/// A positioned rectangle in parent-local UI units.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const ZERO: Self = Rect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 };

    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Rect { x, y, width, height }
    }
}

/// A 2D point or offset.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// An image source for `Image`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSource {
    /// A Unity Resources path or exact loaded sprite name.
    Asset(&'static str),
    /// Encoded PNG or JPEG data. See [`asset!`](crate::asset).
    Bytes(&'static [u8]),
    /// An owned Resources path or loaded sprite name.
    Named(String),
}

impl From<&'static str> for ImageSource {
    fn from(name: &'static str) -> Self {
        ImageSource::Asset(name)
    }
}

impl From<String> for ImageSource {
    fn from(name: String) -> Self {
        ImageSource::Named(name)
    }
}

/// Embeds a PNG or JPEG relative to the Rust source file, without runtime filesystem access.
#[macro_export]
macro_rules! asset {
    ($path:expr $(,)?) => {
        $crate::ImageSource::Bytes(include_bytes!($path))
    };
}
