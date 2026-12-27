//! The backend trait and type-erased host that views mount into.

use crate::{
    prop::Callback,
    types::{Align, Color, Edges, FontStyle, ImageSource, Justify, Length, Pin, Rect, Size},
};
use slotmap::{SlotMap, new_key_type};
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
    Interactive(bool),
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
}

impl Handlers {
    pub fn any(&self) -> bool {
        self.on_click.is_some()
            || self.on_hover.is_some()
            || self.on_press.is_some()
            || self.on_release.is_some()
            || self.on_drag.is_some()
            || self.on_scroll.is_some()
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
    fn move_to(&mut self, node: NodeId, parent: NodeId, index: usize);
    fn destroy(&mut self, node: NodeId);
    fn set(&mut self, node: NodeId, change: Change);
    fn set_layout(&mut self, node: NodeId, update: Box<dyn FnOnce(&mut LayoutProps)>);
    fn set_handlers(&mut self, node: NodeId, handlers: Handlers);
    fn feedback(&mut self, kind: Feedback);
    /// Recomputes layout if dirty and writes updated rects to the backend.
    fn layout(&mut self, viewport: Size);
}

struct NodeEntry<N> {
    backend_node: N,
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    layout: LayoutProps,
    handlers: Handlers,
}

/// Wraps any [`Backend`] into a [`Host`].
pub struct BackendHost<B: Backend> {
    pub backend: B,
    root: NodeId,
    nodes: SlotMap<NodeId, NodeEntry<B::Node>>,
    layout_dirty: bool,
}

impl<B: Backend> BackendHost<B> {
    pub fn new(backend: B, root_node: B::Node) -> Self {
        let mut nodes = SlotMap::with_key();
        let root = nodes.insert(NodeEntry {
            backend_node: root_node,
            parent: None,
            children: Vec::new(),
            layout: LayoutProps::default(),
            handlers: Handlers::default(),
        });
        BackendHost { backend, root, nodes, layout_dirty: true }
    }

    pub fn backend_node(&self, id: NodeId) -> Option<&B::Node> {
        self.nodes.get(id).map(|e| &e.backend_node)
    }

    pub fn handlers(&self, id: NodeId) -> Option<Handlers> {
        self.nodes.get(id).map(|e| e.handlers.clone())
    }

    pub fn layout_props(&self, id: NodeId) -> Option<&LayoutProps> {
        self.nodes.get(id).map(|e| &e.layout)
    }

    pub fn children_of(&self, id: NodeId) -> &[NodeId] {
        self.nodes.get(id).map_or(&[], |e| &e.children)
    }

    pub fn is_dirty(&self) -> bool {
        self.layout_dirty
    }

    pub fn mark_clean(&mut self) {
        self.layout_dirty = false;
    }
}

impl<B: Backend> Host for BackendHost<B> {
    fn root(&self) -> NodeId {
        self.root
    }

    fn create(&mut self, kind: NodeKind, parent: NodeId, index: usize) -> NodeId {
        let parent_node = self.nodes[parent].backend_node.clone();
        let clamped = index.min(self.nodes[parent].children.len());
        let backend_node = self.backend.create(kind, &parent_node, clamped);
        let id = self.nodes.insert(NodeEntry {
            backend_node,
            parent: Some(parent),
            children: Vec::new(),
            layout: LayoutProps::default(),
            handlers: Handlers::default(),
        });
        self.nodes[parent].children.insert(clamped, id);
        self.layout_dirty = true;
        id
    }

    fn move_to(&mut self, node: NodeId, parent: NodeId, index: usize) {
        if let Some(p) = self.nodes.get_mut(parent) {
            if let Some(pos) = p.children.iter().position(|&c| c == node) {
                p.children.remove(pos);
            }
            let clamped = index.min(p.children.len());
            p.children.insert(clamped, node);
            let bn = self.nodes[node].backend_node.clone();
            self.backend.move_to(&bn, clamped);
            self.layout_dirty = true;
        }
    }

    fn destroy(&mut self, node: NodeId) {
        let Some(entry) = self.nodes.remove(node) else { return };
        if let Some(parent) = entry.parent
            && let Some(p) = self.nodes.get_mut(parent)
            && let Some(pos) = p.children.iter().position(|&c| c == node)
        {
            p.children.remove(pos);
        }
        for child in entry.children {
            self.destroy(child);
        }
        self.backend.destroy(&entry.backend_node);
        self.layout_dirty = true;
    }

    fn set(&mut self, node: NodeId, change: Change) {
        if let Some(entry) = self.nodes.get_mut(node) {
            if let Change::Visible(v) = change {
                entry.layout.visible = v;
                self.layout_dirty = true;
            }
            if matches!(change, Change::Text(_) | Change::FontSize(_) | Change::FontStyle(_)) {
                self.layout_dirty = true;
            }
            let bn = entry.backend_node.clone();
            self.backend.set(&bn, change);
        }
    }

    fn set_layout(&mut self, node: NodeId, update: Box<dyn FnOnce(&mut LayoutProps)>) {
        if let Some(entry) = self.nodes.get_mut(node) {
            update(&mut entry.layout);
            self.layout_dirty = true;
        }
    }

    fn set_handlers(&mut self, node: NodeId, handlers: Handlers) {
        if let Some(entry) = self.nodes.get_mut(node) {
            let interactive = handlers.any();
            entry.handlers = handlers;
            let bn = entry.backend_node.clone();
            self.backend.set(&bn, Change::Interactive(interactive));
        }
    }

    fn feedback(&mut self, kind: Feedback) {
        self.backend.feedback(kind);
    }

    fn layout(&mut self, _viewport: Size) {
        self.layout_dirty = false;
    }
}

pub type SharedHost = Rc<RefCell<dyn Host>>;
