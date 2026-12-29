//! Flexbox, Grid, Stack/Pin, and custom `LayoutRule` layout engine powered by Taffy.

use crate::{
    backend::{Backend, ContainerMode, LayoutProps, NodeId, NodeKind, TextSpec},
    types::{Align, FontStyle, Justify, Length, Pin, Rect, Size},
};
use slotmap::SecondaryMap;
use std::{cell::RefCell, collections::BTreeMap, marker::PhantomData, rc::Rc};
use taffy::{TraversePartialTree, prelude as tf};

/// Available space passed to a custom [`LayoutRule`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Space {
    pub width: Option<f32>,
    pub height: Option<f32>,
}

impl Space {
    pub const fn new(width: Option<f32>, height: Option<f32>) -> Self {
        Space { width, height }
    }
}

/// One child item passed to [`LayoutRule::arrange`].
pub struct Item<'a> {
    node: NodeId,
    measure_fn: &'a dyn Fn(NodeId, Space) -> Size,
    size: Size,
    x: f32,
    y: f32,
    measured: bool,
}

impl<'a> Item<'a> {
    fn new(node: NodeId, measure_fn: &'a dyn Fn(NodeId, Space) -> Size) -> Self {
        Item { node, measure_fn, size: Size::ZERO, x: 0.0, y: 0.0, measured: false }
    }

    /// Measures this child within `space` and remembers its resulting size.
    pub fn measure(&mut self, space: Space) -> Size {
        let size = (self.measure_fn)(self.node, space);
        self.size = size;
        self.measured = true;
        size
    }

    /// Places this child at `(x, y)` inside the custom layout's coordinate space.
    pub fn place(&mut self, x: f32, y: f32) {
        self.x = x;
        self.y = y;
    }

    /// The child's current rectangle.
    pub fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.size.width, self.size.height)
    }
}

/// A custom layout algorithm for the [`Custom`](crate::Custom) element.
pub trait LayoutRule: 'static {
    fn arrange(&self, space: Space, items: &mut [Item]) -> Size;
}

/// Moves `items` so that their bounding box starts at `(0, 0)` and returns that box's size.
pub fn fit(items: &mut [Item]) -> Size {
    if items.is_empty() {
        return Size::ZERO;
    }
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for item in items.iter() {
        min_x = min_x.min(item.x);
        min_y = min_y.min(item.y);
        max_x = max_x.max(item.x + item.size.width);
        max_y = max_y.max(item.y + item.size.height);
    }
    for item in items.iter_mut() {
        item.x -= min_x;
        item.y -= min_y;
    }
    Size::new((max_x - min_x).max(0.0), (max_y - min_y).max(0.0))
}

/// Type-erased static or reactive layout rule passed to [`Custom::new`](crate::Custom::new).
pub enum RuleProp {
    Static(Rc<dyn LayoutRule>),
    Dynamic(Rc<dyn Fn() -> Rc<dyn LayoutRule>>),
}

/// Marker for static [`LayoutRule`] values.
pub struct StaticRule;
/// Marker for reactive closures returning a [`LayoutRule`].
pub struct DynamicRule<R>(PhantomData<R>);

/// Converts either a concrete [`LayoutRule`] or a reactive closure returning one into a
/// [`RuleProp`].
pub trait IntoLayoutRule<Marker> {
    fn into_rule(self) -> RuleProp;
}

impl<R: LayoutRule> IntoLayoutRule<StaticRule> for R {
    fn into_rule(self) -> RuleProp {
        RuleProp::Static(Rc::new(self))
    }
}

impl<R: LayoutRule, F: Fn() -> R + 'static> IntoLayoutRule<DynamicRule<R>> for F {
    fn into_rule(self) -> RuleProp {
        RuleProp::Dynamic(Rc::new(move || Rc::new(self())))
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct TextCacheKey {
    text: String,
    font_size_bits: u32,
    style: FontStyle,
    max_width_bits: Option<u32>,
}

/// Per-node layout metadata stored by [`LayoutEngine`].
pub(crate) struct LayoutNodeMeta {
    pub kind: NodeKind,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub props: LayoutProps,
    pub text: Option<String>,
    pub font_size: f32,
    pub font_style: FontStyle,
    pub rule: Option<Rc<dyn LayoutRule>>,
    pub last_rect: Option<Rect>,
    pub custom_arranged: Option<(Size, Vec<(NodeId, Rect)>)>,
    pub on_size: Option<Rc<dyn Fn(Size)>>,
}

impl LayoutNodeMeta {
    pub fn new(kind: NodeKind, parent: Option<NodeId>) -> Self {
        LayoutNodeMeta {
            kind,
            parent,
            children: Vec::new(),
            props: LayoutProps::default(),
            text: None,
            font_size: 4.0,
            font_style: FontStyle::Normal,
            rule: None,
            last_rect: None,
            custom_arranged: None,
            on_size: None,
        }
    }

    pub fn is_boundary(&self) -> bool {
        self.props.visible
            && matches!(self.props.width, Length::Px(_))
            && matches!(self.props.height, Length::Px(_))
            && self.last_rect.is_some()
    }
}

/// Wraps Taffy with ReactiveUI defaults, cached text measurement, custom layout rules, and
/// fixed-size panel boundaries.
pub(crate) struct LayoutEngine {
    taffy: tf::TaffyTree<NodeId>,
    taffy_ids: SecondaryMap<NodeId, tf::NodeId>,
    text_cache: BTreeMap<TextCacheKey, Size>,
    last_viewport: Option<Size>,
    dirty_roots: Vec<NodeId>,
    pub last_layout_roots: Vec<NodeId>,
    pub measure_misses: usize,
}

impl LayoutEngine {
    pub fn new(root: NodeId) -> Self {
        let mut taffy = tf::TaffyTree::new();
        // Section 5.5: Taffy rounds to whole numbers by default, which is too coarse for VR UI units.
        taffy.disable_rounding();
        let mut taffy_ids = SecondaryMap::new();
        let root_tf =
            taffy.new_leaf_with_context(tf::Style::default(), root).expect("taffy root node");
        taffy_ids.insert(root, root_tf);
        LayoutEngine {
            taffy,
            taffy_ids,
            text_cache: BTreeMap::new(),
            last_viewport: None,
            dirty_roots: vec![root],
            last_layout_roots: Vec::new(),
            measure_misses: 0,
        }
    }

    pub fn add_node(&mut self, id: NodeId, parent: NodeId, index: usize, parent_is_custom: bool) {
        let tf_node =
            self.taffy.new_leaf_with_context(default_taffy_style(), id).expect("taffy node");
        self.taffy_ids.insert(id, tf_node);
        if !parent_is_custom && let Some(&parent_tf) = self.taffy_ids.get(parent) {
            let count = self.taffy.child_count(parent_tf);
            let clamped = index.min(count);
            let _ = self.taffy.insert_child_at_index(parent_tf, clamped, tf_node);
        }
    }

    pub fn move_node(&mut self, id: NodeId, parent: NodeId, index: usize, parent_is_custom: bool) {
        if parent_is_custom {
            return;
        }
        let (Some(&tf_node), Some(&parent_tf)) =
            (self.taffy_ids.get(id), self.taffy_ids.get(parent))
        else {
            return;
        };
        let _ = self.taffy.remove_child(parent_tf, tf_node);
        let count = self.taffy.child_count(parent_tf);
        let clamped = index.min(count);
        let _ = self.taffy.insert_child_at_index(parent_tf, clamped, tf_node);
    }

    pub fn remove_node(&mut self, id: NodeId) {
        if let Some(tf_node) = self.taffy_ids.remove(id) {
            let _ = self.taffy.remove(tf_node);
        }
        self.dirty_roots.retain(|&n| n != id);
    }

    pub fn detach_children_for_custom(&mut self, id: NodeId) {
        if let Some(&tf_node) = self.taffy_ids.get(id) {
            let _ = self.taffy.set_children(tf_node, &[]);
        }
    }

    pub fn mark_dirty_node(
        &mut self,
        node: NodeId,
        affects_outer: bool,
        root: NodeId,
        meta: &SecondaryMap<NodeId, LayoutNodeMeta>,
    ) {
        if let Some(&tf_node) = self.taffy_ids.get(node) {
            let _ = self.taffy.mark_dirty(tf_node);
        }
        // Walk up to the nearest fixed-size boundary (or `root`).
        let mut cur =
            if affects_outer { meta.get(node).and_then(|m| m.parent) } else { Some(node) };
        let mut boundary = root;
        while let Some(cand) = cur {
            if let Some(&tf_cand) = self.taffy_ids.get(cand) {
                let _ = self.taffy.mark_dirty(tf_cand);
            }
            if cand == root {
                boundary = root;
                break;
            }
            if let Some(m) = meta.get(cand) {
                if m.is_boundary() {
                    boundary = cand;
                    break;
                }
                cur = m.parent;
            } else {
                break;
            }
        }
        if !self.dirty_roots.contains(&boundary) {
            self.dirty_roots.push(boundary);
        }
    }

    pub fn sync_style(
        &mut self,
        id: NodeId,
        meta: &SecondaryMap<NodeId, LayoutNodeMeta>,
        root: NodeId,
        viewport: Size,
    ) {
        let Some(&tf_node) = self.taffy_ids.get(id) else { return };
        let Some(m) = meta.get(id) else { return };
        let parent_is_stack = m
            .parent
            .and_then(|p| meta.get(p))
            .is_some_and(|pm| pm.props.mode == ContainerMode::Stack);
        let style = if id == root {
            tf::Style {
                display: tf::Display::Flex,
                flex_direction: tf::FlexDirection::Column,
                size: tf::Size {
                    width: tf::length(viewport.width),
                    height: tf::length(viewport.height),
                },
                ..default_taffy_style()
            }
        } else {
            to_taffy_style(&m.props, parent_is_stack)
        };
        let _ = self.taffy.set_style(tf_node, style);
    }

    pub fn compute_and_place<B: Backend>(
        &mut self,
        root: NodeId,
        viewport: Size,
        meta: &mut SecondaryMap<NodeId, LayoutNodeMeta>,
        backend_nodes: &SecondaryMap<NodeId, B::Node>,
        backend: &mut B,
    ) {
        if self.last_viewport != Some(viewport) {
            self.last_viewport = Some(viewport);
            self.dirty_roots.clear();
            self.dirty_roots.push(root);
        }
        if self.dirty_roots.is_empty() {
            self.last_layout_roots.clear();
            return;
        }

        let roots_to_run: Vec<NodeId> = if self.dirty_roots.contains(&root) {
            self.dirty_roots.clear();
            vec![root]
        } else {
            let candidates = std::mem::take(&mut self.dirty_roots);
            // Drop any boundary that is a descendant of another dirty boundary, or no longer exists.
            candidates
                .iter()
                .copied()
                .filter(|&cand| {
                    meta.contains_key(cand) && !has_ancestor_in(cand, &candidates, meta)
                })
                .collect()
        };

        self.last_layout_roots = roots_to_run.clone();

        for layout_root in roots_to_run {
            self.sync_subtree_styles(layout_root, root, viewport, meta);
            let avail = if layout_root == root {
                tf::Size {
                    width: tf::AvailableSpace::Definite(viewport.width),
                    height: tf::AvailableSpace::Definite(viewport.height),
                }
            } else if let Some(rect) = meta.get(layout_root).and_then(|m| m.last_rect) {
                tf::Size {
                    width: tf::AvailableSpace::Definite(rect.width),
                    height: tf::AvailableSpace::Definite(rect.height),
                }
            } else {
                tf::Size {
                    width: tf::AvailableSpace::Definite(viewport.width),
                    height: tf::AvailableSpace::Definite(viewport.height),
                }
            };

            self.compute_taffy_node(layout_root, avail, meta, backend);
            self.place_subtree(layout_root, layout_root == root, meta, backend_nodes, backend);
        }
    }

    fn sync_subtree_styles(
        &mut self,
        node: NodeId,
        root: NodeId,
        viewport: Size,
        meta: &SecondaryMap<NodeId, LayoutNodeMeta>,
    ) {
        self.sync_style(node, meta, root, viewport);
        let children: Vec<NodeId> = meta.get(node).map_or_default(|m| m.children.clone());
        for child in children {
            self.sync_subtree_styles(child, root, viewport, meta);
        }
    }

    fn compute_taffy_node<B: Backend>(
        &mut self,
        node: NodeId,
        avail: tf::Size<tf::AvailableSpace>,
        meta: &mut SecondaryMap<NodeId, LayoutNodeMeta>,
        backend: &mut B,
    ) {
        // Use RefCell wrappers so a `Custom` LayoutRule's `Item::measure` can recursively measure
        // its children through this same engine without unsafe code.
        let Some(&tf_node) = self.taffy_ids.get(node) else { return };
        let engine_cell = RefCell::new(MeasureCtx {
            taffy: &mut self.taffy,
            taffy_ids: &self.taffy_ids,
            text_cache: &mut self.text_cache,
            measure_misses: &mut self.measure_misses,
            meta,
            backend,
        });
        compute_taffy_inner(&engine_cell, tf_node, avail);
    }

    fn place_subtree<B: Backend>(
        &mut self,
        node: NodeId,
        is_root_pass: bool,
        meta: &mut SecondaryMap<NodeId, LayoutNodeMeta>,
        backend_nodes: &SecondaryMap<NodeId, B::Node>,
        backend: &mut B,
    ) {
        let Some(&tf_node) = self.taffy_ids.get(node) else { return };
        let Ok(layout) = self.taffy.layout(tf_node).copied() else { return };

        let (parent_id, props, is_custom, custom_arranged, children) = {
            let Some(m) = meta.get(node) else { return };
            (
                m.parent,
                m.props.clone(),
                m.rule.is_some(),
                m.custom_arranged.clone(),
                m.children.clone(),
            )
        };

        if !props.visible {
            return;
        }

        // For a boundary root pass (where `node != root`), keep `node`'s own outer `(x, y)` from
        // its parent and only update its children.
        let rect = if !is_root_pass {
            meta.get(node).and_then(|m| m.last_rect).unwrap_or_else(|| {
                Rect::new(
                    layout.location.x,
                    layout.location.y,
                    layout.size.width,
                    layout.size.height,
                )
            })
        } else if let Some(pid) = parent_id {
            compute_placed_rect(&props, layout, meta.get(pid))
        } else {
            Rect::new(layout.location.x, layout.location.y, layout.size.width, layout.size.height)
        };

        // The root belongs to whoever mounted it.
        let backend_node = parent_id.and_then(|_| backend_nodes.get(node));
        place_node(node, rect, meta, backend_node, backend);

        if is_custom {
            if let Some((arranged_size, item_rects)) = custom_arranged {
                // Section 5.5: if the custom element ended up larger than the rule asked for,
                // center the arranged result inside it.
                let pad = props.padding;
                let inner_w = (rect.width - pad.left - pad.right).max(0.0);
                let inner_h = (rect.height - pad.top - pad.bottom).max(0.0);
                let ox = pad.left + (inner_w - arranged_size.width).max(0.0) / 2.0;
                let oy = pad.top + (inner_h - arranged_size.height).max(0.0) / 2.0;
                for (child_id, item_rect) in item_rects {
                    let final_rect = Rect::new(
                        item_rect.x + ox,
                        item_rect.y + oy,
                        item_rect.width,
                        item_rect.height,
                    );
                    place_node(child_id, final_rect, meta, backend_nodes.get(child_id), backend);
                    // Lay out any descendants of the custom-placed child.
                    let grand_children: Vec<NodeId> =
                        meta.get(child_id).map_or_default(|m| m.children.clone());
                    if !grand_children.is_empty() {
                        self.compute_taffy_node(
                            child_id,
                            tf::Size {
                                width: tf::AvailableSpace::Definite(final_rect.width),
                                height: tf::AvailableSpace::Definite(final_rect.height),
                            },
                            meta,
                            backend,
                        );
                        for gc in grand_children {
                            self.place_subtree(gc, true, meta, backend_nodes, backend);
                        }
                    }
                }
            }
            return;
        }

        for child in children {
            self.place_subtree(child, true, meta, backend_nodes, backend);
        }
    }
}

/// Remembers where a node is, and passes on what changed.
fn place_node<B: Backend>(
    node: NodeId,
    rect: Rect,
    meta: &mut SecondaryMap<NodeId, LayoutNodeMeta>,
    backend_node: Option<&B::Node>,
    backend: &mut B,
) {
    let Some(m) = meta.get_mut(node) else { return };
    let before = m.last_rect.replace(rect);
    if before == Some(rect) {
        return;
    }
    if let Some(bn) = backend_node {
        backend.place(bn, rect);
    }
    let size = Size::new(rect.width, rect.height);
    if let Some(on_size) = &m.on_size
        && before.is_none_or(|b| Size::new(b.width, b.height) != size)
    {
        on_size(size);
    }
}

struct MeasureCtx<'a, B: Backend> {
    taffy: &'a mut tf::TaffyTree<NodeId>,
    taffy_ids: &'a SecondaryMap<NodeId, tf::NodeId>,
    text_cache: &'a mut BTreeMap<TextCacheKey, Size>,
    measure_misses: &'a mut usize,
    meta: &'a mut SecondaryMap<NodeId, LayoutNodeMeta>,
    backend: &'a mut B,
}

fn compute_taffy_inner<B: Backend>(
    cell: &RefCell<MeasureCtx<'_, B>>,
    tf_node: tf::NodeId,
    avail: tf::Size<tf::AvailableSpace>,
) {
    // Take taffy out temporarily via unsafe-free swap? No: `compute_layout_with_measure` needs
    // `&mut TaffyTree`, and a `Custom` node may recursively measure its children (which also needs
    // `&mut TaffyTree`). To avoid double-borrowing `TaffyTree`, we pre-evaluate any `Custom` rules
    // bottom-up before running `compute_layout_with_measure` on the ancestor!
    let custom_nodes = {
        let ctx = cell.borrow();
        collect_custom_nodes_bottom_up(&ctx, tf_node)
    };
    for custom_id in custom_nodes {
        measure_custom_node(cell, custom_id, avail);
    }

    let mut ctx = cell.borrow_mut();
    let MeasureCtx { taffy, text_cache, measure_misses, meta, backend, .. } = &mut *ctx;
    let _ = taffy.compute_layout_with_measure(
        tf_node,
        avail,
        |known_dimensions, available_space, _node_id, node_context, _style| {
            let Some(&mut id) = node_context else { return tf::Size::ZERO };
            let Some(m) = meta.get(id) else { return tf::Size::ZERO };
            if !m.props.visible {
                return tf::Size::ZERO;
            }
            if let Some((arranged, _)) = &m.custom_arranged {
                return tf::Size {
                    width: known_dimensions.width.unwrap_or(arranged.width),
                    height: known_dimensions.height.unwrap_or(arranged.height),
                };
            }
            measure_leaf_node(
                m,
                known_dimensions,
                available_space,
                text_cache,
                measure_misses,
                *backend,
            )
        },
    );
}

fn collect_custom_nodes_bottom_up<B: Backend>(
    ctx: &MeasureCtx<'_, B>,
    tf_node: tf::NodeId,
) -> Vec<NodeId> {
    let mut out = Vec::new();
    fn visit<B: Backend>(ctx: &MeasureCtx<'_, B>, id: NodeId, out: &mut Vec<NodeId>) {
        let Some(m) = ctx.meta.get(id) else { return };
        if !m.props.visible {
            return;
        }
        for &child in &m.children {
            visit(ctx, child, out);
        }
        if m.rule.is_some() {
            out.push(id);
        }
    }
    if let Some(&id) = ctx.taffy.get_node_context(tf_node) {
        visit(ctx, id, &mut out);
    }
    out
}

fn measure_custom_node<B: Backend>(
    cell: &RefCell<MeasureCtx<'_, B>>,
    custom_id: NodeId,
    parent_avail: tf::Size<tf::AvailableSpace>,
) {
    let (rule, children, pad, explicit_w, explicit_h) = {
        let ctx = cell.borrow();
        let Some(m) = ctx.meta.get(custom_id) else { return };
        let Some(rule) = m.rule.clone() else { return };
        let visible_children: Vec<NodeId> = m
            .children
            .iter()
            .copied()
            .filter(|&c| ctx.meta.get(c).is_some_and(|cm| cm.props.visible))
            .collect();
        let ew = match m.props.width {
            Length::Px(w) => Some(w),
            _ => None,
        };
        let eh = match m.props.height {
            Length::Px(h) => Some(h),
            _ => None,
        };
        (rule, visible_children, m.props.padding, ew, eh)
    };

    let space = Space {
        width: explicit_w
            .or(match parent_avail.width {
                tf::AvailableSpace::Definite(w) => Some(w),
                _ => None,
            })
            .map(|w| (w - pad.left - pad.right).max(0.0)),
        height: explicit_h
            .or(match parent_avail.height {
                tf::AvailableSpace::Definite(h) => Some(h),
                _ => None,
            })
            .map(|h| (h - pad.top - pad.bottom).max(0.0)),
    };

    let measure_child = |child_id: NodeId, child_space: Space| -> Size {
        let child_avail = tf::Size {
            width: child_space
                .width
                .map_or(tf::AvailableSpace::MaxContent, tf::AvailableSpace::Definite),
            height: child_space
                .height
                .map_or(tf::AvailableSpace::MaxContent, tf::AvailableSpace::Definite),
        };
        let mut ctx = cell.borrow_mut();
        let Some(&child_tf) = ctx.taffy_ids.get(child_id) else { return Size::ZERO };
        let MeasureCtx { taffy, text_cache, measure_misses, meta, backend, .. } = &mut *ctx;
        let _ = taffy.compute_layout_with_measure(
            child_tf,
            child_avail,
            |known_dimensions, available_space, _nid, node_context, _style| {
                let Some(&mut id) = node_context else { return tf::Size::ZERO };
                let Some(m) = meta.get(id) else { return tf::Size::ZERO };
                if !m.props.visible {
                    return tf::Size::ZERO;
                }
                if let Some((arranged, _)) = &m.custom_arranged {
                    return tf::Size {
                        width: known_dimensions.width.unwrap_or(arranged.width),
                        height: known_dimensions.height.unwrap_or(arranged.height),
                    };
                }
                measure_leaf_node(
                    m,
                    known_dimensions,
                    available_space,
                    text_cache,
                    measure_misses,
                    *backend,
                )
            },
        );
        taffy.layout(child_tf).map(|l| Size::new(l.size.width, l.size.height)).unwrap_or(Size::ZERO)
    };

    let mut items: Vec<Item<'_>> = children.iter().map(|&c| Item::new(c, &measure_child)).collect();
    let arranged_size = rule.arrange(space, &mut items);
    let rects: Vec<(NodeId, Rect)> = items.iter().map(|i| (i.node, i.rect())).collect();

    let mut ctx = cell.borrow_mut();
    if let Some(m) = ctx.meta.get_mut(custom_id) {
        m.custom_arranged = Some((arranged_size, rects));
    }
    if let Some(&tf_node) = ctx.taffy_ids.get(custom_id) {
        let _ = ctx.taffy.mark_dirty(tf_node);
    }
}

fn measure_leaf_node<B: Backend>(
    m: &LayoutNodeMeta,
    known_dimensions: tf::Size<Option<f32>>,
    available_space: tf::Size<tf::AvailableSpace>,
    text_cache: &mut BTreeMap<TextCacheKey, Size>,
    measure_misses: &mut usize,
    backend: &mut B,
) -> tf::Size<f32> {
    let is_button = matches!(m.kind, NodeKind::Button | NodeKind::PrimaryButton);
    let is_text = m.kind == NodeKind::Label || is_button;
    if !is_text {
        return tf::Size {
            width: known_dimensions.width.unwrap_or(0.0),
            height: known_dimensions.height.unwrap_or(0.0),
        };
    }

    let text = m.text.as_deref().unwrap_or("");
    let pad_x = if is_button { 4.0 } else { 0.0 };
    let pad_y = if is_button { 2.0 } else { 0.0 };

    let max_width = known_dimensions
        .width
        .or(match available_space.width {
            tf::AvailableSpace::Definite(w) => Some(w),
            _ => None,
        })
        .map(|w| (w - pad_x).max(0.0));

    let cache_key = TextCacheKey {
        text: text.to_string(),
        font_size_bits: m.font_size.to_bits(),
        style: m.font_style,
        max_width_bits: max_width.map(f32::to_bits),
    };
    let measured = if let Some(&cached) = text_cache.get(&cache_key) {
        cached
    } else {
        *measure_misses += 1;
        let spec = TextSpec { text: text.to_string(), font_size: m.font_size, style: m.font_style };
        let sz = backend.measure_text(&spec, max_width);
        // Live counters and clocks can generate distinct strings indefinitely.
        const MAX_CACHE_ENTRIES: usize = 2048;
        if text.len() <= 4096 {
            if text_cache.len() >= MAX_CACHE_ENTRIES {
                text_cache.clear();
            }
            text_cache.insert(cache_key, sz);
        }
        sz
    };

    tf::Size {
        width: known_dimensions.width.unwrap_or(measured.width + pad_x),
        height: known_dimensions.height.unwrap_or(measured.height + pad_y),
    }
}

fn compute_placed_rect(
    props: &LayoutProps,
    layout: tf::Layout,
    parent: Option<&LayoutNodeMeta>,
) -> Rect {
    let w = layout.size.width;
    let h = layout.size.height;
    let parent_is_stack = parent.is_some_and(|p| p.props.mode == ContainerMode::Stack);
    let parent_rect = parent.and_then(|p| p.last_rect).unwrap_or(Rect::ZERO);
    let pad = parent.map(|p| p.props.padding).unwrap_or_default();
    let inner_w = (parent_rect.width - pad.left - pad.right).max(0.0);
    let inner_h = (parent_rect.height - pad.top - pad.bottom).max(0.0);

    match props.pin {
        Some(Pin::Fill) => Rect::new(pad.left + props.x, pad.top + props.y, inner_w, inner_h),
        Some(Pin::Center) => Rect::new(
            pad.left + (inner_w - w) / 2.0 + props.x,
            pad.top + (inner_h - h) / 2.0 + props.y,
            w,
            h,
        ),
        Some(Pin::Top) => {
            Rect::new(pad.left + (inner_w - w) / 2.0 + props.x, pad.top + props.y, w, h)
        }
        Some(Pin::Bottom) => Rect::new(
            pad.left + (inner_w - w) / 2.0 + props.x,
            parent_rect.height - pad.bottom - h + props.y,
            w,
            h,
        ),
        Some(Pin::Left) => {
            Rect::new(pad.left + props.x, pad.top + (inner_h - h) / 2.0 + props.y, w, h)
        }
        Some(Pin::Right) => Rect::new(
            parent_rect.width - pad.right - w + props.x,
            pad.top + (inner_h - h) / 2.0 + props.y,
            w,
            h,
        ),
        Some(Pin::TopLeft) => Rect::new(pad.left + props.x, pad.top + props.y, w, h),
        Some(Pin::TopRight) => {
            Rect::new(parent_rect.width - pad.right - w + props.x, pad.top + props.y, w, h)
        }
        Some(Pin::BottomLeft) => {
            Rect::new(pad.left + props.x, parent_rect.height - pad.bottom - h + props.y, w, h)
        }
        Some(Pin::BottomRight) => Rect::new(
            parent_rect.width - pad.right - w + props.x,
            parent_rect.height - pad.bottom - h + props.y,
            w,
            h,
        ),
        None if parent_is_stack => Rect::new(pad.left + props.x, pad.top + props.y, w, h),
        None => Rect::new(layout.location.x + props.x, layout.location.y + props.y, w, h),
    }
}

fn has_ancestor_in(
    node: NodeId,
    set: &[NodeId],
    meta: &SecondaryMap<NodeId, LayoutNodeMeta>,
) -> bool {
    let mut cur = meta.get(node).and_then(|m| m.parent);
    while let Some(p) = cur {
        if set.contains(&p) {
            return true;
        }
        cur = meta.get(p).and_then(|m| m.parent);
    }
    false
}

fn default_taffy_style() -> tf::Style {
    tf::Style {
        flex_direction: tf::FlexDirection::Column,
        flex_shrink: 0.0,
        min_size: tf::Size { width: tf::length(0.0_f32), height: tf::length(0.0_f32) },
        ..tf::Style::default()
    }
}

fn to_dim(len: Length) -> tf::Dimension {
    match len {
        Length::Auto => tf::auto(),
        Length::Px(v) => tf::length(v),
        Length::Pct(p) => tf::percent(p / 100.0),
    }
}

fn to_min_dim(len: Length) -> tf::Dimension {
    match len {
        // Section 5.5: ReactiveUI has no automatic minimum size.
        Length::Auto => tf::length(0.0_f32),
        Length::Px(v) => tf::length(v),
        Length::Pct(p) => tf::percent(p / 100.0),
    }
}

fn to_taffy_style(props: &LayoutProps, parent_is_stack: bool) -> tf::Style {
    let display = if !props.visible {
        tf::Display::None
    } else if matches!(props.mode, ContainerMode::Grid { .. }) {
        tf::Display::Grid
    } else {
        tf::Display::Flex
    };

    let flex_direction = match props.mode {
        ContainerMode::Row => tf::FlexDirection::Row,
        _ => tf::FlexDirection::Column,
    };

    let grid_template_columns = match props.mode {
        ContainerMode::Grid { columns } => vec![tf::fr(1.0_f32); columns.clamp(1, 1024)],
        _ => Vec::new(),
    };

    let position = if parent_is_stack || props.pin.is_some() {
        tf::Position::Absolute
    } else {
        tf::Position::Relative
    };

    let inset = if props.pin == Some(Pin::Fill) {
        tf::Rect {
            left: tf::length(0.0_f32),
            right: tf::length(0.0_f32),
            top: tf::length(0.0_f32),
            bottom: tf::length(0.0_f32),
        }
    } else {
        tf::Rect::auto()
    };

    let align_items = Some(match props.align {
        Align::Stretch => tf::AlignItems::Stretch,
        Align::Start => tf::AlignItems::FlexStart,
        Align::Center => tf::AlignItems::Center,
        Align::End => tf::AlignItems::FlexEnd,
    });

    let justify_content = Some(match props.justify {
        Justify::Start => tf::JustifyContent::FlexStart,
        Justify::Center => tf::JustifyContent::Center,
        Justify::End => tf::JustifyContent::FlexEnd,
        Justify::SpaceBetween => tf::JustifyContent::SpaceBetween,
        Justify::SpaceAround => tf::JustifyContent::SpaceAround,
        Justify::SpaceEvenly => tf::JustifyContent::SpaceEvenly,
    });

    tf::Style {
        display,
        position,
        inset,
        flex_direction,
        flex_grow: props.grow,
        flex_shrink: props.shrink,
        align_items,
        justify_content,
        grid_template_columns,
        size: tf::Size { width: to_dim(props.width), height: to_dim(props.height) },
        min_size: tf::Size {
            width: to_min_dim(props.min_width),
            height: to_min_dim(props.min_height),
        },
        max_size: tf::Size { width: to_dim(props.max_width), height: to_dim(props.max_height) },
        margin: tf::Rect {
            top: tf::length(props.margin.top),
            right: tf::length(props.margin.right),
            bottom: tf::length(props.margin.bottom),
            left: tf::length(props.margin.left),
        },
        padding: tf::Rect {
            top: tf::length(props.padding.top),
            right: tf::length(props.padding.right),
            bottom: tf::length(props.padding.bottom),
            left: tf::length(props.padding.left),
        },
        gap: tf::Size { width: tf::length(props.gap), height: tf::length(props.gap) },
        ..tf::Style::default()
    }
}
