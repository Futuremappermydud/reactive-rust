//! Views, children, mounting, and reactive control flow (`if`, `if let`, `match`, `for`).

use crate::{
    Scope,
    backend::{NodeId, SharedHost},
    effect, on_cleanup,
};
use std::{cell::RefCell, rc::Rc};

/// Tracks the flat backend child positions of logical child slots (including dynamic `if`/`for`
/// ranges) inside one parent node.
#[derive(Clone)]
pub struct SlotList {
    inner: Rc<RefCell<Vec<SlotEntry>>>,
}

enum SlotEntry {
    Node(NodeId),
    Group(SlotList),
}

impl SlotList {
    pub fn new() -> Self {
        SlotList { inner: Rc::new(RefCell::new(Vec::new())) }
    }

    /// Total number of mounted backend nodes inside this slot list.
    pub fn count(&self) -> usize {
        self.inner
            .borrow()
            .iter()
            .map(|e| match e {
                SlotEntry::Node(_) => 1,
                SlotEntry::Group(g) => g.count(),
            })
            .sum()
    }

    /// Appends a single mounted node and returns its local offset within this list.
    pub fn push_node(&self, id: NodeId) -> usize {
        let offset = self.count();
        self.inner.borrow_mut().push(SlotEntry::Node(id));
        offset
    }

    /// Removes a single mounted node from this list (when its cleanup runs).
    pub fn remove_node(&self, id: NodeId) {
        let mut inner = self.inner.borrow_mut();
        if let Some(pos) = inner.iter().position(|e| matches!(e, SlotEntry::Node(n) if *n == id)) {
            inner.remove(pos);
        }
    }

    /// Appends a nested child group (for `if`, `match`, or `for`) and returns the group's `SlotList`.
    pub fn push_group(&self) -> (usize, SlotList) {
        let mut inner = self.inner.borrow_mut();
        let idx = inner.len();
        let group = SlotList::new();
        inner.push(SlotEntry::Group(group.clone()));
        (idx, group)
    }

    /// Flat count of nodes in all entries strictly before `entry_index`.
    pub fn offset_before(&self, entry_index: usize) -> usize {
        self.inner
            .borrow()
            .iter()
            .take(entry_index)
            .map(|e| match e {
                SlotEntry::Node(_) => 1,
                SlotEntry::Group(g) => g.count(),
            })
            .sum()
    }

    /// Collects all mounted backend nodes in this list in order.
    pub fn collect_nodes(&self, out: &mut Vec<NodeId>) {
        for e in self.inner.borrow().iter() {
            match e {
                SlotEntry::Node(id) => out.push(*id),
                SlotEntry::Group(g) => g.collect_nodes(out),
            }
        }
    }

    /// Replaces the group order in `self` (used by `for` when reordering rows).
    pub fn set_groups(&self, groups: Vec<SlotList>) {
        let mut inner = self.inner.borrow_mut();
        *inner = groups.into_iter().map(SlotEntry::Group).collect();
    }
}

impl Default for SlotList {
    fn default() -> Self {
        Self::new()
    }
}

/// Mounting target: a parent backend node and a chain of slot lists to compute exact flat indices.
#[derive(Clone)]
pub struct MountCtx {
    pub host: SharedHost,
    pub parent: NodeId,
    /// Chain from the parent's top-level `SlotList` down to the current group, paired with the
    /// child group itself. Its index can change when a keyed row moves.
    ancestors: Vec<(SlotList, SlotList)>,
    pub slots: SlotList,
}

impl MountCtx {
    pub fn root(host: SharedHost) -> Self {
        let parent = host.borrow().root();
        MountCtx { host, parent, ancestors: Vec::new(), slots: SlotList::new() }
    }

    /// Creates a child context for mounting children inside a newly created container node `node`.
    pub fn child_of(&self, node: NodeId) -> Self {
        MountCtx {
            host: self.host.clone(),
            parent: node,
            ancestors: Vec::new(),
            slots: SlotList::new(),
        }
    }

    /// Creates a nested slot group inside the same parent node (for `if`, `match`, `for`, or
    /// fragments).
    pub fn subgroup(&self) -> Self {
        let (index, group) = self.slots.push_group();
        self.at_group(index, group)
    }

    /// Creates a context targeting an existing `group` placed at `idx` inside `self.slots`.
    pub fn at_group(&self, _idx: usize, group: SlotList) -> Self {
        let mut ancestors = self.ancestors.clone();
        ancestors.push((self.slots.clone(), group.clone()));
        MountCtx { host: self.host.clone(), parent: self.parent, ancestors, slots: group }
    }

    /// Flat backend index for appending a new node at the end of `self.slots`.
    pub fn next_index(&self) -> usize {
        self.base_offset() + self.slots.count()
    }

    /// Flat backend index of the start of `self.slots`.
    pub fn base_offset(&self) -> usize {
        self.ancestors
            .iter()
            .map(|(list, group)| {
                let same_group = |entry: &SlotEntry| {
                    matches!(entry, SlotEntry::Group(g) if Rc::ptr_eq(&g.inner, &group.inner))
                };
                let index = list.inner.borrow().iter().position(same_group)
                    .expect("mounted group belongs to its parent");
                list.offset_before(index)
            })
            .sum()
    }

    /// Creates a backend node, registers it in `self.slots`, and registers a cleanup that
    /// destroys it when the current scope ends.
    pub fn create_node(&self, kind: crate::backend::NodeKind) -> NodeId {
        let index = self.next_index();
        let id = self.host.borrow_mut().create(kind, self.parent, index);
        self.slots.push_node(id);
        let host = self.host.clone();
        let slots = self.slots.clone();
        on_cleanup(move || {
            slots.remove_node(id);
            host.borrow_mut().destroy(id);
        });
        id
    }

    /// Creates an overlay that covers the whole root, however deep this context is. Like
    /// [`create_node`](Self::create_node), it's destroyed when the current scope ends.
    pub fn create_overlay(&self) -> NodeId {
        let id = self.host.borrow_mut().create_overlay();
        let host = self.host.clone();
        on_cleanup(move || host.borrow_mut().destroy(id));
        id
    }

    /// Returns the backend-specific raw handle for `node`, if any.
    pub fn raw_handle(&self, node: NodeId) -> Option<Box<dyn std::any::Any>> {
        self.host.borrow().raw_handle(node)
    }
}

/// Mounts a `#[component]` inside a child scope wrapped in `catch_unwind`.
///
/// If the component body or mount panics, any partial nodes and effects it created are disposed,
/// the panic is recorded into the runtime's next [`FrameReport`](crate::FrameReport), and a
/// compact error card is mounted in its place so the rest of the UI keeps working.
#[track_caller]
pub fn mount_component(
    name: &'static str,
    common: crate::elements::CommonProps,
    build: impl FnOnce() -> AnyView,
    ctx: &MountCtx,
) {
    let made_at = std::panic::Location::caller();
    let group = ctx.subgroup();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Scope::new(|| {
            let view = crate::runtime::in_component_body(name, build);
            crate::elements::apply_common_to_view(common, view).mount(&group);
        })
    }));
    if let Err(panic) = result {
        let msg = crate::runtime::rt().record_component_panic(name, made_at, panic);
        mount_error_card(name, &msg, &group);
    }
}

fn mount_error_card(name: &'static str, msg: &str, ctx: &MountCtx) {
    use crate::{
        elements::{Label, Panel},
        types::{Color, Edges},
    };
    let card_text = format!("{name} error: {msg}");
    Panel::new()
        .color(Color::rgba(0.45, 0.08, 0.08, 0.95))
        .padding(Edges::all(2.0))
        .children(Children::new(vec![
            Label::new(card_text)
                .color(Color::rgba(1.0, 0.85, 0.85, 1.0))
                .font_size(3.5)
                .into_any(),
        ]))
        .mount(ctx);
}

/// Anything that can be mounted into a UI tree.
pub trait View: 'static {
    fn mount(self, ctx: &MountCtx);

    fn into_any(self) -> AnyView
    where
        Self: Sized,
    {
        AnyView(Box::new(move |ctx| self.mount(ctx)))
    }
}

/// Type-erased view, keeping Rust's types, build times, and error messages small.
pub struct AnyView(Box<dyn FnOnce(&MountCtx)>);

impl View for AnyView {
    fn mount(self, ctx: &MountCtx) {
        (self.0)(ctx);
    }

    fn into_any(self) -> AnyView {
        self
    }
}

impl View for () {
    fn mount(self, _ctx: &MountCtx) {}
}

impl View for &'static str {
    fn mount(self, ctx: &MountCtx) {
        crate::elements::Label::new(self).mount(ctx);
    }
}

impl View for String {
    fn mount(self, ctx: &MountCtx) {
        crate::elements::Label::new(self).mount(ctx);
    }
}

/// A list of child views, passed to containers and to components with a `children: Children` prop.
#[derive(Default)]
pub struct Children(pub Vec<AnyView>);

impl Children {
    pub fn new(views: Vec<AnyView>) -> Self {
        Children(views)
    }

    pub fn empty() -> Self {
        Children(Vec::new())
    }

    pub fn push(&mut self, view: impl View) {
        self.0.push(view.into_any());
    }
}

impl View for Children {
    fn mount(self, ctx: &MountCtx) {
        for view in self.0 {
            view.mount(ctx);
        }
    }
}

impl From<Vec<AnyView>> for Children {
    fn from(views: Vec<AnyView>) -> Self {
        Children(views)
    }
}

/// Collects heterogeneous `impl View` items into [`Children`] (for builder style without `ui!`).
#[macro_export]
macro_rules! views {
    ($($item:expr),* $(,)?) => {{
        let mut _children = $crate::Children::empty();
        $(_children.push($item);)*
        _children
    }};
}

/// Builds a reactive `if / else if / else` view: rebuilds only when the active branch index
/// changes.
pub fn dynamic_branch(
    pick: impl Fn() -> usize + 'static,
    build: impl Fn(usize) -> AnyView + 'static,
) -> AnyView {
    AnyView(Box::new(move |ctx| {
        let group = ctx.subgroup();
        // Child branch scopes live in `holder` (owned by the enclosing scope, not by the effect),
        // so re-evaluating `pick` never disposes a branch that stayed active.
        let (holder, ()) = Scope::new(|| ());
        let active: Rc<RefCell<Option<(usize, Scope)>>> = Rc::new(RefCell::new(None));
        effect(move || {
            let next = pick();
            let same = active.borrow().as_ref().is_some_and(|(idx, _)| *idx == next);
            if same {
                return;
            }
            if let Some((_, old)) = active.borrow_mut().take() {
                old.dispose();
                group.slots.inner.borrow_mut().clear();
            }
            let (scope, ()) = holder.run(|| Scope::new(|| build(next).mount(&group)));
            *active.borrow_mut() = Some((next, scope));
        });
    }))
}

/// Builds a reactive view for `if let` or `match` when the discriminant/value is `Clone + PartialEq`,
/// skipping rebuilds when equal.
pub fn dynamic_value<T, V>(
    eval: impl Fn() -> T + 'static,
    render: impl Fn(T) -> V + 'static,
) -> AnyView
where
    T: Clone + PartialEq + 'static,
    V: View,
{
    AnyView(Box::new(move |ctx| {
        let group = ctx.subgroup();
        let (holder, ()) = Scope::new(|| ());
        let active: Rc<RefCell<Option<(T, Scope)>>> = Rc::new(RefCell::new(None));
        effect(move || {
            let next = eval();
            let same = active.borrow().as_ref().is_some_and(|(prev, _)| *prev == next);
            if same {
                return;
            }
            if let Some((_, old)) = active.borrow_mut().take() {
                old.dispose();
                group.slots.inner.borrow_mut().clear();
            }
            let cloned = next.clone();
            let (scope, ()) = holder.run(|| Scope::new(|| render(cloned).mount(&group)));
            *active.borrow_mut() = Some((next, scope));
        });
    }))
}

/// Builds a reactive view that rebuilds whenever its reactive dependencies change (used for
/// `match` / `if let` when the matched value doesn't implement `PartialEq + Clone`).
pub fn dynamic_view<V: View>(render: impl Fn() -> V + 'static) -> AnyView {
    AnyView(Box::new(move |ctx| {
        let group = ctx.subgroup();
        // The effect owns each render and cleans it up before the next run.
        // Calling render through Scope::run would suppress dependency tracking.
        effect(move || {
            group.slots.inner.borrow_mut().clear();
            render().mount(&group);
        });
    }))
}

/// Builds a reactive `for` loop that matches old rows to new items by `PartialEq`: matched rows
/// are moved without rebuilding, new items get a fresh scope, and removed items are disposed.
pub fn dynamic_for<T, I, V>(
    items: impl Fn() -> I + 'static,
    render: impl Fn(T) -> V + 'static,
) -> AnyView
where
    T: Clone + PartialEq + 'static,
    I: IntoIterator<Item = T>,
    V: View,
{
    struct Row<T> {
        item: T,
        scope: Scope,
        slots: SlotList,
    }

    AnyView(Box::new(move |ctx| {
        let container = ctx.subgroup();
        let (holder, ()) = Scope::new(|| ());
        let rows: Rc<RefCell<Vec<Row<T>>>> = Rc::new(RefCell::new(Vec::new()));
        effect(move || {
            let new_items: Vec<T> = items().into_iter().collect();
            let mut old_rows: Vec<Option<Row<T>>> = rows.borrow_mut().drain(..).map(Some).collect();

            // Match each new item to the first unused equal old row.
            enum Plan<T> {
                Reuse(Row<T>),
                Create(T),
            }
            let mut plan = Vec::with_capacity(new_items.len());
            for item in new_items {
                if let Some(slot) =
                    old_rows.iter_mut().find(|r| r.as_ref().is_some_and(|row| row.item == item))
                {
                    plan.push(Plan::Reuse(slot.take().unwrap()));
                } else {
                    plan.push(Plan::Create(item));
                }
            }

            // Dispose leftover old rows before placing/moving surviving and new rows.
            for row in old_rows.into_iter().flatten() {
                row.scope.dispose();
            }

            // Prepare the slot lists in the new order so `at_group` computes exact indices.
            let mut new_slot_lists = Vec::with_capacity(plan.len());
            for entry in &plan {
                match entry {
                    Plan::Reuse(row) => new_slot_lists.push(row.slots.clone()),
                    Plan::Create(_) => new_slot_lists.push(SlotList::new()),
                }
            }
            container.slots.set_groups(new_slot_lists.clone());

            // Walk in order: move reused rows to their target flat indices and mount new rows.
            let mut flat_cursor = container.base_offset();
            let mut final_rows = Vec::with_capacity(plan.len());
            let mut nodes_buf = Vec::new();
            for (idx, (entry, row_slots)) in plan.into_iter().zip(new_slot_lists).enumerate() {
                match entry {
                    Plan::Reuse(row) => {
                        nodes_buf.clear();
                        row.slots.collect_nodes(&mut nodes_buf);
                        {
                            let mut host = container.host.borrow_mut();
                            for &node in &nodes_buf {
                                host.move_to(node, container.parent, flat_cursor);
                                flat_cursor += 1;
                            }
                        }
                        final_rows.push(row);
                    }
                    Plan::Create(item) => {
                        let row_ctx = container.at_group(idx, row_slots.clone());
                        let cloned = item.clone();
                        let (scope, ()) = holder.run(|| {
                            Scope::new(|| {
                                // A broken row must not unwind the entire reconciliation and
                                // strand previously mounted rows outside the next diff.
                                mount_component(
                                    "List item",
                                    Default::default(),
                                    || render(cloned).into_any(),
                                    &row_ctx,
                                );
                            })
                        });
                        flat_cursor += row_slots.count();
                        final_rows.push(Row { item, scope, slots: row_slots });
                    }
                }
            }
            *rows.borrow_mut() = final_rows;
        });
    }))
}
