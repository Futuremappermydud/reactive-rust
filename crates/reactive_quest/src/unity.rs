//! Unity implementation of `reactive_quest_core::Backend`.

use crate::{
    bsml, input,
    log::error,
    runtime::{Game, RootId},
};
use bs_cordl::{
    HMUI::{CurvedTextMeshPro, ImageView, Touchable},
    TMPro::{FontStyles, TextAlignmentOptions},
    UnityEngine::{
        CanvasGroup, Color as UColor, EventSystems::EventTrigger, GameObject, Object,
        RectTransform, Transform, UI::Button as UButton, Vector2, Vector3,
    },
};
use quest_hook::libil2cpp::{Gc, GcTracked, Il2CppString, RefType, SafePtr};
use reactive_quest_core::{
    Backend, Change, Color, Feedback, FontStyle, NodeKind, Rect, Size, TextSpec,
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_KEY: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UnityNodeKey(pub u64);

fn next_key() -> UnityNodeKey {
    UnityNodeKey(NEXT_KEY.fetch_add(1, Ordering::Relaxed))
}

pub fn add_component<T: RefType>(mut go: Gc<GameObject>) -> Game<Gc<T>> {
    Ok(go.AddComponent_Type0(bsml::cs_type::<T>())?.cast().unwrap())
}

pub fn get_or_add_component<T: RefType>(mut go: Gc<GameObject>) -> Game<Gc<T>> {
    let existing = go.GetComponent_Type1(bsml::cs_type::<T>())?;
    if !existing.is_null() {
        return Ok(existing.cast().unwrap());
    }
    add_component::<T>(go)
}

fn to_ucolor(c: Color) -> UColor {
    UColor { r: c.r, g: c.g, b: c.b, a: c.a }
}

fn to_font_style(style: FontStyle) -> FontStyles {
    match style {
        FontStyle::Normal => FontStyles::Normal,
        FontStyle::Bold => FontStyles::Bold,
        FontStyle::Italic => FontStyles::Italic,
        // `bs_cordl`'s `FontStyles` is a Rust enum without a combined BoldItalic variant.
        FontStyle::BoldItalic => FontStyles::Bold,
    }
}

fn default_button_colors(kind: NodeKind) -> (Color, Color, Color) {
    match kind {
        NodeKind::PrimaryButton => (
            Color::rgba(0.13, 0.52, 0.96, 1.0),
            Color::rgba(0.26, 0.63, 1.0, 1.0),
            Color::rgba(0.08, 0.38, 0.78, 1.0),
        ),
        _ => (
            Color::rgba(0.18, 0.21, 0.28, 0.94),
            Color::rgba(0.28, 0.34, 0.45, 0.98),
            Color::rgba(0.12, 0.14, 0.20, 0.98),
        ),
    }
}

pub struct UnityNodeInner {
    pub kind: NodeKind,
    pub game_object: SafePtr<GameObject>,
    pub rect: SafePtr<RectTransform>,
    pub graphic: Option<SafePtr<ImageView>>,
    pub text: Option<SafePtr<CurvedTextMeshPro>>,
    pub trigger_ptr: Option<usize>,
    pub button_ptr: Option<usize>,
    pub trigger: Option<SafePtr<EventTrigger>>,
    pub touchable: Option<SafePtr<Touchable>>,
    pub canvas_group: Option<SafePtr<CanvasGroup>>,
    pub base_color: Option<Color>,
    pub hovered: bool,
    pub pressed: bool,
}

#[derive(Clone)]
pub struct UnityNode {
    pub key: UnityNodeKey,
    pub inner: Rc<RefCell<UnityNodeInner>>,
}

impl UnityNode {
    pub fn from_root(game_object: SafePtr<GameObject>, rect: SafePtr<RectTransform>) -> Self {
        UnityNode {
            key: next_key(),
            inner: Rc::new(RefCell::new(UnityNodeInner {
                kind: NodeKind::Container,
                game_object,
                rect,
                graphic: None,
                text: None,
                trigger_ptr: None,
                button_ptr: None,
                trigger: None,
                touchable: None,
                canvas_group: None,
                base_color: None,
                hovered: false,
                pressed: false,
            })),
        }
    }

    pub fn is_alive(&self) -> bool {
        self.inner.borrow().game_object.is_awake()
    }

    pub fn set_visual_state(&self, hovered: bool, pressed: bool) {
        let mut inner = self.inner.borrow_mut();
        inner.hovered = hovered;
        inner.pressed = pressed;
        if !matches!(inner.kind, NodeKind::Button | NodeKind::PrimaryButton) {
            return;
        }
        let Some(graphic) = inner.graphic.as_ref().filter(|g| g.is_awake()) else { return };
        let (idle, hover, press) = default_button_colors(inner.kind);
        let idle = inner.base_color.unwrap_or(idle);
        let color = if pressed {
            press
        } else if hovered {
            hover
        } else {
            idle
        };
        let _ = graphic.as_gc().set_color(to_ucolor(color));
    }
}

pub struct UnityBackend {
    root_id: RootId,
    root_transform: SafePtr<Transform>,
    measurer: Option<SafePtr<CurvedTextMeshPro>>,
    measurer_go: Option<SafePtr<GameObject>>,
}

impl UnityBackend {
    pub fn new(root_id: RootId, root_transform: SafePtr<Transform>) -> Self {
        UnityBackend { root_id, root_transform, measurer: None, measurer_go: None }
    }

    fn ensure_measurer(&mut self) -> Game<Gc<CurvedTextMeshPro>> {
        if let Some(m) = self.measurer.as_ref().filter(|m| m.is_awake()) {
            return Ok(m.as_gc());
        }
        if !self.root_transform.is_awake() {
            return Ok(Gc::null());
        }
        let mut go = GameObject::New_Il2CppString0(Il2CppString::new("RQ_Measurer"))?;
        go.SetActive(false)?;
        let mut tmp = add_component::<CurvedTextMeshPro>(go)?;
        tmp.set_font(bsml::font())?;
        tmp.set_fontSharedMaterial(bsml::font_material())?;
        tmp.set_raycastTarget(false)?;
        let mut rt = tmp.get_rectTransform()?;
        rt.SetParent__cordl_bool1(self.root_transform.as_gc(), false)?;
        rt.set_localScale(Vector3 { x: 0.0, y: 0.0, z: 0.0 })?;
        go.SetActive(true)?;
        self.measurer = Some(tmp.into_safe_ptr());
        self.measurer_go = Some(go.into_safe_ptr());
        Ok(tmp)
    }

    fn create_inner(
        &mut self,
        kind: NodeKind,
        parent: &UnityNode,
        index: usize,
    ) -> Game<UnityNode> {
        let key = next_key();
        let name = match kind {
            NodeKind::Container => "RQ_Container",
            NodeKind::Panel => "RQ_Panel",
            NodeKind::Label => "RQ_Label",
            NodeKind::Image => "RQ_Image",
            NodeKind::Button => "RQ_Button",
            NodeKind::PrimaryButton => "RQ_PrimaryButton",
        };
        let mut go = GameObject::New_Il2CppString0(Il2CppString::new(name))?;
        let starts_inactive = matches!(kind, NodeKind::Label);
        if starts_inactive {
            go.SetActive(false)?;
        }

        let mut rect = match kind {
            NodeKind::Container => add_component::<RectTransform>(go)?,
            NodeKind::Panel | NodeKind::Image | NodeKind::Button | NodeKind::PrimaryButton => {
                // Adding ImageView automatically adds RectTransform.
                add_component::<RectTransform>(go)?
            }
            NodeKind::Label => add_component::<RectTransform>(go)?,
        };

        let parent_rect = parent.inner.borrow().rect.clone();
        if parent_rect.is_awake() {
            let parent_tf: Gc<Transform> =
                parent_rect.as_gc().cast().expect("RectTransform is a Transform");
            rect.SetParent__cordl_bool1(parent_tf, false)?;
            rect.SetSiblingIndex(index as i32)?;
        }
        // Top-left anchor & pivot: maps Taffy (x, y, w, h) directly via (x, -y) and (w, h).
        rect.set_anchorMin(Vector2 { x: 0.0, y: 1.0 })?;
        rect.set_anchorMax(Vector2 { x: 0.0, y: 1.0 })?;
        rect.set_pivot(Vector2 { x: 0.0, y: 1.0 })?;
        rect.set_sizeDelta(Vector2 { x: 0.0, y: 0.0 })?;
        rect.set_anchoredPosition(Vector2 { x: 0.0, y: 0.0 })?;

        let mut graphic = None;
        let mut text = None;
        let mut trigger = None;
        let mut trigger_ptr = None;
        let mut button_ptr = None;

        match kind {
            NodeKind::Container => {}
            NodeKind::Panel | NodeKind::Image => {
                let mut img = add_component::<ImageView>(go)?;
                img.set_material(bsml::no_glow_material())?;
                img.set_raycastTarget(false)?;
                graphic = Some(img.into_safe_ptr());
            }
            NodeKind::Label => {
                let mut tmp = add_component::<CurvedTextMeshPro>(go)?;
                tmp.set_font(bsml::font())?;
                tmp.set_fontSharedMaterial(bsml::font_material())?;
                tmp.set_fontSize(4.0)?;
                tmp.set_alignment(TextAlignmentOptions::Center)?;
                tmp.set_raycastTarget(false)?;
                go.SetActive(true)?;
                text = Some(tmp.into_safe_ptr());
            }
            NodeKind::Button | NodeKind::PrimaryButton => {
                let mut img = add_component::<ImageView>(go)?;
                img.set_material(bsml::no_glow_material())?;
                let (idle, _, _) = default_button_colors(kind);
                img.set_color(to_ucolor(idle))?;
                img.set_raycastTarget(true)?;
                graphic = Some(img.into_safe_ptr());

                let mut btn = add_component::<UButton>(go)?;
                btn.set_interactable(true)?;
                let b_ptr = btn.get_pointer() as usize;
                input::register_button(b_ptr, self.root_id, key);
                button_ptr = Some(b_ptr);

                let trig = add_component::<EventTrigger>(go)?;
                let t_ptr = trig.get_pointer() as usize;
                input::register_trigger(t_ptr, self.root_id, key, true);
                trigger_ptr = Some(t_ptr);
                trigger = Some(trig.into_safe_ptr());

                // Child label centered inside the button.
                let mut label_go = GameObject::New_Il2CppString0(Il2CppString::new("RQ_BtnLabel"))?;
                label_go.SetActive(false)?;
                let mut tmp = add_component::<CurvedTextMeshPro>(label_go)?;
                tmp.set_font(bsml::font())?;
                tmp.set_fontSharedMaterial(bsml::font_material())?;
                tmp.set_fontSize(4.0)?;
                tmp.set_alignment(TextAlignmentOptions::Center)?;
                tmp.set_raycastTarget(false)?;
                let mut lrt = tmp.get_rectTransform()?;
                let btn_tf: Gc<Transform> = rect.cast().expect("RectTransform is a Transform");
                lrt.SetParent__cordl_bool1(btn_tf, false)?;
                lrt.set_anchorMin(Vector2 { x: 0.0, y: 0.0 })?;
                lrt.set_anchorMax(Vector2 { x: 1.0, y: 1.0 })?;
                lrt.set_offsetMin(Vector2 { x: 0.0, y: 0.0 })?;
                lrt.set_offsetMax(Vector2 { x: 0.0, y: 0.0 })?;
                label_go.SetActive(true)?;
                text = Some(tmp.into_safe_ptr());
            }
        }

        Ok(UnityNode {
            key,
            inner: Rc::new(RefCell::new(UnityNodeInner {
                kind,
                game_object: go.into_safe_ptr(),
                rect: rect.into_safe_ptr(),
                graphic,
                text,
                trigger_ptr,
                button_ptr,
                trigger,
                touchable: None,
                canvas_group: None,
                base_color: None,
                hovered: false,
                pressed: false,
            })),
        })
    }

    fn set_inner(&mut self, node: &UnityNode, change: Change) -> Game {
        let mut inner = node.inner.borrow_mut();
        if !inner.game_object.is_awake() {
            return Ok(());
        }
        match change {
            Change::Text(s) => {
                if let Some(tmp) = inner.text.as_ref().filter(|t| t.is_awake()) {
                    tmp.as_gc().set_text(Il2CppString::new(&s))?;
                }
            }
            Change::FontSize(sz) => {
                if let Some(tmp) = inner.text.as_ref().filter(|t| t.is_awake()) {
                    tmp.as_gc().set_fontSize(sz)?;
                }
            }
            Change::FontStyle(st) => {
                if let Some(tmp) = inner.text.as_ref().filter(|t| t.is_awake()) {
                    tmp.as_gc().set_fontStyle(to_font_style(st))?;
                }
            }
            Change::Color(c) => {
                inner.base_color = Some(c);
                match inner.kind {
                    NodeKind::Label => {
                        if let Some(tmp) = inner.text.as_ref().filter(|t| t.is_awake()) {
                            tmp.as_gc().set_color(to_ucolor(c))?;
                        }
                    }
                    _ => {
                        if let Some(img) = inner.graphic.as_ref().filter(|g| g.is_awake()) {
                            img.as_gc().set_color(to_ucolor(c))?;
                        }
                    }
                }
            }
            Change::Visible(v) => {
                inner.game_object.as_gc().SetActive(v)?;
                if !v && let Some(ptr) = inner.trigger_ptr {
                    input::clear_if_active(ptr);
                }
            }
            Change::Alpha(a) => {
                if inner.canvas_group.is_none() {
                    let cg = add_component::<CanvasGroup>(inner.game_object.as_gc())?;
                    inner.canvas_group = Some(cg.into_safe_ptr());
                }
                if let Some(cg) = inner.canvas_group.as_ref().filter(|c| c.is_awake()) {
                    cg.as_gc().set_alpha(a)?;
                }
            }
            Change::Scale(s) => {
                if inner.rect.is_awake() {
                    inner.rect.as_gc().set_localScale(Vector3 { x: s, y: s, z: 1.0 })?;
                }
            }
            Change::Interactive(interactive) => {
                if interactive && inner.trigger.is_none() {
                    let go = inner.game_object.as_gc();
                    if let Some(img) = inner.graphic.as_ref().filter(|g| g.is_awake()) {
                        img.as_gc().set_raycastTarget(true)?;
                    } else if inner.touchable.is_none() {
                        let touch = add_component::<Touchable>(go)?;
                        inner.touchable = Some(touch.into_safe_ptr());
                    }
                    let trig = add_component::<EventTrigger>(go)?;
                    let t_ptr = trig.get_pointer() as usize;
                    let is_btn = matches!(inner.kind, NodeKind::Button | NodeKind::PrimaryButton);
                    input::register_trigger(t_ptr, self.root_id, node.key, is_btn);
                    inner.trigger_ptr = Some(t_ptr);
                    inner.trigger = Some(trig.into_safe_ptr());
                }
            }
            Change::Radius(_) | Change::Image(_) | Change::Tooltip(_) => {
                // Rounded sprites, asset decoding, and tooltips arrive in Milestones 6–7.
            }
        }
        Ok(())
    }
}

impl Drop for UnityBackend {
    fn drop(&mut self) {
        if let Some(go) = self.measurer_go.take().filter(|g| g.is_awake())
            && let Ok(obj) = go.as_gc().cast::<Object>()
        {
            let _ = Object::Destroy_Object1(obj);
        }
    }
}

impl Backend for UnityBackend {
    type Node = UnityNode;

    fn create(&mut self, kind: NodeKind, parent: &Self::Node, index: usize) -> Self::Node {
        match self.create_inner(kind, parent, index) {
            Ok(node) => node,
            Err(e) => {
                error!("UnityBackend::create({kind:?}) failed: {e:?}");
                parent.clone()
            }
        }
    }

    fn move_to(&mut self, node: &Self::Node, index: usize) {
        let inner = node.inner.borrow();
        if inner.rect.is_awake()
            && let Err(e) = inner.rect.as_gc().SetSiblingIndex(index as i32)
        {
            error!("UnityBackend::move_to failed: {e:?}");
        }
    }

    fn destroy(&mut self, node: &Self::Node) {
        let mut inner = node.inner.borrow_mut();
        if let Some(ptr) = inner.trigger_ptr.take() {
            input::unregister_trigger(ptr);
        }
        if let Some(ptr) = inner.button_ptr.take() {
            input::unregister_button(ptr);
        }
        if inner.game_object.is_awake()
            && let Ok(obj) = inner.game_object.as_gc().cast::<Object>()
            && let Err(e) = Object::Destroy_Object1(obj)
        {
            error!("UnityBackend::destroy failed: {e:?}");
        }
    }

    fn is_alive(&self, node: &Self::Node) -> bool {
        node.is_alive()
    }

    fn set(&mut self, node: &Self::Node, change: Change) {
        if let Err(e) = self.set_inner(node, change) {
            error!("UnityBackend::set failed: {e:?}");
        }
    }

    fn place(&mut self, node: &Self::Node, rect: Rect) {
        let inner = node.inner.borrow();
        if !inner.rect.is_awake() {
            return;
        }
        let mut rt = inner.rect.as_gc();
        if let Err(e) = rt.set_sizeDelta(Vector2 { x: rect.width, y: rect.height }) {
            error!("UnityBackend::place sizeDelta failed: {e:?}");
            return;
        }
        if let Err(e) = rt.set_anchoredPosition(Vector2 { x: rect.x, y: -rect.y }) {
            error!("UnityBackend::place anchoredPosition failed: {e:?}");
        }
    }

    fn measure_text(&mut self, text: &TextSpec, max_width: Option<f32>) -> Size {
        let fallback = || {
            let w = text.text.chars().count() as f32 * text.font_size * 0.6;
            Size::new(w, text.font_size * 1.2)
        };
        let Ok(mut tmp) = self.ensure_measurer() else {
            return fallback();
        };
        if tmp.is_null() {
            return fallback();
        }
        let res = (|| -> Game<Size> {
            tmp.set_fontSize(text.font_size)?;
            tmp.set_fontStyle(to_font_style(text.style))?;
            let il_text = Il2CppString::new(&text.text);
            let measured = match max_width {
                Some(w) if w.is_finite() => {
                    tmp.GetPreferredValues_Il2CppString_f32_f32_3(il_text, w, 0.0)?
                }
                _ => tmp.GetPreferredValues_Il2CppString2(il_text)?,
            };
            let pad_w = if max_width.is_none() { 0.1 } else { 0.0 };
            Ok(Size::new((measured.x + pad_w).max(0.0), measured.y.max(0.0)))
        })();
        res.unwrap_or_else(|e| {
            error!("UnityBackend::measure_text failed: {e:?}");
            fallback()
        })
    }

    fn feedback(&mut self, _kind: Feedback) {
        // Tactile/audio click feedback arrives in Milestone 7.
    }

    fn raw_handle(&self, node: &Self::Node) -> Option<Box<dyn std::any::Any>> {
        let inner = node.inner.borrow();
        inner.rect.is_awake().then(|| Box::new(inner.rect.as_gc()) as Box<dyn std::any::Any>)
    }
}
