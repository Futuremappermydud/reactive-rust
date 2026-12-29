//! Pure-Rust desktop test backend and test harness (`testing::mount`).

use crate::{
    FrameReport, Scope,
    backend::{
        Backend, BackendHost, Change, Feedback, Host, InputMode, NodeId, NodeKind, TextSpec,
    },
    frame,
    types::{Color, FontStyle, ImageSource, Rect, Size},
    view::{MountCtx, View},
};
use slotmap::{SlotMap, new_key_type};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

new_key_type! {
    pub struct TestNodeKey;
}

/// Stored state of one node in [`TestBackend`].
#[derive(Debug, Clone)]
pub struct TestNodeData {
    pub kind: NodeKind,
    pub parent: Option<TestNodeKey>,
    pub children: Vec<TestNodeKey>,
    pub text: Option<String>,
    pub font_size: f32,
    pub font_style: FontStyle,
    pub color: Option<Color>,
    pub radius: f32,
    pub image: Option<ImageSource>,
    pub visible: bool,
    pub alpha: f32,
    pub scale: f32,
    pub tooltip: Option<String>,
    pub input: InputMode,
    pub clip: bool,
    pub spinning: bool,
    pub rect: Rect,
}

impl TestNodeData {
    fn new(kind: NodeKind, parent: Option<TestNodeKey>) -> Self {
        TestNodeData {
            kind,
            parent,
            children: Vec::new(),
            text: None,
            font_size: 4.0,
            font_style: FontStyle::Normal,
            color: None,
            radius: 0.0,
            image: None,
            visible: true,
            alpha: 1.0,
            scale: 1.0,
            tooltip: None,
            input: InputMode::None,
            clip: false,
            spinning: false,
            rect: Rect::ZERO,
        }
    }
}

/// In-memory [`Backend`] implementation for running UI tests on the desktop without Unity.
pub struct TestBackend {
    pub root: TestNodeKey,
    pub nodes: SlotMap<TestNodeKey, TestNodeData>,
    pub creates: usize,
    pub moves: usize,
    pub destroys: usize,
    pub places: usize,
    pub feedback_log: Vec<Feedback>,
}

impl TestBackend {
    pub fn new() -> Self {
        let mut nodes = SlotMap::with_key();
        let root = nodes.insert(TestNodeData::new(NodeKind::Container, None));
        TestBackend {
            root,
            nodes,
            creates: 0,
            moves: 0,
            destroys: 0,
            places: 0,
            feedback_log: Vec::new(),
        }
    }

    pub fn get(&self, key: TestNodeKey) -> Option<&TestNodeData> {
        self.nodes.get(key)
    }
}

impl Default for TestBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl Backend for TestBackend {
    type Node = TestNodeKey;

    fn create(&mut self, kind: NodeKind, parent: &Self::Node, index: usize) -> Self::Node {
        let key = self.nodes.insert(TestNodeData::new(kind, Some(*parent)));
        if let Some(p) = self.nodes.get_mut(*parent) {
            let clamped = index.min(p.children.len());
            p.children.insert(clamped, key);
        }
        self.creates += 1;
        key
    }

    fn move_to(&mut self, node: &Self::Node, index: usize) {
        let Some(parent) = self.nodes.get(*node).and_then(|n| n.parent) else { return };
        if let Some(p) = self.nodes.get_mut(parent) {
            let old_pos = p.children.iter().position(|&c| c == *node);
            if let Some(pos) = old_pos {
                if pos == index {
                    return;
                }
                p.children.remove(pos);
            }
            let clamped = index.min(p.children.len());
            p.children.insert(clamped, *node);
            self.moves += 1;
        }
    }

    fn destroy(&mut self, node: &Self::Node) {
        let Some(data) = self.nodes.remove(*node) else { return };
        if let Some(parent) = data.parent
            && let Some(p) = self.nodes.get_mut(parent)
            && let Some(pos) = p.children.iter().position(|&c| c == *node)
        {
            p.children.remove(pos);
        }
        self.destroys += 1;
    }

    fn is_alive(&self, node: &Self::Node) -> bool {
        self.nodes.contains_key(*node)
    }

    fn set(&mut self, node: &Self::Node, change: Change) {
        let Some(data) = self.nodes.get_mut(*node) else { return };
        match change {
            Change::Text(s) => data.text = Some(s),
            Change::FontSize(s) => data.font_size = s,
            Change::FontStyle(s) => data.font_style = s,
            Change::Color(c) => data.color = Some(c),
            Change::Radius(r) => data.radius = r,
            Change::Image(img) => data.image = Some(img),
            Change::Visible(v) => data.visible = v,
            Change::Alpha(a) => data.alpha = a,
            Change::Scale(s) => data.scale = s,
            Change::Tooltip(t) => data.tooltip = t,
            Change::Input(mode) => data.input = mode,
            Change::Clip(clip) => data.clip = clip,
            Change::Spin(spin) => data.spinning = spin,
        }
    }

    fn place(&mut self, node: &Self::Node, rect: Rect) {
        if let Some(data) = self.nodes.get_mut(*node) {
            data.rect = rect;
            self.places += 1;
        }
    }

    fn measure_text(&mut self, text: &TextSpec, max_width: Option<f32>) -> Size {
        // Desktop fixed-width metric (section 5.5): ~0.6 * font_size per character, 1.2 * font_size
        // per line.
        let char_w = text.font_size * 0.6;
        let line_h = text.font_size * 1.2;
        if text.text.is_empty() {
            return Size::new(0.0, line_h);
        }
        let mut width = 0.0f32;
        let mut lines = 0usize;
        for raw_line in text.text.split('\n') {
            let line_w = raw_line.chars().count() as f32 * char_w;
            if let Some(max_w) = max_width
                && max_w > 0.0
                && line_w > max_w
            {
                let per_line = (max_w / char_w).floor().max(1.0);
                let wrapped = (raw_line.chars().count() as f32 / per_line).ceil() as usize;
                lines += wrapped.max(1);
                width = width.max(max_w);
            } else {
                lines += 1;
                width = width.max(line_w);
            }
        }
        Size::new(width, lines.max(1) as f32 * line_h)
    }

    fn feedback(&mut self, kind: Feedback) {
        self.feedback_log.push(kind);
    }
}

/// A mounted UI under test. Dropping it disposes its root [`Scope`].
pub struct TestUi {
    host: Rc<RefCell<BackendHost<TestBackend>>>,
    scope: Option<Scope>,
    viewport: Size,
    hovered: Cell<Option<NodeId>>,
    pressed: Cell<Option<NodeId>>,
}

/// Mounts a view in a desktop [`TestBackend`] with a default 100 × 100 viewport.
pub fn mount<V: View>(build: impl FnOnce() -> V) -> TestUi {
    mount_in(Size::new(100.0, 100.0), build)
}

/// Mounts a view in a desktop [`TestBackend`] with the given viewport size.
pub fn mount_in<V: View>(viewport: Size, build: impl FnOnce() -> V) -> TestUi {
    let backend = TestBackend::new();
    let root_node = backend.root;
    let host = Rc::new(RefCell::new(BackendHost::new(backend, root_node)));
    let shared: crate::backend::SharedHost = host.clone();
    let ctx = MountCtx::root(shared);
    let (scope, ()) = Scope::new(|| {
        let view = build();
        view.mount(&ctx);
    });
    host.borrow_mut().layout(viewport);
    TestUi {
        host,
        scope: Some(scope),
        viewport,
        hovered: Cell::default(),
        pressed: Cell::default(),
    }
}

impl TestUi {
    /// Runs one reactive frame and updates layout.
    pub fn frame(&self) -> FrameReport {
        let report = frame();
        self.cancel_input(false);
        self.host.borrow_mut().layout(self.viewport);
        report
    }

    /// Resizes the test viewport and re-runs layout.
    pub fn resize(&mut self, viewport: Size) {
        self.viewport = viewport;
        self.host.borrow_mut().layout(viewport);
    }

    /// Finds the first visible node whose text equals `text`, panicking if none is found.
    #[track_caller]
    pub fn find(&self, text: &str) -> TestNode<'_> {
        self.try_find(text).unwrap_or_else(|| {
            panic!("no visible node with text {text:?}; visible texts: {:?}", self.texts())
        })
    }

    /// Finds the first visible node whose text equals `text`.
    pub fn try_find(&self, text: &str) -> Option<TestNode<'_>> {
        self.find_all(text).into_iter().next()
    }

    /// Finds all visible nodes whose text equals `text`, in depth-first tree order.
    pub fn find_all(&self, text: &str) -> Vec<TestNode<'_>> {
        let host = self.host.borrow();
        let mut out = Vec::new();
        self.walk_visible(&host, host.root(), &mut |id, data| {
            if data.text.as_deref() == Some(text) {
                out.push(id);
            }
        });
        out.into_iter().map(|id| TestNode { ui: self, id }).collect()
    }

    /// Returns true if any visible node has text equal to `text`.
    pub fn has_text(&self, text: &str) -> bool {
        self.try_find(text).is_some()
    }

    /// Returns true if any visible node's text contains `substring`.
    pub fn contains_text(&self, substring: &str) -> bool {
        self.texts().iter().any(|t| t.contains(substring))
    }

    /// Returns the text of every visible node in depth-first tree order.
    pub fn texts(&self) -> Vec<String> {
        let host = self.host.borrow();
        let mut out = Vec::new();
        self.walk_visible(&host, host.root(), &mut |_, data| {
            if let Some(t) = &data.text {
                out.push(t.clone());
            }
        });
        out
    }

    /// Returns the number of live nodes in the backend (excluding the root container).
    pub fn node_count(&self) -> usize {
        self.host.borrow().backend.nodes.len().saturating_sub(1)
    }

    /// Drains the simulated feedback events in delivery order.
    pub fn take_feedback(&self) -> Vec<Feedback> {
        std::mem::take(&mut self.host.borrow_mut().backend.feedback_log)
    }

    /// Number of nodes created since mount.
    pub fn creates(&self) -> usize {
        self.host.borrow().backend.creates
    }

    pub fn moves(&self) -> usize {
        self.host.borrow().backend.moves
    }

    pub fn destroys(&self) -> usize {
        self.host.borrow().backend.destroys
    }

    pub fn places(&self) -> usize {
        self.host.borrow().backend.places
    }

    pub fn root_id(&self) -> NodeId {
        self.host.borrow().root()
    }

    pub fn last_layout_roots(&self) -> Vec<NodeId> {
        self.host.borrow().last_layout_roots().to_vec()
    }

    pub fn measure_misses(&self) -> usize {
        self.host.borrow().measure_misses()
    }

    /// A node by its id, for something without a text.
    pub fn node(&self, id: NodeId) -> TestNode<'_> {
        TestNode { ui: self, id }
    }

    /// Returns all mounted child nodes of `root` (or of the node found by `id`), in order.
    pub fn children(&self) -> Vec<TestNode<'_>> {
        let ids = self.host.borrow().children_of(self.host.borrow().root()).to_vec();
        ids.into_iter().map(|id| TestNode { ui: self, id }).collect()
    }

    /// Unmounts the UI immediately, disposing its root scope.
    pub fn unmount(mut self) {
        if let Some(scope) = self.scope.take() {
            scope.dispose();
        }
    }

    /// Pauses this UI's root scope (simulating a closed screen sleeping).
    pub fn pause(&self) {
        self.cancel_input(true);
        if let Some(scope) = &self.scope {
            scope.pause();
        }
    }

    /// Resumes this UI's root scope and delivers any updates that arrived while paused.
    pub fn resume(&self) -> FrameReport {
        if let Some(scope) = &self.scope {
            scope.resume();
        }
        self.frame()
    }

    /// Returns whether this UI's root scope is currently paused.
    pub fn is_paused(&self) -> bool {
        self.scope.as_ref().is_some_and(Scope::is_paused)
    }

    fn walk_visible(
        &self,
        host: &BackendHost<TestBackend>,
        node: NodeId,
        visit: &mut impl FnMut(NodeId, &TestNodeData),
    ) {
        let Some(&key) = host.backend_node(node) else { return };
        let Some(data) = host.backend.get(key) else { return };
        if !data.visible {
            return;
        }
        visit(node, data);
        for &child in host.children_of(node) {
            self.walk_visible(host, child, visit);
        }
    }

    fn cancel_input(&self, all: bool) {
        for (slot, pressed) in [(&self.pressed, true), (&self.hovered, false)] {
            if let Some(id) = slot.get()
                && (all || self.ancestor_chain(id).is_empty())
            {
                slot.set(None);
                let handlers = self.host.borrow().handlers(id);
                if let Some(h) = handlers {
                    if pressed {
                        h.on_release.call(());
                    } else {
                        h.on_hover.call(false);
                    }
                }
            }
        }
    }

    fn ancestor_chain(&self, start: NodeId) -> Vec<NodeId> {
        if self.is_paused() {
            return Vec::new();
        }
        let host = self.host.borrow();
        let mut chain = Vec::new();
        let mut cur = Some(start);
        while let Some(id) = cur {
            if !host.layout_props(id).is_some_and(|p| p.visible) {
                return Vec::new();
            }
            chain.push(id);
            cur = host.parent_of(id);
        }
        // An open dialog blocks everything behind it, as it does in the game.
        if host.top_overlay().is_some_and(|top| !chain.contains(&top)) {
            return Vec::new();
        }
        chain
    }
}

impl Drop for TestUi {
    fn drop(&mut self) {
        if let Some(scope) = self.scope.take() {
            scope.dispose();
        }
    }
}

/// Handle to a single node found inside a [`TestUi`].
pub struct TestNode<'a> {
    ui: &'a TestUi,
    id: NodeId,
}

impl<'a> TestNode<'a> {
    pub fn id(&self) -> NodeId {
        self.id
    }

    pub fn children(&self) -> Vec<TestNode<'a>> {
        let ids = self.ui.host.borrow().children_of(self.id).to_vec();
        ids.into_iter().map(|id| TestNode { ui: self.ui, id }).collect()
    }

    pub fn data(&self) -> TestNodeData {
        let host = self.ui.host.borrow();
        let key = *host.backend_node(self.id).expect("node still exists");
        host.backend.get(key).expect("backend node exists").clone()
    }

    pub fn text(&self) -> String {
        self.data().text.unwrap_or_default()
    }

    pub fn rect(&self) -> Rect {
        self.data().rect
    }

    /// Simulates a click on this node (bubbling to the nearest ancestor with `on_click`), then
    /// runs a frame.
    pub fn click(&self) -> FrameReport {
        let handler = self.ui.ancestor_chain(self.id).into_iter().find_map(|id| {
            let h = self.ui.host.borrow().handlers(id)?;
            h.on_click.is_some().then_some(h.on_click)
        });
        if let Some(cb) = handler {
            self.ui.host.borrow_mut().feedback(Feedback::Click);
            cb.call(());
        }
        self.ui.frame()
    }

    /// Simulates hovering (`true` = enter, `false` = exit), then runs a frame.
    pub fn hover(&self, inside: bool) -> FrameReport {
        if inside
            && self.ui.ancestor_chain(self.id).into_iter().any(|id| {
                self.ui.host.borrow().handlers(id).is_some_and(|h| h.mode() == InputMode::Active)
            })
        {
            self.ui.host.borrow_mut().feedback(Feedback::Hover);
        }
        let handler = self.ui.ancestor_chain(self.id).into_iter().find_map(|id| {
            let h = self.ui.host.borrow().handlers(id)?;
            h.on_hover.is_some().then_some((id, h.on_hover))
        });
        if let Some((id, cb)) = handler {
            if inside || self.ui.hovered.get() == Some(id) {
                self.ui.hovered.set(inside.then_some(id));
            }
            cb.call(inside);
        }
        self.ui.frame()
    }

    /// Simulates pressing down on this node, then runs a frame.
    pub fn press(&self) -> FrameReport {
        let handler = self.ui.ancestor_chain(self.id).into_iter().find_map(|id| {
            let h = self.ui.host.borrow().handlers(id)?;
            h.on_press.is_some().then_some((id, h.on_press))
        });
        if let Some((id, cb)) = handler {
            self.ui.pressed.set(Some(id));
            cb.call(());
        }
        self.ui.frame()
    }

    /// Simulates releasing on this node, then runs a frame.
    pub fn release(&self) -> FrameReport {
        let handler = self.ui.ancestor_chain(self.id).into_iter().find_map(|id| {
            let h = self.ui.host.borrow().handlers(id)?;
            h.on_release.is_some().then_some((id, h.on_release))
        });
        if let Some((id, cb)) = handler {
            if self.ui.pressed.get() == Some(id) {
                self.ui.pressed.set(None);
            }
            cb.call(());
        }
        self.ui.frame()
    }

    /// Simulates dragging on this node, then runs a frame.
    pub fn drag(&self, dx: f32, dy: f32) -> FrameReport {
        let handler = self.ui.ancestor_chain(self.id).into_iter().find_map(|id| {
            let h = self.ui.host.borrow().handlers(id)?;
            h.on_drag.is_some().then_some(h.on_drag)
        });
        if let Some(cb) = handler {
            cb.call((dx, dy));
        }
        self.ui.frame()
    }

    /// Simulates scrolling on this node, then runs a frame.
    pub fn scroll(&self, dx: f32, dy: f32) -> FrameReport {
        let handler = self.ui.ancestor_chain(self.id).into_iter().find_map(|id| {
            let h = self.ui.host.borrow().handlers(id)?;
            h.on_scroll.is_some().then_some(h.on_scroll)
        });
        if let Some(cb) = handler {
            cb.call((dx, dy));
        }
        self.ui.frame()
    }
}
