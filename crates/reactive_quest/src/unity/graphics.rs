//! Unity sprite ownership and reusable rounded backgrounds.
use super::*;
use bs_cordl::UnityEngine::{
    ImageConversion, Resources, Sprite, SpriteMeshType, Texture2D, TextureFormat, TextureWrapMode,
    UI::{Image_Type, Mask},
    Vector4,
};
use quest_hook::libil2cpp::Il2CppArray;
use reactive_quest_core::ImageSource;

/// Only textures and sprites created by this mod are destroyed. Never destroy game assets.
#[derive(Default)]
pub(super) struct OwnedSprite {
    sprite: Option<SafePtr<Sprite>>,
    texture: Option<SafePtr<Texture2D>>,
}

impl Drop for OwnedSprite {
    fn drop(&mut self) {
        if let Some(sprite) = self.sprite.take().filter(|s| s.is_awake())
            && let Ok(obj) = sprite.as_gc().cast::<Object>()
        {
            let _ = Object::Destroy_Object1(obj);
        }
        if let Some(tex) = self.texture.take().filter(|s| s.is_awake())
            && let Ok(obj) = tex.as_gc().cast::<Object>()
        {
            let _ = Object::Destroy_Object1(obj);
        }
    }
}

const BORDER: usize = 16;

impl OwnedSprite {
    fn build(&mut self, bytes: Option<&[u8]>) -> Game<Gc<Sprite>> {
        let side = (2 * BORDER + 2) as i32;
        let size = if bytes.is_some() { 2 } else { side };
        let mut tex =
            Texture2D::New_TextureFormat__cordl_bool16(size, size, TextureFormat::RGBA32, false)?;
        if tex.is_null() {
            return Ok(Gc::null());
        }
        self.texture = Some(tex.into_safe_ptr());
        let border = if let Some(data) = bytes {
            if data.is_empty()
                || !ImageConversion::LoadImage_Il2CppArray1(
                    tex,
                    Il2CppArray::new(data.iter().copied()),
                )?
            {
                return Ok(Gc::null());
            }
            0.0
        } else {
            // An antialiased white nine-slice. Only the center stretches.
            let pixels = (0..side * side).map(|i| {
                let distance = |n: i32| (BORDER as f32 - n.min(side - 1 - n) as f32 - 0.5).max(0.0);
                let a = (BORDER as f32 + 0.5 - distance(i % side).hypot(distance(i / side)))
                    .clamp(0.0, 1.0);
                UColor { r: 1.0, g: 1.0, b: 1.0, a }
            });
            tex.SetPixels_Il2CppArray3(Il2CppArray::new(pixels))?;
            tex.Apply__cordl_bool__cordl_bool0(false, true)?;
            BORDER as f32
        };
        tex.set_wrapMode(TextureWrapMode::Clamp)?;
        let rect = bs_cordl::UnityEngine::Rect {
            m_XMin: 0.0,
            m_YMin: 0.0,
            m_Width: tex.get_width()? as f32,
            m_Height: tex.get_height()? as f32,
        };
        let sprite = Sprite::Create_Texture2D_Rect_Vector2_f32_u32_SpriteMeshType_Vector4_4(
            tex,
            rect,
            Vector2 { x: 0.5, y: 0.5 },
            100.0,
            0,
            SpriteMeshType::FullRect,
            Vector4 { x: border, y: border, z: border, w: border },
        )?;
        if !sprite.is_null() {
            self.sprite = Some(sprite.into_safe_ptr());
        }
        Ok(sprite)
    }

    fn rounded(&mut self) -> Game<Gc<Sprite>> {
        if let Some(s) = self.sprite.as_ref().filter(|s| s.is_awake()) {
            return Ok(s.as_gc());
        }
        let mut next = Self::default();
        let sprite = next.build(None)?;
        *self = next;
        Ok(sprite)
    }
}

fn named(name: &str) -> Game<Gc<Sprite>> {
    if name.is_empty() {
        return Ok(Gc::null());
    }
    let ty = bsml::cs_type::<Sprite>();
    let direct = Resources::Load_Type2(Il2CppString::new(name), ty)?;
    if !direct.is_null() {
        return Ok(direct.cast().unwrap_or_else(|_| Gc::null()));
    }
    // Loaded game sprites may live in asset bundles outside Resources.
    let all = Resources::FindObjectsOfTypeAll_Type0(ty)?;
    if !all.is_null() {
        for mut obj in all.as_slice().iter().copied().filter(|s| !s.is_null()) {
            let label = obj.get_name()?;
            if !label.is_null() && label.to_string_lossy() == name {
                return Ok(obj.cast().unwrap_or_else(|_| Gc::null()));
            }
        }
    }
    Ok(Gc::null())
}

pub(super) fn set_source(inner: &mut UnityNodeInner, source: ImageSource) -> Game {
    let Some(graphic) = inner.graphic.as_ref().filter(|g| g.is_awake()) else {
        return Ok(());
    };
    let mut owned = OwnedSprite::default();
    let sprite = match source {
        ImageSource::Bytes(bytes) => owned.build(Some(bytes))?,
        ImageSource::Asset(name) => named(name)?,
        ImageSource::Named(name) => named(&name)?,
    };
    let mut img = graphic.as_gc();
    img.set_sprite(sprite)?;
    // Avoid Unity's solid white placeholder on missing or invalid assets.
    img.set_enabled(!sprite.is_null())?;
    inner.image = owned;
    if sprite.is_null() {
        crate::log::warn!("Image: sprite not found or image decoding failed");
    }
    Ok(())
}

/// Put image content below its parent so a rounded stencil can clip any source,
/// including non-readable game textures, without editing the source.
pub(super) fn image_child(parent: Gc<RectTransform>) -> Game<Gc<ImageView>> {
    let go = GameObject::New_Il2CppString0(Il2CppString::new("RQ_ImageContent"))?;
    let pending = PendingObject(go);
    let mut img = add_component::<ImageView>(go)?;
    let mut rt = img.get_rectTransform()?;
    rt.SetParent__cordl_bool1(parent.cast::<Transform>().unwrap(), false)?;
    rt.set_anchorMin(Vector2 { x: 0.0, y: 0.0 })?;
    rt.set_anchorMax(Vector2 { x: 1.0, y: 1.0 })?;
    rt.set_offsetMin(Vector2 { x: 0.0, y: 0.0 })?;
    rt.set_offsetMax(Vector2 { x: 0.0, y: 0.0 })?;
    pending.commit();
    Ok(img)
}

pub(super) fn set_radius(
    inner: &mut UnityNodeInner,
    shared: &mut OwnedSprite,
    radius: f32,
) -> Game {
    let rounded = radius.is_finite() && radius > 0.0;
    let mut img = if inner.kind == NodeKind::Image {
        if inner.clip.is_none() {
            if !rounded {
                return Ok(());
            }
            let go = inner.game_object.as_gc();
            let mut background = get_or_add_component::<ImageView>(go)?;
            background.set_raycastTarget(false)?;
            let mut mask = get_or_add_component::<Mask>(go)?;
            mask.set_showMaskGraphic(false)?;
            inner.clip = Some((background.into_safe_ptr(), mask.into_safe_ptr()));
        }
        let (bg, mask) = inner.clip.as_ref().unwrap();
        mask.as_gc().set_enabled(rounded)?;
        bg.as_gc().set_enabled(rounded)?;
        bg.as_gc()
    } else if let Some(graphic) = inner.graphic.as_ref().filter(|g| g.is_awake()) {
        graphic.as_gc()
    } else {
        return Ok(());
    };
    if rounded {
        img.set_sprite(shared.rounded()?)?;
        img.set_type(Image_Type::Sliced)?;
        let scale = img.get_pixelsPerUnit()?.max(0.001);
        img.set_pixelsPerUnitMultiplier(BORDER as f32 / (radius * scale))?;
    } else {
        img.set_type(Image_Type::Simple)?;
        img.set_sprite(Gc::null())?;
    }
    Ok(())
}
