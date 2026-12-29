//! The backend trait and type-erased host that views mount into.

use crate::{
    layout::{LayoutEngine, LayoutNodeMeta, LayoutRule},
    prop::Callback,
    types::{Align, Color, Edges, FontStyle, ImageSource, Justify, Length, Pin, Rect, Size},
};
use slotmap::{SecondaryMap, SlotMap, new_key_type};
use std::{cell::RefCell, rc::Rc};

/// What kind of Unity / test object a node represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Container,
    Panel,
    Label,
    Image,
    Button,
    PrimaryButton,
}

/// One visual or behavioral property update sent to the backend.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Text(String),
    FontSize(f32),
    FontStyle(FontStyle),
    Color(Color),
    Radius(f32),
    Image(ImageSource),
    Visible(bool),
    Alpha(f32),
    Scale(f32),
    Tooltip(Option<String>),
    Input(InputMode),
    /// Hides whatever its children draw outside of it.
    Clip(bool),
    /// Turns it around its center at a steady speed while its screen is open.
    Spin(bool),
}

/// How a node takes part in pointer input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InputMode {
    /// The pointer goes through it.
    #[default]
    None,
    /// It catches the pointer, but doesn't feel like something to click: no hover vibration.
    Passive,
    Active,
}

/// Text parameters passed to [`Backend::measure_text`].
#[derive(Debug, Clone, PartialEq)]
pub struct TextSpec {
    pub text: String,
    pub font_size: f32,
    pub style: FontStyle,
}

/// Tactile / audio feedback triggered by controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feedback {
    Click,
    Hover,
}

/// The small boundary between the pure-Rust core and Unity (or the desktop test backend).
pub trait Backend: 'static {
    type Node: Clone + 'static;

    fn create(&mut self, kind: NodeKind, parent: &Self::Node, index: usize) -> Self::Node;
    fn move_to(&mut self, node: &Self::Node, index: usize);
    fn destroy(&mut self, node: &Self::Node);
    fn is_alive(&self, node: &Self::Node) -> bool;

    /// Text, color, sprite, alpha and so on, one change at a time.
    fn set(&mut self, node: &Self::Node, change: Change);
    /// Where layout put it.
    fn place(&mut self, node: &Self::Node, rect: Rect);
    fn measure_text(&mut self, text: &TextSpec, max_width: Option<f32>) -> Size;

    /// Click sound and vibration.
    fn feedback(&mut self, kind: Feedback);

    /// Optional backend-specific handle for a node (used by `Raw` on Unity).
    fn raw_handle(&self, _node: &Self::Node) -> Option<Box<dyn std::any::Any>> {
        None
    }
}

/// Layout direction / strategy for a container node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ContainerMode {
    #[default]
    Column,
    Row,
    Stack,
    Grid {
        columns: usize,
    },
    Custom,
}

/// Layout properties stored on a node for the layout engine (Milestone 4).
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutProps {
    pub mode: ContainerMode,
    pub width: Length,
    pub height: Length,
    pub min_width: Length,
    pub max_width: Length,
    pub min_height: Length,
    pub max_height: Length,
    pub margin: Edges,
    pub padding: Edges,
    pub gap: f32,
    pub grow: f32,
    pub shrink: f32,
    pub align: Align,
    pub justify: Justify,
    pub pin: Option<Pin>,
    pub x: f32,
    pub y: f32,
    pub visible: bool,
}

impl Default for LayoutProps {
    fn default() -> Self {
        LayoutProps {
            mode: ContainerMode::Column,
            width: Length::Auto,
            height: Length::Auto,
            min_width: Length::Auto,
            max_width: Length::Auto,
            min_height: Length::Auto,
            max_height: Length::Auto,
            margin: Edges::ZERO,
            padding: Edges::ZERO,
            gap: 0.0,
            grow: 0.0,
            shrink: 0.0, // ReactiveUI default: items don't shrink
            align: Align::Stretch,
            justify: Justify::Start,
            pin: None,
            x: 0.0,
            y: 0.0,
            visible: true,
        }
    }
}

/// Pointer callbacks attached to a node.
#[derive(Default, Clone)]
pub struct Handlers {
    pub on_click: Callback<()>,
    pub on_hover: Callback<bool>,
    pub on_press: Callback<()>,
    pub on_release: Callback<()>,
    pub on_drag: Callback<(f32, f32)>,
    pub on_scroll: Callback<(f32, f32)>,
    /// Catches the pointer without hover feedback, like the area behind a dialog.
    pub passive: bool,
}

impl Handlers {
    pub fn any(&self) -> bool {
        self.mode() != InputMode::None
    }

    /// Something that only scrolls is passive, so a scrolling area doesn't vibrate on hover.
    pub fn mode(&self) -> InputMode {
        let active = self.on_click.is_some()
            || self.on_hover.is_some()
            || self.on_press.is_some()
            || self.on_release.is_some()
            || self.on_drag.is_some();
        match (active, self.passive) {
            (true, false) => InputMode::Active,
            _ if active || self.passive || self.on_scroll.is_some() => InputMode::Passive,
            _ => InputMode::None,
        }
    }
}

new_key_type! {
    /// Handle to a mounted backend node inside a [`Host`].
    pub struct NodeId;
}

/// Type-erased host interface used by [`View`](crate::View) while mounting and updating nodes.
pub trait Host: 'static {
    fn root(&self) -> NodeId;
    fn create(&mut self, kind: NodeKind, parent: NodeId, index: usize) -> NodeId;
    /// Creates a container that fills the root and is drawn over everything else in it.
    fn create_overlay(&mut self) -> NodeId;
    /// Puts an overlay in front of the other ones.
    fn raise_overlay(&mut self, node: NodeId);
    fn move_to(&mut self, node: NodeId, parent: NodeId, index: usize);
    fn destroy(&mut self, node: NodeId);
    fn set(&mut self, node: NodeId, change: Change);
    fn set_layout(&mut self, node: NodeId, update: Box<dyn FnOnce(&mut LayoutProps)>);
    fn set_layout_rule(&mut self, node: NodeId, rule: Rc<dyn LayoutRule>);
    fn set_handlers(&mut self, node: NodeId, handlers: Handlers);
    /// Calls `f` whenever layout gives the node another size. It runs in the middle of layout, so
    /// it may only write signals.
    fn watch_size(&mut self, node: NodeId, f: Rc<dyn Fn(Size)>);
    fn feedback(&mut self, kind: Feedback);
    fn raw_handle(&self, node: NodeId) -> Option<Box<dyn std::any::Any>>;
    /// Recomputes layout if dirty and writes updated rects to the backend.
    fn layout(&mut self, viewport: Size);
}

/// Wraps any [`Backend`] into a [`Host`] with an integrated Taffy layout engine.
pub struct BackendHost<B: Backend> {
    pub backend: B,
    root: NodeId,
    /// Allocation map for valid `NodeId` keys.
    nodes: SlotMap<NodeId, ()>,
    backend_nodes: SecondaryMap<NodeId, B::Node>,
    handlers: SecondaryMap<NodeId, Handlers>,
    meta: SecondaryMap<NodeId, LayoutNodeMeta>,
    /// Children of the root that cover it. They always come after its other children.
    overlays: Vec<NodeId>,
    engine: LayoutEngine,
}

impl<B: Backend> BackendHost<B> {
    pub fn new(backend: B, root_node: B::Node) -> Self {
        let mut nodes = SlotMap::with_key();
        let root = nodes.insert(());
        let mut backend_nodes = SecondaryMap::new();
        backend_nodes.insert(root, root_node);
        let mut handlers = SecondaryMap::new();
        handlers.insert(root, Handlers::default());
        let mut meta = SecondaryMap::new();
        meta.insert(root, LayoutNodeMeta::new(NodeKind::Container, None));
        let engine = LayoutEngine::new(root);
        BackendHost {
            backend,
            root,
            nodes,
            backend_nodes,
            handlers,
            meta,
            overlays: Vec::new(),
            engine,
        }
    }

    pub fn backend_node(&self, id: NodeId) -> Option<&B::Node> {
        self.backend_nodes.get(id)
    }

    pub fn handlers(&self, id: NodeId) -> Option<Handlers> {
        self.handlers.get(id).cloned()
    }

    pub fn layout_props(&self, id: NodeId) -> Option<&LayoutProps> {
        self.meta.get(id).map(|m| &m.props)
    }

    pub fn children_of(&self, id: NodeId) -> &[NodeId] {
        self.meta.get(id).map_or(&[], |m| &m.children)
    }

    pub fn is_overlay(&self, id: NodeId) -> bool {
        self.overlays.contains(&id)
    }

    /// The overlay in front of everything else, if one is open.
    pub fn top_overlay(&self) -> Option<NodeId> {
        let visible = |id: &NodeId| self.meta.get(*id).is_some_and(|m| m.props.visible);
        self.overlays.iter().rev().copied().find(visible)
    }

    pub fn parent_of(&self, id: NodeId) -> Option<NodeId> {
        self.meta.get(id).and_then(|m| m.parent)
    }

    pub fn node_kind(&self, id: NodeId) -> Option<NodeKind> {
        self.meta.get(id).map(|m| m.kind)
    }

    /// The roots that Taffy actually re-laid out during the most recent [`layout`](Host::layout)
    /// call (empty if nothing was dirty).
    pub fn last_layout_roots(&self) -> &[NodeId] {
        &self.engine.last_layout_roots
    }

    /// Number of uncached text measurements performed by [`Backend::measure_text`].
    pub fn measure_misses(&self) -> usize {
        self.engine.measure_misses
    }
}

impl<B: Backend> Host for BackendHost<B> {
    fn root(&self) -> NodeId {
        self.root
    }

    fn create(&mut self, kind: NodeKind, parent: NodeId, index: usize) -> NodeId {
        let parent_node = self.backend_nodes[parent].clone();
        let clamped = index.min(self.meta[parent].children.len());
        let backend_node = self.backend.create(kind, &parent_node, clamped);
        let id = self.nodes.insert(());
        self.backend_nodes.insert(id, backend_node);
        self.handlers.insert(id, Handlers::default());
        self.meta.insert(id, LayoutNodeMeta::new(kind, Some(parent)));
        let parent_is_custom = self.meta[parent].rule.is_some();
        self.meta[parent].children.insert(clamped, id);
        self.engine.add_node(id, parent, clamped, parent_is_custom);
        self.engine.mark_dirty_node(parent, false, self.root, &self.meta);
        id
    }

    fn create_overlay(&mut self) -> NodeId {
        let id = self.create(NodeKind::Container, self.root, usize::MAX);
        self.overlays.push(id);
        self.set_layout(
            id,
            Box::new(|l| {
                l.mode = ContainerMode::Stack;
                l.pin = Some(Pin::Fill);
            }),
        );
        id
    }

    fn raise_overlay(&mut self, node: NodeId) {
        if let Some(pos) = self.overlays.iter().position(|&n| n == node) {
            self.overlays[pos..].rotate_left(1);
            let last = self.meta[self.root].children.len() - 1;
            self.move_to(node, self.root, last);
        }
    }

    fn move_to(&mut self, node: NodeId, parent: NodeId, index: usize) {
        let Some(p) = self.meta.get_mut(parent) else { return };
        if let Some(pos) = p.children.iter().position(|&c| c == node) {
            if pos == index {
                return;
            }
            p.children.remove(pos);
        } else {
            return;
        }
        let clamped = index.min(p.children.len());
        p.children.insert(clamped, node);
        let parent_is_custom = p.rule.is_some();
        let bn = self.backend_nodes[node].clone();
        self.backend.move_to(&bn, clamped);
        self.engine.move_node(node, parent, clamped, parent_is_custom);
        self.engine.mark_dirty_node(parent, false, self.root, &self.meta);
    }

    fn destroy(&mut self, node: NodeId) {
        if self.nodes.remove(node).is_none() {
            return;
        }
        let bn = self.backend_nodes.remove(node);
        self.handlers.remove(node);
        self.overlays.retain(|&n| n != node);
        let Some(m) = self.meta.remove(node) else { return };
        if let Some(parent) = m.parent
            && let Some(p) = self.meta.get_mut(parent)
            && let Some(pos) = p.children.iter().position(|&c| c == node)
        {
            p.children.remove(pos);
        }
        for child in m.children {
            self.destroy(child);
        }
        self.engine.remove_node(node);
        if let Some(bn) = bn {
            self.backend.destroy(&bn);
        }
        if let Some(parent) = m.parent
            && self.meta.contains_key(parent)
        {
            self.engine.mark_dirty_node(parent, false, self.root, &self.meta);
        }
    }

    fn set(&mut self, node: NodeId, change: Change) {
        let Some(m) = self.meta.get_mut(node) else { return };
        let mut dirty_outer = false;
        match &change {
            Change::Visible(v) if m.props.visible != *v => {
                m.props.visible = *v;
                dirty_outer = true;
            }
            Change::Text(t) if m.text.as_deref() != Some(t.as_str()) => {
                m.text = Some(t.clone());
                dirty_outer = true;
            }
            Change::FontSize(sz) if m.font_size != *sz => {
                m.font_size = *sz;
                dirty_outer = true;
            }
            Change::FontStyle(st) if m.font_style != *st => {
                m.font_style = *st;
                dirty_outer = true;
            }
            _ => {}
        }
        if let Some(bn) = self.backend_nodes.get(node) {
            self.backend.set(bn, change);
        }
        if dirty_outer {
            self.engine.mark_dirty_node(node, true, self.root, &self.meta);
        }
    }

    fn set_layout(&mut self, node: NodeId, update: Box<dyn FnOnce(&mut LayoutProps)>) {
        let Some(m) = self.meta.get_mut(node) else { return };
        let before = m.props.clone();
        update(&mut m.props);
        if m.props == before {
            return;
        }
        // Moving something doesn't change any size, so scrolling and dragging skip layout.
        let moved = LayoutProps { x: before.x, y: before.y, ..m.props.clone() } == before;
        if moved {
            let (dx, dy) = (m.props.x - before.x, m.props.y - before.y);
            // A custom rule places its children itself and doesn't look at `x` and `y`.
            let by_rule =
                m.parent.is_some_and(|p| self.meta.get(p).is_some_and(|p| p.rule.is_some()));
            let m = &mut self.meta[node];
            if !by_rule && let Some(rect) = &mut m.last_rect {
                rect.x += dx;
                rect.y += dy;
                let rect = *rect;
                if m.props.visible
                    && let Some(bn) = self.backend_nodes.get(node)
                {
                    self.backend.place(bn, rect);
                }
            }
            return;
        }
        let affects_outer = m.props.width != before.width
            || m.props.height != before.height
            || m.props.min_width != before.min_width
            || m.props.max_width != before.max_width
            || m.props.min_height != before.min_height
            || m.props.max_height != before.max_height
            || m.props.margin != before.margin
            || m.props.grow != before.grow
            || m.props.shrink != before.shrink
            || m.props.pin != before.pin
            || m.props.x != before.x
            || m.props.y != before.y
            || m.props.visible != before.visible;
        self.engine.mark_dirty_node(node, affects_outer, self.root, &self.meta);
    }

    fn set_layout_rule(&mut self, node: NodeId, rule: Rc<dyn LayoutRule>) {
        let Some(m) = self.meta.get_mut(node) else { return };
        let was_custom = m.rule.is_some();
        m.props.mode = ContainerMode::Custom;
        m.rule = Some(rule);
        if !was_custom {
            self.engine.detach_children_for_custom(node);
        }
        // A custom layout's desired size may change when its rule changes, unless it has a fixed
        // size boundary itself.
        let affects_outer = !m.is_boundary();
        self.engine.mark_dirty_node(node, affects_outer, self.root, &self.meta);
    }

    fn set_handlers(&mut self, node: NodeId, handlers: Handlers) {
        if let Some(entry) = self.handlers.get_mut(node) {
            let mode = handlers.mode();
            *entry = handlers;
            if let Some(bn) = self.backend_nodes.get(node) {
                self.backend.set(bn, Change::Input(mode));
            }
        }
    }

    fn watch_size(&mut self, node: NodeId, f: Rc<dyn Fn(Size)>) {
        if let Some(m) = self.meta.get_mut(node) {
            m.on_size = Some(f);
        }
    }

    fn feedback(&mut self, kind: Feedback) {
        self.backend.feedback(kind);
    }

    fn raw_handle(&self, node: NodeId) -> Option<Box<dyn std::any::Any>> {
        self.backend_nodes.get(node).and_then(|n| self.backend.raw_handle(n))
    }

    fn layout(&mut self, viewport: Size) {
        self.engine.compute_and_place(
            self.root,
            viewport,
            &mut self.meta,
            &self.backend_nodes,
            &mut self.backend,
        );
    }
}

pub type SharedHost = Rc<RefCell<dyn Host>>;
