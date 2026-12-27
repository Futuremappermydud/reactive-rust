//! Procedural macros `ui!` and `#[component]` for `reactive_quest`.

mod component;
mod ui;

use proc_macro::TokenStream;

/// Declares a reactive UI component from a function returning `impl View`.
#[proc_macro_attribute]
pub fn component(attr: TokenStream, item: TokenStream) -> TokenStream {
    component::expand(attr.into(), item.into()).into()
}

/// Builds a reactive UI tree with live properties, format strings, and control flow.
#[proc_macro]
pub fn ui(input: TokenStream) -> TokenStream {
    ui::expand(input.into()).into()
}
