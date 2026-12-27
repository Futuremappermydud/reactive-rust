//! BSML's C++ functions, called directly from Rust via `raw-dylib` (section 5.8 of the design).

use crate::runtime::{Game, guard};
use bs_cordl::{
    HMUI::{FlowCoordinator, ViewController},
    System,
    TMPro::TMP_FontAsset,
    UnityEngine::Material,
};
use quest_hook::libil2cpp::{Gc, Type};
use std::{
    ffi::c_void,
    mem::{ManuallyDrop, offset_of},
    ptr,
    rc::Rc,
};

#[repr(C)]
struct Str {
    ptr: *const u8,
    len: usize,
}

impl Str {
    fn new(s: &str) -> Self {
        Str { ptr: s.as_ptr(), len: s.len() }
    }
}

/// libc++ backing object for `std::function<void()>`. Method order is fixed by libc++.
#[repr(C)]
struct Object {
    methods: &'static Methods,
    callback: ManuallyDrop<Rc<dyn Fn()>>,
}

#[repr(C)]
struct Table {
    offset_to_top: isize,
    type_info: *const c_void,
    methods: Methods,
}

#[repr(C)]
struct Methods {
    drop: unsafe extern "C" fn(*mut Object),
    drop_and_free: unsafe extern "C" fn(*mut Object),
    copy: unsafe extern "C" fn(*const Object) -> *mut Object,
    copy_to: unsafe extern "C" fn(*const Object, *mut Object),
    destroy: unsafe extern "C" fn(*mut Object),
    destroy_and_free: unsafe extern "C" fn(*mut Object),
    call: unsafe extern "C" fn(*mut Object),
    target: unsafe extern "C" fn(*const Object, *const c_void) -> *const c_void,
    target_type: unsafe extern "C" fn(*const Object) -> *const c_void,
}

unsafe impl Sync for Table {}

static TABLE: Table = Table {
    offset_to_top: 0,
    type_info: ptr::null(),
    methods: Methods {
        drop: end,
        drop_and_free: end_and_free,
        copy,
        copy_to,
        destroy: end,
        destroy_and_free: end_and_free,
        call,
        target,
        target_type,
    },
};

unsafe extern "C" fn end(o: *mut Object) {
    unsafe { ManuallyDrop::drop(&mut (*o).callback) }
}
unsafe extern "C" fn end_and_free(o: *mut Object) {
    unsafe {
        end(o);
        drop(Box::from_raw(o))
    }
}
unsafe extern "C" fn copy(o: *const Object) -> *mut Object {
    unsafe { Object::boxed((*(*o).callback).clone()) }
}
unsafe extern "C" fn copy_to(o: *const Object, to: *mut Object) {
    unsafe { to.write(Object { methods: (*o).methods, callback: (*o).callback.clone() }) }
}
unsafe extern "C" fn call(o: *mut Object) {
    unsafe { ((*o).callback)() }
}
unsafe extern "C" fn target(_: *const Object, _: *const c_void) -> *const c_void {
    ptr::null()
}
unsafe extern "C" fn target_type(_: *const Object) -> *const c_void {
    ptr::null()
}

impl Object {
    fn boxed(f: Rc<dyn Fn()>) -> *mut Object {
        Box::into_raw(Box::new(Object { methods: &TABLE.methods, callback: ManuallyDrop::new(f) }))
    }
}

/// `std::function<void()>` as the Android NDK libc++ lays it out (48 bytes, pointer at offset 32).
#[repr(C, align(16))]
struct Function {
    inline: [usize; 4],
    object: *mut Object,
}

const _: () = assert!(size_of::<Function>() == 48 && offset_of!(Function, object) == 32);

impl Function {
    fn new(f: Rc<dyn Fn()>) -> Self {
        Function { inline: [0; 4], object: Object::boxed(f) }
    }
}

impl Drop for Function {
    fn drop(&mut self) {
        let Some(object) = ptr::NonNull::new(self.object) else { return };
        let inside = ptr::eq(self.object.cast(), &self.inline);
        unsafe {
            let m = *object.cast::<&Methods>().as_ptr();
            if inside { (m.destroy)(self.object) } else { (m.destroy_and_free)(self.object) }
        }
    }
}

#[link(name = "libbsml.so", kind = "raw-dylib", modifiers = "+verbatim")]
unsafe extern "C-unwind" {
    #[link_name = "_ZN4BSML8Register18RegisterMenuButtonENSt6__ndk117basic_string_viewIcNS1_11char_traitsIcEEEES5_NS1_8functionIFvvEEE"]
    fn register_menu_button(text: Str, hint: Str, on_click: *mut c_void) -> *mut c_void;
    #[link_name = "_ZN4BSML7Helpers20CreateViewControllerEPN6System4TypeE"]
    fn create_view_controller(ty: Gc<System::Type>) -> Gc<ViewController>;
    #[link_name = "_ZN4BSML7Helpers22GetMainFlowCoordinatorEv"]
    fn get_main_flow_coordinator() -> Gc<FlowCoordinator>;
    #[link_name = "_ZN4BSML7Helpers15GetMainTextFontEv"]
    fn get_main_text_font() -> Gc<TMP_FontAsset>;
    #[link_name = "_ZN4BSML7Helpers21GetMainUIFontMaterialEv"]
    fn get_main_ui_font_material() -> Gc<Material>;
    #[link_name = "_ZN4BSML7Helpers14GetUINoGlowMatEv"]
    fn get_ui_no_glow_mat() -> Gc<Material>;
}

pub fn cs_type<T: Type>() -> Gc<System::Type> {
    Gc::from(ptr::from_ref(T::class().ty().reflection_object()).cast_mut().cast::<System::Type>())
}

/// Adds a button to BSML's mod menu.
pub fn menu_button(text: &str, hint: &str, on_click: impl Fn() -> Game + 'static) {
    let label = text.to_string();
    let mut callback = Function::new(Rc::new(move || guard(&label, || on_click())));
    unsafe { register_menu_button(Str::new(text), Str::new(hint), (&raw mut callback).cast()) };
}

pub fn view_controller() -> Gc<ViewController> {
    unsafe { create_view_controller(cs_type::<ViewController>()) }
}

pub fn main_flow_coordinator() -> Gc<FlowCoordinator> {
    unsafe { get_main_flow_coordinator() }
}

pub fn font() -> Gc<TMP_FontAsset> {
    unsafe { get_main_text_font() }
}

pub fn font_material() -> Gc<Material> {
    unsafe { get_main_ui_font_material() }
}

pub fn no_glow_material() -> Gc<Material> {
    unsafe { get_ui_no_glow_mat() }
}
