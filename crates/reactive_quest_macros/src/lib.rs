//! Procedural macros `ui!` and `#[component]` for `reactive_quest`.

mod component;
mod ui;

use proc_macro::TokenStream;
use proc_macro_crate::{FoundCrate, crate_name};
use quote::{format_ident, quote};

pub(crate) fn core_crate() -> proc_macro2::TokenStream {
    let current = std::env::var("CARGO_CRATE_NAME").ok();
    if let Ok(found) = crate_name("reactive_quest") {
        return match found {
            FoundCrate::Itself => {
                if current.as_deref() == Some("reactive_quest") {
                    quote!(crate::__rq_core)
                } else {
                    quote!(::reactive_quest::__rq_core)
                }
            }
            FoundCrate::Name(name) => {
                let ident = format_ident!("{name}");
                quote!(::#ident::__rq_core)
            }
        };
    }
    if let Ok(found) = crate_name("reactive_quest_core") {
        return match found {
            FoundCrate::Itself => {
                if current.as_deref() == Some("reactive_quest_core") {
                    quote!(crate)
                } else {
                    quote!(::reactive_quest_core)
                }
            }
            FoundCrate::Name(name) => {
                let ident = format_ident!("{name}");
                quote!(::#ident)
            }
        };
    }
    quote!(::reactive_quest::__rq_core)
}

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
