use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{
    Attribute, FnArg, GenericArgument, Ident, ItemFn, Macro, Pat, PathArguments, Token, Type,
    parse::Parser,
    punctuated::Punctuated,
    visit_mut::{self, VisitMut},
};

enum ParamKind {
    Prop(Type),
    Text,
    Action,
    Handler(Type),
    Children,
    Plain,
}

struct Param {
    ident: Ident,
    ty: Type,
    kind: ParamKind,
    default: Option<Option<syn::Expr>>,
}

pub fn expand(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let mut func: ItemFn = match syn::parse2(item) {
        Ok(f) => f,
        Err(err) => return err.to_compile_error(),
    };

    let vis = &func.vis;
    let name = &func.sig.ident;
    let generics = &func.sig.generics;
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
    let doc_attrs: Vec<&Attribute> =
        func.attrs.iter().filter(|a| a.path().is_ident("doc")).collect();

    let mut params = Vec::new();
    let mut clone_names = Vec::new();

    for arg in &func.sig.inputs {
        let FnArg::Typed(pat_ty) = arg else {
            return syn::Error::new_spanned(arg, "`#[component]` functions cannot take `self`")
                .to_compile_error();
        };
        let Pat::Ident(pat_ident) = &*pat_ty.pat else {
            return syn::Error::new_spanned(
                &pat_ty.pat,
                "`#[component]` parameters must be simple identifiers",
            )
            .to_compile_error();
        };
        let ident = pat_ident.ident.clone();
        let ty = (*pat_ty.ty).clone();
        let kind = classify_type(&ty);

        let mut default = None;
        for attr in &pat_ty.attrs {
            if attr.path().is_ident("default") {
                match &attr.meta {
                    syn::Meta::Path(_) => default = Some(None),
                    syn::Meta::List(list) => match syn::parse2::<syn::Expr>(list.tokens.clone()) {
                        Ok(expr) => default = Some(Some(expr)),
                        Err(e) => return e.to_compile_error(),
                    },
                    syn::Meta::NameValue(nv) => default = Some(Some(nv.value.clone())),
                }
            }
        }

        if !matches!(kind, ParamKind::Children) {
            clone_names.push(ident.clone());
        }
        params.push(Param { ident, ty, kind, default });
    }

    // Inject the list of clonable prop names into every `ui! { ... }` inside the component body.
    if !clone_names.is_empty() {
        let mut injector = UiCloneInjector { names: &clone_names };
        injector.visit_block_mut(&mut func.block);
    }

    let struct_fields = params.iter().map(|p| {
        let ident = &p.ident;
        let ty = &p.ty;
        quote! { #ident: #ty }
    });

    let mut new_args = Vec::new();
    let mut new_inits = Vec::new();
    let mut optional_methods = Vec::new();

    for p in &params {
        let ident = &p.ident;
        match (&p.kind, &p.default) {
            (ParamKind::Children, _) => {
                new_inits.push(quote! { #ident: ::reactive_quest_core::Children::empty() });
                optional_methods.push(quote! {
                    #vis fn children(mut self, children: impl ::core::convert::Into<::reactive_quest_core::Children>) -> Self {
                        self.#ident = children.into();
                        self
                    }
                });
            }
            (_, None) => {
                let (arg_ty, conv) = input_type_and_conv(&p.kind, &p.ty, ident);
                new_args.push(quote! { #ident: #arg_ty });
                new_inits.push(quote! { #ident: #conv });
            }
            (_, Some(default_expr)) => {
                let init = default_init(&p.kind, default_expr.as_ref());
                new_inits.push(quote! { #ident: #init });
                let (arg_ty, conv) = input_type_and_conv(&p.kind, &p.ty, ident);
                optional_methods.push(quote! {
                    #vis fn #ident(mut self, #ident: #arg_ty) -> Self {
                        self.#ident = #conv;
                        self
                    }
                });
            }
        }
    }

    let field_names: Vec<&Ident> = params.iter().map(|p| &p.ident).collect();
    let field_types: Vec<&Type> = params.iter().map(|p| &p.ty).collect();
    let body = &func.block;
    let body_fn = format_ident!("__rq_component_body_{}", name);

    quote! {
        #(#doc_attrs)*
        #[allow(non_camel_case_types)]
        #vis struct #name #generics #where_clause {
            #(#struct_fields,)*
            common: ::reactive_quest_core::CommonProps,
        }

        #[allow(non_snake_case, non_camel_case_types, clippy::redundant_field_names)]
        impl #impl_generics #name #ty_generics #where_clause {
            #vis fn new(#(#new_args),*) -> Self {
                Self {
                    #(#new_inits,)*
                    common: ::reactive_quest_core::CommonProps::default(),
                }
            }

            #(#optional_methods)*

            #vis fn width(mut self, v: impl ::reactive_quest_core::IntoProp<::reactive_quest_core::Length>) -> Self {
                self.common.width = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn height(mut self, v: impl ::reactive_quest_core::IntoProp<::reactive_quest_core::Length>) -> Self {
                self.common.height = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn min_width(mut self, v: impl ::reactive_quest_core::IntoProp<::reactive_quest_core::Length>) -> Self {
                self.common.min_width = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn max_width(mut self, v: impl ::reactive_quest_core::IntoProp<::reactive_quest_core::Length>) -> Self {
                self.common.max_width = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn min_height(mut self, v: impl ::reactive_quest_core::IntoProp<::reactive_quest_core::Length>) -> Self {
                self.common.min_height = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn max_height(mut self, v: impl ::reactive_quest_core::IntoProp<::reactive_quest_core::Length>) -> Self {
                self.common.max_height = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn margin(mut self, v: impl ::reactive_quest_core::IntoProp<::reactive_quest_core::Edges>) -> Self {
                self.common.margin = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn padding(mut self, v: impl ::reactive_quest_core::IntoProp<::reactive_quest_core::Edges>) -> Self {
                self.common.padding = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn grow(mut self, v: impl ::reactive_quest_core::IntoProp<f32>) -> Self {
                self.common.grow = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn shrink(mut self, v: impl ::reactive_quest_core::IntoProp<f32>) -> Self {
                self.common.shrink = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn pin(mut self, v: impl ::reactive_quest_core::IntoProp<::core::option::Option<::reactive_quest_core::Pin>>) -> Self {
                self.common.pin = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn x(mut self, v: impl ::reactive_quest_core::IntoProp<f32>) -> Self {
                self.common.x = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn y(mut self, v: impl ::reactive_quest_core::IntoProp<f32>) -> Self {
                self.common.y = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn visible(mut self, v: impl ::reactive_quest_core::IntoProp<bool>) -> Self {
                self.common.visible = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn alpha(mut self, v: impl ::reactive_quest_core::IntoProp<f32>) -> Self {
                self.common.alpha = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn scale(mut self, v: impl ::reactive_quest_core::IntoProp<f32>) -> Self {
                self.common.scale = ::core::option::Option::Some(v.into_prop());
                self
            }
            #vis fn tooltip(mut self, v: impl ::reactive_quest_core::IntoText) -> Self {
                self.common.tooltip = ::core::option::Option::Some(v.into_text());
                self
            }
            #vis fn on_click(mut self, f: impl ::core::ops::FnMut() + 'static) -> Self {
                self.common.handlers.on_click = ::reactive_quest_core::Callback::from_action(f);
                self
            }
            #vis fn on_hover(mut self, f: impl ::core::ops::FnMut(bool) + 'static) -> Self {
                self.common.handlers.on_hover = ::reactive_quest_core::Callback::from_handler(f);
                self
            }
            #vis fn on_press(mut self, f: impl ::core::ops::FnMut() + 'static) -> Self {
                self.common.handlers.on_press = ::reactive_quest_core::Callback::from_action(f);
                self
            }
            #vis fn on_release(mut self, f: impl ::core::ops::FnMut() + 'static) -> Self {
                self.common.handlers.on_release = ::reactive_quest_core::Callback::from_action(f);
                self
            }
            #vis fn on_drag(mut self, f: impl ::core::ops::FnMut((f32, f32)) + 'static) -> Self {
                self.common.handlers.on_drag = ::reactive_quest_core::Callback::from_handler(f);
                self
            }
            #vis fn on_scroll(mut self, f: impl ::core::ops::FnMut((f32, f32)) + 'static) -> Self {
                self.common.handlers.on_scroll = ::reactive_quest_core::Callback::from_handler(f);
                self
            }
        }

        #[allow(non_snake_case, non_camel_case_types)]
        impl #impl_generics ::reactive_quest_core::View for #name #ty_generics #where_clause {
            fn mount(self, ctx: &::reactive_quest_core::MountCtx) {
                let Self { #(#field_names,)* common } = self;
                #[allow(non_snake_case)]
                fn #body_fn #impl_generics (#(#field_names: #field_types),*) -> impl ::reactive_quest_core::View #where_clause {
                    #body
                }
                let view = ::reactive_quest_core::__macro::in_component_body(
                    stringify!(#name),
                    move || #body_fn(#(#field_names),*),
                );
                ::reactive_quest_core::__macro::apply_common_to_view(
                    common,
                    ::reactive_quest_core::View::into_any(view),
                )
                .mount(ctx);
            }
        }
    }
}

fn classify_type(ty: &Type) -> ParamKind {
    let Type::Path(tp) = ty else { return ParamKind::Plain };
    let Some(seg) = tp.path.segments.last() else { return ParamKind::Plain };
    match seg.ident.to_string().as_str() {
        "Prop" => {
            if let PathArguments::AngleBracketed(args) = &seg.arguments
                && let Some(GenericArgument::Type(inner)) = args.args.first()
            {
                return ParamKind::Prop(inner.clone());
            }
            ParamKind::Plain
        }
        "Text" => ParamKind::Text,
        "Children" => ParamKind::Children,
        "Callback" => {
            if let PathArguments::AngleBracketed(args) = &seg.arguments
                && let Some(GenericArgument::Type(inner)) = args.args.first()
            {
                if is_unit_type(inner) {
                    return ParamKind::Action;
                }
                return ParamKind::Handler(inner.clone());
            }
            ParamKind::Action
        }
        _ => ParamKind::Plain,
    }
}

fn is_unit_type(ty: &Type) -> bool {
    matches!(ty, Type::Tuple(t) if t.elems.is_empty())
}

fn input_type_and_conv(
    kind: &ParamKind,
    orig_ty: &Type,
    ident: &Ident,
) -> (TokenStream, TokenStream) {
    match kind {
        ParamKind::Prop(inner) => (
            quote! { impl ::reactive_quest_core::IntoProp<#inner> },
            quote! { ::reactive_quest_core::IntoProp::<#inner>::into_prop(#ident) },
        ),
        ParamKind::Text => (
            quote! { impl ::reactive_quest_core::IntoText },
            quote! { ::reactive_quest_core::IntoText::into_text(#ident) },
        ),
        ParamKind::Action => (
            quote! { impl ::core::ops::FnMut() + 'static },
            quote! { ::reactive_quest_core::Callback::from_action(#ident) },
        ),
        ParamKind::Handler(inner) => (
            quote! { impl ::core::ops::FnMut(#inner) + 'static },
            quote! { ::reactive_quest_core::Callback::from_handler(#ident) },
        ),
        ParamKind::Children => (
            quote! { impl ::core::convert::Into<::reactive_quest_core::Children> },
            quote! { ::core::convert::Into::into(#ident) },
        ),
        ParamKind::Plain => (quote! { #orig_ty }, quote! { #ident }),
    }
}

fn default_init(kind: &ParamKind, expr: Option<&syn::Expr>) -> TokenStream {
    match (kind, expr) {
        (ParamKind::Prop(inner), Some(expr)) => {
            quote! { ::reactive_quest_core::IntoProp::<#inner>::into_prop(#expr) }
        }
        (ParamKind::Text, Some(expr)) => {
            quote! { ::reactive_quest_core::IntoText::into_text(#expr) }
        }
        (ParamKind::Action, Some(expr)) => {
            quote! { ::reactive_quest_core::IntoAction::into_action(#expr) }
        }
        (ParamKind::Handler(inner), Some(expr)) => {
            quote! { ::reactive_quest_core::IntoHandler::<#inner>::into_handler(#expr) }
        }
        (ParamKind::Action, None) => quote! { ::reactive_quest_core::Callback::default() },
        (ParamKind::Handler(_), None) => quote! { ::reactive_quest_core::Callback::default() },
        (_, Some(expr)) => quote! { #expr },
        (_, None) => quote! { ::core::default::Default::default() },
    }
}

struct UiCloneInjector<'a> {
    names: &'a [Ident],
}

impl VisitMut for UiCloneInjector<'_> {
    fn visit_macro_mut(&mut self, mac: &mut Macro) {
        if mac.path.segments.last().is_some_and(|s| s.ident == "ui") {
            let names = self.names;
            let orig = &mac.tokens;
            let prefix = quote! { @__rq_clones [#(#names),*] #orig };
            mac.tokens = prefix;
            return;
        }
        // Keep visiting macro arguments if needed; ignore other macros.
        visit_mut::visit_macro_mut(self, mac);
    }
}

#[allow(dead_code)]
fn _parse_ident_list(tokens: TokenStream) -> syn::Result<Punctuated<Ident, Token![,]>> {
    Punctuated::<Ident, Token![,]>::parse_terminated.parse2(tokens)
}
