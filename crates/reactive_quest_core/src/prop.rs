//! Reactive props, text, callbacks, and signal assignment helpers used by `ui!`.

use crate::{
    Signal, effect,
    types::{
        Align, Center, Color, Edges, End, FontStyle, ImageSource, Justify, Length, Pin, Start,
    },
};
use std::{
    cell::RefCell,
    fmt,
    ops::{Add, Div, Mul, Sub},
    rc::Rc,
};

/// A read-only property passed to a component. May hold a fixed value or a live expression.
pub struct Prop<T: 'static>(PropInner<T>);

enum PropInner<T: 'static> {
    Static(Rc<T>),
    Dynamic(Rc<dyn Fn() -> T>),
}

impl<T: 'static> Clone for Prop<T> {
    fn clone(&self) -> Self {
        match &self.0 {
            PropInner::Static(v) => Prop(PropInner::Static(v.clone())),
            PropInner::Dynamic(f) => Prop(PropInner::Dynamic(f.clone())),
        }
    }
}

impl<T: 'static> Prop<T> {
    pub fn constant(value: T) -> Self {
        Prop(PropInner::Static(Rc::new(value)))
    }

    pub fn dynamic(f: impl Fn() -> T + 'static) -> Self {
        Prop(PropInner::Dynamic(Rc::new(f)))
    }

    pub fn is_dynamic(&self) -> bool {
        matches!(self.0, PropInner::Dynamic(_))
    }

    #[track_caller]
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        match &self.0 {
            PropInner::Static(v) => (**v).clone(),
            PropInner::Dynamic(f) => f(),
        }
    }

    #[track_caller]
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        match &self.0 {
            PropInner::Static(v) => f(v),
            PropInner::Dynamic(get) => f(&get()),
        }
    }

    /// Applies this prop once if static, or reactively inside an effect if dynamic.
    pub fn apply(self, mut apply: impl FnMut(T) + 'static)
    where
        T: Clone + PartialEq,
    {
        match self.0 {
            PropInner::Static(v) => apply((*v).clone()),
            PropInner::Dynamic(get) => {
                let mut last: Option<T> = None;
                effect(move || {
                    let next = get();
                    if last.as_ref() != Some(&next) {
                        last = Some(next.clone());
                        apply(next);
                    }
                });
            }
        }
    }
}

impl<T: Clone + 'static> FnOnce<()> for Prop<T> {
    type Output = T;
    extern "rust-call" fn call_once(self, _: ()) -> T {
        self.get()
    }
}
impl<T: Clone + 'static> FnMut<()> for Prop<T> {
    extern "rust-call" fn call_mut(&mut self, _: ()) -> T {
        self.get()
    }
}
impl<T: Clone + 'static> Fn<()> for Prop<T> {
    extern "rust-call" fn call(&self, _: ()) -> T {
        self.get()
    }
}
impl<T: fmt::Display + 'static> fmt::Display for Prop<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.with(|v| v.fmt(f))
    }
}
impl<T: fmt::Debug + 'static> fmt::Debug for Prop<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.with(|v| v.fmt(f))
    }
}

/// Converts a fixed value, signal, derived value, or closure into a [`Prop<T>`].
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not fit a property of type `{T}`",
    label = "expected `{T}`, or a signal or closure that gives one"
)]
pub trait IntoProp<T: 'static> {
    fn into_prop(self) -> Prop<T>;
}

/// Blanket impl for all reactive getters: `Signal<T>`, `Derived<T>`, `Global<T>`, `Prop<T>`, and
/// closures `move || -> T`.
#[diagnostic::do_not_recommend]
impl<T: 'static, F: Fn() -> T + 'static> IntoProp<T> for F {
    fn into_prop(self) -> Prop<T> {
        Prop::dynamic(self)
    }
}

macro_rules! impl_static_prop {
    ($($ty:ty => $target:ty: |$v:pat_param| $conv:expr;)*) => {$(
        impl IntoProp<$target> for $ty {
            fn into_prop(self) -> Prop<$target> {
                let $v = self;
                Prop::constant($conv)
            }
        }
    )*};
}

impl_static_prop! {
    f32 => f32: |v| v;
    i32 => f32: |v| v as f32;
    u32 => f32: |v| v as f32;
    f64 => f32: |v| v as f32;
    bool => bool: |v| v;
    usize => usize: |v| v;
    i32 => usize: |v| v.max(0) as usize;
    u32 => usize: |v| v as usize;
    Color => Color: |v| v;
    Length => Length: |v| v;
    f32 => Length: |v| Length::Px(v);
    i32 => Length: |v| Length::Px(v as f32);
    u32 => Length: |v| Length::Px(v as f32);
    Edges => Edges: |v| v;
    f32 => Edges: |v| Edges::from(v);
    i32 => Edges: |v| Edges::from(v);
    (f32, f32) => Edges: |v| Edges::from(v);
    (i32, i32) => Edges: |v| Edges::from(v);
    (f32, f32, f32, f32) => Edges: |v| Edges::from(v);
    (i32, i32, i32, i32) => Edges: |v| Edges::from(v);
    Align => Align: |v| v;
    Justify => Justify: |v| v;
    Pin => Pin: |v| v;
    Pin => Option<Pin>: |v| Some(v);
    Option<Pin> => Option<Pin>: |v| v;
    Center => Align: |_| Align::Center;
    Center => Justify: |_| Justify::Center;
    Center => Pin: |_| Pin::Center;
    Center => Option<Pin>: |_| Some(Pin::Center);
    Start => Align: |_| Align::Start;
    Start => Justify: |_| Justify::Start;
    End => Align: |_| Align::End;
    End => Justify: |_| Justify::End;
    FontStyle => FontStyle: |v| v;
    ImageSource => ImageSource: |v| v;
    &'static str => ImageSource: |v| ImageSource::from(v);
    String => ImageSource: |v| ImageSource::from(v);
    String => String: |v| v;
    &'static str => String: |v| v.to_string();
}

/// Live or static text, passed to `Label`, `Button`, `tooltip`, and component `Text` props.
#[derive(Clone)]
pub struct Text(Prop<String>);

impl Text {
    pub fn constant(s: impl Into<String>) -> Self {
        Text(Prop::constant(s.into()))
    }

    pub fn dynamic(f: impl Fn() -> String + 'static) -> Self {
        Text(Prop::dynamic(f))
    }

    pub fn get(&self) -> String {
        self.0.get()
    }

    pub fn apply(self, apply: impl FnMut(String) + 'static) {
        self.0.apply(apply);
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Converts a string, number, signal, or closure into [`Text`].
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not fit a text property",
    label = "expected a string, a `Text`, or a signal or closure that gives something displayable"
)]
pub trait IntoText {
    fn into_text(self) -> Text;
}

impl IntoText for Text {
    fn into_text(self) -> Text {
        self
    }
}

impl IntoText for &'static str {
    fn into_text(self) -> Text {
        Text::constant(self)
    }
}

impl IntoText for String {
    fn into_text(self) -> Text {
        Text::constant(self)
    }
}

macro_rules! impl_display_text {
    ($($ty:ty),*) => {$(
        impl IntoText for $ty {
            fn into_text(self) -> Text {
                Text::constant(self.to_string())
            }
        }
    )*};
}
impl_display_text!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize, f32, f64, bool, char);

impl<F, S> IntoText for F
where
    F: Fn() -> S + 'static,
    S: fmt::Display,
{
    fn into_text(self) -> Text {
        Text::dynamic(move || self().to_string())
    }
}

/// An event handler passed to an element or component.
///
/// `Callback` (i.e. `Callback<()>`) is called with no arguments: `on_done()`.
/// `Callback<T>` is called with one argument: `on_pick(song)`.
pub struct Callback<A: 'static = ()>(Option<Rc<dyn Fn(A)>>);

impl<A: 'static> Clone for Callback<A> {
    fn clone(&self) -> Self {
        Callback(self.0.clone())
    }
}

impl<A: 'static> Default for Callback<A> {
    fn default() -> Self {
        Callback(None)
    }
}

impl<A: 'static> Callback<A> {
    pub fn none() -> Self {
        Callback(None)
    }

    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }

    pub fn call(&self, arg: A) {
        if let Some(f) = &self.0 {
            f(arg);
        }
    }
}

impl Callback<()> {
    #[track_caller]
    pub fn from_action(f: impl FnMut() + 'static) -> Self {
        let made_at = std::panic::Location::caller();
        let f = RefCell::new(f);
        Callback(Some(Rc::new(move |()| {
            crate::runtime::rt().contain(made_at, || (f.borrow_mut())());
        })))
    }
}

impl<A: 'static> Callback<A> {
    #[track_caller]
    pub fn from_handler(f: impl FnMut(A) + 'static) -> Self {
        let made_at = std::panic::Location::caller();
        let f = RefCell::new(f);
        Callback(Some(Rc::new(move |arg| {
            crate::runtime::rt().contain(made_at, || (f.borrow_mut())(arg));
        })))
    }
}

impl FnOnce<()> for Callback<()> {
    type Output = ();
    extern "rust-call" fn call_once(self, _: ()) {
        self.call(());
    }
}
impl FnMut<()> for Callback<()> {
    extern "rust-call" fn call_mut(&mut self, _: ()) {
        self.call(());
    }
}
impl Fn<()> for Callback<()> {
    extern "rust-call" fn call(&self, _: ()) {
        self.call(());
    }
}

impl<A: 'static> FnOnce<(A,)> for Callback<A> {
    type Output = ();
    extern "rust-call" fn call_once(self, (arg,): (A,)) {
        self.call(arg);
    }
}
impl<A: 'static> FnMut<(A,)> for Callback<A> {
    extern "rust-call" fn call_mut(&mut self, (arg,): (A,)) {
        self.call(arg);
    }
}
impl<A: 'static> Fn<(A,)> for Callback<A> {
    extern "rust-call" fn call(&self, (arg,): (A,)) {
        self.call(arg);
    }
}

/// Converts a zero-argument closure or `Callback<()>` into a `Callback<()>`.
pub trait IntoAction {
    fn into_action(self) -> Callback<()>;
}

impl<F: FnMut() + 'static> IntoAction for F {
    fn into_action(self) -> Callback<()> {
        Callback::from_action(self)
    }
}

/// Converts a one-argument closure or `Callback<A>` into a `Callback<A>`.
pub trait IntoHandler<A: 'static> {
    fn into_handler(self) -> Callback<A>;
}

impl<A: 'static, F: FnMut(A) + 'static> IntoHandler<A> for F {
    fn into_handler(self) -> Callback<A> {
        Callback::from_handler(self)
    }
}

macro_rules! signal_assign_trait {
    ($($trait:ident $method:ident $fn_name:ident $base:ident $op:tt;)*) => {$(
        #[diagnostic::on_unimplemented(
            message = "`{Self}` is not a signal, so changing it here would never update the UI",
            label = "changed here",
            note = "make it a signal: `let name = signal(..);`"
        )]
        pub trait $trait<R> {
            fn $method(&self, rhs: R);
        }

        impl<T, R> $trait<R> for Signal<T>
        where
            T: Clone + PartialEq + $base<R, Output = T> + 'static,
        {
            #[track_caller]
            fn $method(&self, rhs: R) {
                self.set(self.peek() $op rhs);
            }
        }

        #[track_caller]
        pub fn $fn_name<S: $trait<R>, R>(target: &S, rhs: R) {
            target.$method(rhs);
        }
    )*};
}

signal_assign_trait! {
    SignalAddAssign ui_add_assign signal_add_assign Add +;
    SignalSubAssign ui_sub_assign signal_sub_assign Sub -;
    SignalMulAssign ui_mul_assign signal_mul_assign Mul *;
    SignalDivAssign ui_div_assign signal_div_assign Div /;
}
