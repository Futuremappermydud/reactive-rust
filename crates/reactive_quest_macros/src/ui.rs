use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, quote, quote_spanned};
use std::collections::HashSet;
use syn::{
    BinOp, Expr, Ident, LitStr, Pat, Path, Token, braced, bracketed, parenthesized,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
    spanned::Spanned,
    visit_mut::{self, VisitMut},
};

pub fn expand(input: TokenStream) -> TokenStream {
    let parsed: UiInput = match syn::parse2(input) {
        Ok(p) => p,
        Err(err) => return err.to_compile_error(),
    };
    let clones: HashSet<String> = parsed.clones.into_iter().map(|id| id.to_string()).collect();
    lower_nodes(&parsed.nodes, &clones)
}

struct UiInput {
    clones: Vec<Ident>,
    nodes: Vec<UiNode>,
}

impl Parse for UiInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut clones = Vec::new();
        if input.peek(Token![@]) {
            let _at: Token![@] = input.parse()?;
            let kw: Ident = input.parse()?;
            if kw != "__rq_clones" {
                return Err(syn::Error::new(kw.span(), "unexpected directive in `ui!`"));
            }
            let content;
            bracketed!(content in input);
            let list = Punctuated::<Ident, Token![,]>::parse_terminated(&content)?;
            clones.extend(list);
        }
        let nodes = parse_node_list(input)?;
        Ok(UiInput { clones, nodes })
    }
}

enum UiNode {
    Element(ElementNode),
    Text(LitStr),
    If(IfNode),
    IfLet(IfLetNode),
    Match(MatchNode),
    For(ForNode),
    Expr(Expr),
}

struct ElementNode {
    path: Path,
    args: Vec<ElementArg>,
    children: Option<Vec<UiNode>>,
}

enum ElementArg {
    Positional(Expr),
    Named { name: Ident, value: Option<Expr> },
    IncompleteProp(Ident),
}

struct IfNode {
    branches: Vec<(Expr, Vec<UiNode>)>,
    else_branch: Option<Vec<UiNode>>,
}

struct IfLetNode {
    pat: Pat,
    expr: Expr,
    then_nodes: Vec<UiNode>,
    else_nodes: Option<Vec<UiNode>>,
}

struct MatchNode {
    expr: Expr,
    arms: Vec<(Pat, Option<Expr>, Vec<UiNode>)>,
}

struct ForNode {
    pat: Pat,
    iter: Expr,
    body: Vec<UiNode>,
}

fn parse_node_list(input: ParseStream) -> syn::Result<Vec<UiNode>> {
    let mut nodes = Vec::new();
    while !input.is_empty() {
        nodes.push(parse_node(input)?);
        let _ = input.parse::<Token![,]>();
    }
    Ok(nodes)
}

fn parse_node(input: ParseStream) -> syn::Result<UiNode> {
    if input.peek(Token![if]) {
        if input.peek2(Token![let]) {
            return parse_if_let(input).map(UiNode::IfLet);
        }
        return parse_if(input).map(UiNode::If);
    }
    if input.peek(Token![match]) {
        return parse_match(input).map(UiNode::Match);
    }
    if input.peek(Token![for]) {
        return parse_for(input).map(UiNode::For);
    }
    if input.peek(LitStr) {
        return Ok(UiNode::Text(input.parse()?));
    }
    if is_element_start(input) {
        return parse_element(input).map(UiNode::Element);
    }
    parse_view_expr(input).map(UiNode::Expr)
}

fn is_element_start(input: ParseStream) -> bool {
    let fork = input.fork();
    if let Ok(path) = fork.parse::<Path>()
        && let Some(last) = path.segments.last()
    {
        return last.ident.to_string().chars().next().is_some_and(|c| c.is_ascii_uppercase());
    }
    false
}

/// Parses a single lowercase view expression without greedily consuming the next sibling node.
fn parse_view_expr(input: ParseStream) -> syn::Result<Expr> {
    if input.peek(syn::token::Brace) {
        let block: syn::Block = input.parse()?;
        return Ok(Expr::Block(syn::ExprBlock { attrs: vec![], label: None, block }));
    }
    let path: Path = input.parse()?;
    let mut expr = Expr::Path(syn::ExprPath { attrs: vec![], qself: None, path });
    loop {
        if input.peek(syn::token::Paren) {
            let content;
            let paren_token = parenthesized!(content in input);
            let args = Punctuated::<Expr, Token![,]>::parse_terminated(&content)?;
            expr = Expr::Call(syn::ExprCall {
                attrs: vec![],
                func: Box::new(expr),
                paren_token,
                args,
            });
        } else if input.peek(Token![.]) {
            let dot_token: Token![.] = input.parse()?;
            let member: Ident = input.parse()?;
            if input.peek(syn::token::Paren) {
                let content;
                let paren_token = parenthesized!(content in input);
                let args = Punctuated::<Expr, Token![,]>::parse_terminated(&content)?;
                expr = Expr::MethodCall(syn::ExprMethodCall {
                    attrs: vec![],
                    receiver: Box::new(expr),
                    dot_token,
                    method: member,
                    turbofish: None,
                    paren_token,
                    args,
                });
            } else {
                expr = Expr::Field(syn::ExprField {
                    attrs: vec![],
                    base: Box::new(expr),
                    dot_token,
                    member: syn::Member::Named(member),
                });
            }
        } else {
            break;
        }
    }
    Ok(expr)
}

fn known_positional_arity(name: &str) -> Option<usize> {
    match name {
        "Column" | "Row" | "Panel" | "Stack" | "Grid" | "Pressable" | "Modal" | "ScrollArea"
        | "Spinner" => Some(0),
        "Label" | "Image" | "Button" | "PrimaryButton" | "Custom" | "Toggle" | "Setting"
        | "Slider" | "Dropdown" | "TextField" | "ColorPicker" | "Scrollbar" => Some(1),
        _ => None,
    }
}

fn parse_element(input: ParseStream) -> syn::Result<ElementNode> {
    let path: Path = input.parse()?;
    let elem_name = path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
    let known_arity = known_positional_arity(&elem_name);

    let mut args = Vec::new();
    if input.peek(syn::token::Paren) {
        let content;
        parenthesized!(content in input);
        let mut seen_named = false;
        let mut positional_count = 0usize;
        while !content.is_empty() {
            // Named property: `ident : expr` (not `ident::...`)
            if content.peek(Ident) && content.peek2(Token![:]) && !content.peek2(Token![::]) {
                let name: Ident = content.parse()?;
                let _colon: Token![:] = content.parse()?;
                let value = if content.is_empty() || content.peek(Token![,]) {
                    None
                } else {
                    Some(content.parse::<Expr>()?)
                };
                args.push(ElementArg::Named { name, value });
                seen_named = true;
            } else {
                // Check for an incomplete trailing property name (e.g. `Label("Hi", fo)` or
                // `Column(ga)` or rust-analyzer's `intellijRulezz` completion token).
                let is_bare_ident_at_end = {
                    let fork = content.fork();
                    fork.parse::<Ident>().is_ok() && (fork.is_empty() || fork.peek(Token![,]))
                };
                if is_bare_ident_at_end {
                    let fork = content.fork();
                    let ident: Ident = fork.parse()?;
                    let name_str = ident.to_string();
                    let is_ra_marker = name_str.contains("intellijRulezz");
                    let arity_filled = known_arity.is_some_and(|a| positional_count >= a);
                    let looks_like_incomplete_prop =
                        seen_named || arity_filled || (is_ra_marker && positional_count >= 1);
                    if looks_like_incomplete_prop {
                        let ident: Ident = content.parse()?;
                        args.push(ElementArg::IncompleteProp(ident));
                        seen_named = true;
                        let _ = content.parse::<Token![,]>();
                        continue;
                    }
                }
                let expr: Expr = content.parse()?;
                args.push(ElementArg::Positional(expr));
                positional_count += 1;
            }
            if !content.is_empty() {
                let _comma: Token![,] = content.parse()?;
            }
        }
    }

    let children = if input.peek(syn::token::Brace) {
        let content;
        braced!(content in input);
        Some(parse_node_list(&content)?)
    } else {
        None
    };

    Ok(ElementNode { path, args, children })
}

fn parse_if(input: ParseStream) -> syn::Result<IfNode> {
    let mut branches = Vec::new();
    let mut else_branch = None;

    let _if: Token![if] = input.parse()?;
    let cond = Expr::parse_without_eager_brace(input)?;
    let content;
    braced!(content in input);
    branches.push((cond, parse_node_list(&content)?));

    while input.peek(Token![else]) {
        let _else: Token![else] = input.parse()?;
        if input.peek(Token![if]) {
            let _if: Token![if] = input.parse()?;
            let cond = Expr::parse_without_eager_brace(input)?;
            let content;
            braced!(content in input);
            branches.push((cond, parse_node_list(&content)?));
        } else {
            let content;
            braced!(content in input);
            else_branch = Some(parse_node_list(&content)?);
            break;
        }
    }
    Ok(IfNode { branches, else_branch })
}

fn parse_if_let(input: ParseStream) -> syn::Result<IfLetNode> {
    let _if: Token![if] = input.parse()?;
    let _let: Token![let] = input.parse()?;
    let pat = Pat::parse_multi(input)?;
    let _eq: Token![=] = input.parse()?;
    let expr = Expr::parse_without_eager_brace(input)?;
    let content;
    braced!(content in input);
    let then_nodes = parse_node_list(&content)?;
    let else_nodes = if input.peek(Token![else]) {
        let _else: Token![else] = input.parse()?;
        let content;
        braced!(content in input);
        Some(parse_node_list(&content)?)
    } else {
        None
    };
    Ok(IfLetNode { pat, expr, then_nodes, else_nodes })
}

fn parse_match(input: ParseStream) -> syn::Result<MatchNode> {
    let _match: Token![match] = input.parse()?;
    let expr = Expr::parse_without_eager_brace(input)?;
    let content;
    braced!(content in input);
    let mut arms = Vec::new();
    while !content.is_empty() {
        let pat = Pat::parse_multi(&content)?;
        let guard = if content.peek(Token![if]) {
            let _if: Token![if] = content.parse()?;
            Some(content.parse::<Expr>()?)
        } else {
            None
        };
        let _fat_arrow: Token![=>] = content.parse()?;
        let body = if content.peek(syn::token::Brace) {
            let body_content;
            braced!(body_content in content);
            parse_node_list(&body_content)?
        } else {
            vec![parse_node(&content)?]
        };
        let _ = content.parse::<Token![,]>();
        arms.push((pat, guard, body));
    }
    Ok(MatchNode { expr, arms })
}

fn parse_for(input: ParseStream) -> syn::Result<ForNode> {
    let _for: Token![for] = input.parse()?;
    let pat = Pat::parse_single(input)?;
    let _in: Token![in] = input.parse()?;
    let iter = Expr::parse_without_eager_brace(input)?;
    let content;
    braced!(content in input);
    let body = parse_node_list(&content)?;
    Ok(ForNode { pat, iter, body })
}

fn lower_nodes(nodes: &[UiNode], clones: &HashSet<String>) -> TokenStream {
    let core = crate::core_crate();
    match nodes.len() {
        0 => quote! { () },
        1 => lower_node(&nodes[0], clones),
        _ => {
            let items = nodes.iter().map(|n| {
                let lowered = lower_node(n, clones);
                quote! { #core::View::into_any(#lowered) }
            });
            quote! { #core::Children::new(::std::vec![#(#items),*]) }
        }
    }
}

fn lower_node(node: &UiNode, clones: &HashSet<String>) -> TokenStream {
    let core = crate::core_crate();
    match node {
        UiNode::Element(elem) => lower_element(elem, clones),
        UiNode::Text(lit) => {
            let arg = lower_string_lit(lit, clones);
            quote! { #core::Label::new(#arg) }
        }
        UiNode::If(node) => lower_if(node, clones),
        UiNode::IfLet(node) => lower_if_let(node, clones),
        UiNode::Match(node) => lower_match(node, clones),
        UiNode::For(node) => lower_for(node, clones),
        UiNode::Expr(expr) => {
            let mut expr = expr.clone();
            rewrite_ui_expr(&mut expr);
            wrap_with_clones(expr.to_token_stream(), &collect_free_idents_in_expr(&expr), clones)
        }
    }
}

fn lower_element(elem: &ElementNode, clones: &HashSet<String>) -> TokenStream {
    let path = &elem.path;
    let mut positional = Vec::new();
    let mut chained = Vec::new();

    for arg in &elem.args {
        match arg {
            ElementArg::Positional(expr) => {
                positional.push(lower_prop_expr(expr, false, clones));
            }
            ElementArg::Named { name, value } => {
                let is_handler = name.to_string().starts_with("on_");
                let val_tokens = match value {
                    Some(expr) => lower_prop_expr(expr, is_handler, clones),
                    None => quote_spanned! { name.span() => () },
                };
                chained.push(quote_spanned! { name.span() => .#name(#val_tokens) });
            }
            ElementArg::IncompleteProp(ident) => {
                // Emit a method call with the exact span so rust-analyzer offers property names.
                chained.push(quote_spanned! { ident.span() => .#ident() });
            }
        }
    }

    if let Some(children) = &elem.children {
        let core = crate::core_crate();
        let items = children.iter().map(|child| {
            let lowered = lower_node(child, clones);
            quote! { #core::View::into_any(#lowered) }
        });
        chained.push(quote! { .children(#core::Children::new(::std::vec![#(#items),*])) });
    }

    quote! { #path::new(#(#positional),*) #(#chained)* }
}

fn lower_if(node: &IfNode, clones: &HashSet<String>) -> TokenStream {
    let mut pick_chain = TokenStream::new();
    let mut cond_idents = HashSet::new();
    for (i, (cond, _)) in node.branches.iter().enumerate() {
        let mut cond = cond.clone();
        rewrite_ui_expr(&mut cond);
        cond_idents.extend(collect_free_idents_in_expr(&cond));
        if i == 0 {
            pick_chain.extend(quote! { if #cond { #i } });
        } else {
            pick_chain.extend(quote! { else if #cond { #i } });
        }
    }
    let fallback_idx = node.branches.len();
    pick_chain.extend(quote! { else { #fallback_idx } });
    let pick_closure = wrap_with_clones(quote! { move || { #pick_chain } }, &cond_idents, clones);

    let core = crate::core_crate();
    let mut match_arms = Vec::new();
    let mut body_idents = HashSet::new();
    for (i, (_, body)) in node.branches.iter().enumerate() {
        let lowered = lower_nodes(body, clones);
        collect_free_idents_in_tokens(&lowered, &mut body_idents);
        match_arms.push(quote! { #i => #core::View::into_any(#lowered) });
    }
    let else_view = match &node.else_branch {
        Some(body) => {
            let lowered = lower_nodes(body, clones);
            collect_free_idents_in_tokens(&lowered, &mut body_idents);
            quote! { #core::View::into_any(#lowered) }
        }
        None => quote! { #core::View::into_any(()) },
    };
    let build_closure = wrap_with_clones(
        quote! {
            move |__rq_branch| match __rq_branch {
                #(#match_arms,)*
                _ => #else_view,
            }
        },
        &body_idents,
        clones,
    );

    quote! { #core::__macro::dynamic_branch(#pick_closure, #build_closure) }
}

fn lower_if_let(node: &IfLetNode, clones: &HashSet<String>) -> TokenStream {
    let mut expr = node.expr.clone();
    rewrite_ui_expr(&mut expr);
    let eval_idents = collect_free_idents_in_expr(&expr);
    let eval_closure = wrap_with_clones(quote! { move || { #expr } }, &eval_idents, clones);

    let pat = &node.pat;
    let mut then_clones = clones.clone();
    let mut pat_bound = HashSet::new();
    collect_pat_idents(pat, &mut pat_bound);
    then_clones.extend(pat_bound.iter().cloned());

    let then_lowered = lower_nodes(&node.then_nodes, &then_clones);
    let else_lowered = match &node.else_nodes {
        Some(nodes) => lower_nodes(nodes, clones),
        None => quote! { () },
    };

    let mut body_idents = HashSet::new();
    collect_free_idents_in_tokens(&then_lowered, &mut body_idents);
    collect_free_idents_in_tokens(&else_lowered, &mut body_idents);
    for b in &pat_bound {
        body_idents.remove(b);
    }

    let core = crate::core_crate();
    let render_closure = wrap_with_clones(
        quote! {
            move |__rq_val| match __rq_val {
                #pat => #core::View::into_any(#then_lowered),
                _ => #core::View::into_any(#else_lowered),
            }
        },
        &body_idents,
        clones,
    );

    quote! { #core::__macro::dynamic_value(#eval_closure, #render_closure) }
}

fn lower_match(node: &MatchNode, clones: &HashSet<String>) -> TokenStream {
    let mut expr = node.expr.clone();
    rewrite_ui_expr(&mut expr);
    let eval_idents = collect_free_idents_in_expr(&expr);
    let eval_closure = wrap_with_clones(quote! { move || { #expr } }, &eval_idents, clones);

    let core = crate::core_crate();
    let mut arms_tokens = Vec::new();
    let mut outer_idents = HashSet::new();
    for (pat, guard, body) in &node.arms {
        let mut arm_clones = clones.clone();
        let mut pat_bound = HashSet::new();
        collect_pat_idents(pat, &mut pat_bound);
        arm_clones.extend(pat_bound.iter().cloned());

        let lowered = lower_nodes(body, &arm_clones);
        let mut arm_idents = HashSet::new();
        collect_free_idents_in_tokens(&lowered, &mut arm_idents);
        if let Some(g) = guard {
            arm_idents.extend(collect_free_idents_in_expr(g));
        }
        for b in &pat_bound {
            arm_idents.remove(b);
        }
        outer_idents.extend(arm_idents);

        let guard_tok = guard.as_ref().map(|g| quote! { if #g });
        arms_tokens.push(quote! {
            #pat #guard_tok => #core::View::into_any(#lowered)
        });
    }

    let render_closure = wrap_with_clones(
        quote! {
            move |__rq_val| match __rq_val {
                #(#arms_tokens,)*
            }
        },
        &outer_idents,
        clones,
    );

    quote! { #core::__macro::dynamic_value(#eval_closure, #render_closure) }
}

fn lower_for(node: &ForNode, clones: &HashSet<String>) -> TokenStream {
    let mut iter = node.iter.clone();
    rewrite_ui_expr(&mut iter);
    let iter_idents = collect_free_idents_in_expr(&iter);
    let iter_closure = wrap_closure_with_clones(quote! { #iter }, &iter_idents, clones);

    let pat = &node.pat;
    let mut body_clones = clones.clone();
    let mut pat_bound = HashSet::new();
    collect_pat_idents(pat, &mut pat_bound);
    body_clones.extend(pat_bound.iter().cloned());

    let body_lowered = lower_nodes(&node.body, &body_clones);
    let mut body_idents = HashSet::new();
    collect_free_idents_in_tokens(&body_lowered, &mut body_idents);
    for b in &pat_bound {
        body_idents.remove(b);
    }

    let core = crate::core_crate();
    let render_closure = wrap_with_clones(
        quote! {
            move |#pat| #core::View::into_any(#body_lowered)
        },
        &body_idents,
        clones,
    );

    quote! { #core::__macro::dynamic_for(#iter_closure, #render_closure) }
}

fn lower_prop_expr(expr: &Expr, is_handler: bool, clones: &HashSet<String>) -> TokenStream {
    if !is_handler
        && let Expr::Lit(lit) = expr
        && let syn::Lit::Str(s) = &lit.lit
    {
        return lower_string_lit(s, clones);
    }

    let mut expr = expr.clone();
    rewrite_ui_expr(&mut expr);

    let free = collect_free_idents_in_expr(&expr);
    if is_handler {
        // If this is a user closure `|...| body`, also clone any captured `auto_clone` vars
        // inside the body so moving them (e.g. `on_pick(song)`) keeps the closure `FnMut`.
        if let Expr::Closure(mut closure) = expr {
            let mut shadowed = HashSet::new();
            for pat in &closure.inputs {
                collect_pat_idents(pat, &mut shadowed);
            }
            let inner_free = collect_free_idents_in_expr(&closure.body);
            let mut inner_to_clone: Vec<&String> = inner_free
                .iter()
                .filter(|n| clones.contains(*n) && !shadowed.contains(*n))
                .collect();
            if !inner_to_clone.is_empty() {
                inner_to_clone.sort();
                let lets = inner_to_clone.into_iter().map(|name| {
                    let ident = Ident::new(name, Span::call_site());
                    quote! { let #ident = ::core::clone::Clone::clone(&#ident); }
                });
                let old_body = &closure.body;
                let new_body = quote! { { #(#lets)* #old_body } };
                if let Ok(parsed) = syn::parse2::<Expr>(new_body) {
                    *closure.body = parsed;
                }
            }
            return wrap_with_clones(closure.to_token_stream(), &free, clones);
        }
        return wrap_with_clones(expr.to_token_stream(), &free, clones);
    }

    if is_reactive_expr(&expr) {
        wrap_closure_with_clones(quote! { #expr }, &free, clones)
    } else {
        wrap_with_clones(expr.to_token_stream(), &free, clones)
    }
}

/// Parses live `{expr}` and `{expr:fmt}` interpolations inside a string literal.
fn lower_string_lit(lit: &LitStr, clones: &HashSet<String>) -> TokenStream {
    let raw = lit.value();
    let Some((template, args)) = parse_format_string(&raw, lit.span()) else {
        return lit.to_token_stream();
    };
    let mut free = HashSet::new();
    let mut lowered_args = Vec::with_capacity(args.len());
    for mut arg in args {
        rewrite_ui_expr(&mut arg);
        free.extend(collect_free_idents_in_expr(&arg));
        lowered_args.push(arg);
    }
    let body =
        quote_spanned! { lit.span() => move || ::std::format!(#template, #(#lowered_args),*) };
    wrap_with_clones(body, &free, clones)
}

fn parse_format_string(raw: &str, span: Span) -> Option<(String, Vec<Expr>)> {
    let mut template = String::with_capacity(raw.len());
    let mut args = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                template.push_str("{{");
                i += 2;
                continue;
            }
            // Find matching `}` respecting nested braces and strings.
            let start = i + 1;
            let mut j = start;
            let mut depth = 1usize;
            while j < bytes.len() && depth > 0 {
                match bytes[j] {
                    b'{' => depth += 1,
                    b'}' => depth -= 1,
                    _ => {}
                }
                if depth > 0 {
                    j += 1;
                }
            }
            if depth != 0 {
                return None;
            }
            let inner = &raw[start..j];
            let (expr_str, fmt_spec) = split_format_spec(inner);
            let expr_str = expr_str.trim();
            if expr_str.is_empty() {
                return None;
            }
            let Ok(mut expr) = syn::parse_str::<Expr>(expr_str) else {
                return None;
            };
            // Attach the string literal span so errors point at the string.
            set_expr_span(&mut expr, span);
            args.push(expr);
            template.push('{');
            if let Some(spec) = fmt_spec {
                template.push(':');
                template.push_str(spec);
            }
            template.push('}');
            i = j + 1;
        } else if bytes[i] == b'}' && i + 1 < bytes.len() && bytes[i + 1] == b'}' {
            template.push_str("}}");
            i += 2;
        } else {
            let ch = raw[i..].chars().next().unwrap();
            template.push(ch);
            i += ch.len_utf8();
        }
    }
    if args.is_empty() { None } else { Some((template, args)) }
}

/// Splits `expr:fmt` on a single `:` at depth 0 (ignoring `::`).
fn split_format_spec(s: &str) -> (&str, Option<&str>) {
    let bytes = s.as_bytes();
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut brace = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            b'{' => brace += 1,
            b'}' => brace = brace.saturating_sub(1),
            b':' if paren == 0 && bracket == 0 && brace == 0 => {
                if i + 1 < bytes.len() && bytes[i + 1] == b':' {
                    i += 2;
                    continue;
                }
                return (&s[..i], Some(&s[i + 1..]));
            }
            _ => {}
        }
        i += 1;
    }
    (s, None)
}

fn set_expr_span(_expr: &mut Expr, _span: Span) {}

/// Returns true if `expr` is a compound expression that may read signals when evaluated (and
/// therefore should be wrapped in `move || { ... }`).
fn is_reactive_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(_) | Expr::Path(_) | Expr::Closure(_) | Expr::Macro(_) => false,
        Expr::Tuple(t) => t.elems.iter().any(is_reactive_expr),
        Expr::Array(a) => a.elems.iter().any(is_reactive_expr),
        Expr::Range(r) => {
            r.start.as_deref().is_some_and(is_reactive_expr)
                || r.end.as_deref().is_some_and(is_reactive_expr)
        }
        Expr::Reference(r) => is_reactive_expr(&r.expr),
        Expr::Field(f) => is_reactive_expr(&f.base),
        Expr::Paren(p) => is_reactive_expr(&p.expr),
        Expr::Unary(u) => is_reactive_expr(&u.expr),
        Expr::Binary(b) => is_reactive_expr(&b.left) || is_reactive_expr(&b.right),
        Expr::Cast(c) => is_reactive_expr(&c.expr),
        Expr::Struct(s) => {
            s.fields.iter().any(|f| is_reactive_expr(&f.expr))
                || s.rest.as_deref().is_some_and(is_reactive_expr)
        }
        Expr::MethodCall(m) => {
            let pure_unit = matches!(m.method.to_string().as_str(), "pct" | "alpha");
            if pure_unit {
                is_reactive_expr(&m.receiver) || m.args.iter().any(is_reactive_expr)
            } else {
                true
            }
        }
        Expr::Call(_) | Expr::If(_) | Expr::Match(_) | Expr::Block(_) | Expr::Index(_) => true,
        _ => true,
    }
}

/// Adds `move` to closures and rewrites `x += rhs` (etc.) into `signal_add_assign(&x, rhs)`.
fn rewrite_ui_expr(expr: &mut Expr) {
    let mut rewriter = UiExprRewriter { local_muts: HashSet::new() };
    rewriter.visit_expr_mut(expr);
}

struct UiExprRewriter {
    local_muts: HashSet<String>,
}

impl VisitMut for UiExprRewriter {
    fn visit_local_mut(&mut self, local: &mut syn::Local) {
        if let Some(init) = &mut local.init {
            self.visit_expr_mut(&mut init.expr);
            if let Some((_, diverge)) = &mut init.diverge {
                self.visit_expr_mut(diverge);
            }
        }
        collect_mut_pat_idents(&local.pat, &mut self.local_muts);
    }

    fn visit_expr_closure_mut(&mut self, closure: &mut syn::ExprClosure) {
        if closure.capture.is_none() {
            closure.capture = Some(Token![move](closure.or1_token.span));
        }
        let saved = self.local_muts.clone();
        for pat in &closure.inputs {
            collect_mut_pat_idents(pat, &mut self.local_muts);
        }
        self.visit_expr_mut(&mut closure.body);
        self.local_muts = saved;
    }

    fn visit_expr_mut(&mut self, expr: &mut Expr) {
        if let Expr::Binary(bin) = expr {
            let helper = match bin.op {
                BinOp::AddAssign(_) => Some("signal_add_assign"),
                BinOp::SubAssign(_) => Some("signal_sub_assign"),
                BinOp::MulAssign(_) => Some("signal_mul_assign"),
                BinOp::DivAssign(_) => Some("signal_div_assign"),
                _ => None,
            };
            if let Some(helper_name) = helper
                && let Expr::Path(lhs) = &*bin.left
                && lhs.qself.is_none()
                && let Some(ident) = lhs.path.get_ident()
                && !self.local_muts.contains(&ident.to_string())
            {
                let mut rhs = (*bin.right).clone();
                self.visit_expr_mut(&mut rhs);
                let helper_ident = Ident::new(helper_name, bin.op.span());
                let ident_span = ident.span();
                let lhs_ref = quote_spanned! { ident_span => &#ident };
                let core = crate::core_crate();
                let call = quote_spanned! { bin.span() =>
                    #core::__macro::#helper_ident(#lhs_ref, #rhs)
                };
                if let Ok(parsed) = syn::parse2::<Expr>(call) {
                    *expr = parsed;
                    return;
                }
            }
        }
        visit_mut::visit_expr_mut(self, expr);
    }
}

fn collect_mut_pat_idents(pat: &Pat, out: &mut HashSet<String>) {
    match pat {
        Pat::Ident(pi) => {
            if pi.mutability.is_some() {
                out.insert(pi.ident.to_string());
            }
            if let Some((_, sub)) = &pi.subpat {
                collect_mut_pat_idents(sub, out);
            }
        }
        Pat::Tuple(t) => t.elems.iter().for_each(|p| collect_mut_pat_idents(p, out)),
        Pat::TupleStruct(t) => t.elems.iter().for_each(|p| collect_mut_pat_idents(p, out)),
        Pat::Struct(s) => s.fields.iter().for_each(|f| collect_mut_pat_idents(&f.pat, out)),
        Pat::Type(t) => collect_mut_pat_idents(&t.pat, out),
        _ => {}
    }
}

fn collect_pat_idents(pat: &Pat, out: &mut HashSet<String>) {
    match pat {
        Pat::Ident(pi) => {
            let name = pi.ident.to_string();
            // Skip PascalCase unit enum variants like `None` or `Pending`.
            if name.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c == '_') {
                out.insert(name);
            }
            if let Some((_, sub)) = &pi.subpat {
                collect_pat_idents(sub, out);
            }
        }
        Pat::Tuple(t) => t.elems.iter().for_each(|p| collect_pat_idents(p, out)),
        Pat::TupleStruct(t) => t.elems.iter().for_each(|p| collect_pat_idents(p, out)),
        Pat::Struct(s) => s.fields.iter().for_each(|f| collect_pat_idents(&f.pat, out)),
        Pat::Reference(r) => collect_pat_idents(&r.pat, out),
        Pat::Or(o) => o.cases.iter().for_each(|p| collect_pat_idents(p, out)),
        Pat::Type(t) => collect_pat_idents(&t.pat, out),
        Pat::Paren(p) => collect_pat_idents(&p.pat, out),
        Pat::Slice(s) => s.elems.iter().for_each(|p| collect_pat_idents(p, out)),
        _ => {}
    }
}

fn collect_free_idents_in_expr(expr: &Expr) -> HashSet<String> {
    struct Collector {
        bound: Vec<HashSet<String>>,
        free: HashSet<String>,
    }
    impl Collector {
        fn is_bound(&self, name: &str) -> bool {
            self.bound.iter().any(|s| s.contains(name))
        }
        fn visit_expr(&mut self, expr: &Expr) {
            match expr {
                Expr::Path(ep) if ep.qself.is_none() => {
                    if let Some(ident) = ep.path.get_ident() {
                        let name = ident.to_string();
                        if !self.is_bound(&name) {
                            self.free.insert(name);
                        }
                    }
                }
                Expr::Closure(c) => {
                    let mut scope = HashSet::new();
                    for pat in &c.inputs {
                        collect_pat_idents(pat, &mut scope);
                    }
                    self.bound.push(scope);
                    self.visit_expr(&c.body);
                    self.bound.pop();
                }
                Expr::Block(b) => self.visit_block(&b.block),
                Expr::Call(c) => {
                    self.visit_expr(&c.func);
                    c.args.iter().for_each(|a| self.visit_expr(a));
                }
                Expr::MethodCall(m) => {
                    self.visit_expr(&m.receiver);
                    m.args.iter().for_each(|a| self.visit_expr(a));
                }
                Expr::Field(f) => self.visit_expr(&f.base),
                Expr::Index(i) => {
                    self.visit_expr(&i.expr);
                    self.visit_expr(&i.index);
                }
                Expr::Binary(b) => {
                    self.visit_expr(&b.left);
                    self.visit_expr(&b.right);
                }
                Expr::Unary(u) => self.visit_expr(&u.expr),
                Expr::Reference(r) => self.visit_expr(&r.expr),
                Expr::Cast(c) => self.visit_expr(&c.expr),
                Expr::Paren(p) => self.visit_expr(&p.expr),
                Expr::Tuple(t) => t.elems.iter().for_each(|e| self.visit_expr(e)),
                Expr::Array(a) => a.elems.iter().for_each(|e| self.visit_expr(e)),
                Expr::If(i) => {
                    self.visit_expr(&i.cond);
                    self.visit_block(&i.then_branch);
                    if let Some((_, e)) = &i.else_branch {
                        self.visit_expr(e);
                    }
                }
                Expr::Let(l) => {
                    self.visit_expr(&l.expr);
                    let mut scope = HashSet::new();
                    collect_pat_idents(&l.pat, &mut scope);
                    if let Some(top) = self.bound.last_mut() {
                        top.extend(scope);
                    }
                }
                Expr::Match(m) => {
                    self.visit_expr(&m.expr);
                    for arm in &m.arms {
                        let mut scope = HashSet::new();
                        collect_pat_idents(&arm.pat, &mut scope);
                        self.bound.push(scope);
                        if let Some((_, g)) = &arm.guard {
                            self.visit_expr(g);
                        }
                        self.visit_expr(&arm.body);
                        self.bound.pop();
                    }
                }
                Expr::Struct(s) => {
                    s.fields.iter().for_each(|f| self.visit_expr(&f.expr));
                    if let Some(r) = &s.rest {
                        self.visit_expr(r);
                    }
                }
                Expr::Assign(a) => {
                    self.visit_expr(&a.left);
                    self.visit_expr(&a.right);
                }
                Expr::Range(r) => {
                    if let Some(s) = &r.start {
                        self.visit_expr(s);
                    }
                    if let Some(e) = &r.end {
                        self.visit_expr(e);
                    }
                }
                Expr::Return(r) => {
                    if let Some(e) = &r.expr {
                        self.visit_expr(e);
                    }
                }
                Expr::Macro(m) => {
                    collect_free_idents_in_tokens(&m.mac.tokens, &mut self.free);
                }
                _ => {}
            }
        }
        fn visit_block(&mut self, block: &syn::Block) {
            self.bound.push(HashSet::new());
            for stmt in &block.stmts {
                match stmt {
                    syn::Stmt::Local(l) => {
                        if let Some(init) = &l.init {
                            self.visit_expr(&init.expr);
                            if let Some((_, d)) = &init.diverge {
                                self.visit_expr(d);
                            }
                        }
                        if let Some(top) = self.bound.last_mut() {
                            collect_pat_idents(&l.pat, top);
                        }
                    }
                    syn::Stmt::Expr(e, _) => self.visit_expr(e),
                    syn::Stmt::Macro(m) => {
                        collect_free_idents_in_tokens(&m.mac.tokens, &mut self.free);
                    }
                    syn::Stmt::Item(_) => {}
                }
            }
            self.bound.pop();
        }
    }

    let mut c = Collector { bound: Vec::new(), free: HashSet::new() };
    c.visit_expr(expr);
    c.free
}

fn collect_free_idents_in_tokens(tokens: &TokenStream, out: &mut HashSet<String>) {
    for tt in tokens.clone() {
        match tt {
            proc_macro2::TokenTree::Ident(id) => {
                out.insert(id.to_string());
            }
            proc_macro2::TokenTree::Group(g) => {
                collect_free_idents_in_tokens(&g.stream(), out);
            }
            _ => {}
        }
    }
}

fn wrap_closure_with_clones(
    body: TokenStream,
    used: &HashSet<String>,
    clones: &HashSet<String>,
) -> TokenStream {
    let mut to_clone: Vec<&String> = used.iter().filter(|name| clones.contains(*name)).collect();
    if to_clone.is_empty() {
        return quote! { move || { #body } };
    }
    to_clone.sort();
    let outer_lets = to_clone.iter().map(|name| {
        let ident = Ident::new(name, Span::call_site());
        quote! { let #ident = ::core::clone::Clone::clone(&#ident); }
    });
    let inner_lets = to_clone.iter().map(|name| {
        let ident = Ident::new(name, Span::call_site());
        quote! { let #ident = ::core::clone::Clone::clone(&#ident); }
    });
    quote! {
        {
            #(#outer_lets)*
            move || {
                #(#inner_lets)*
                #body
            }
        }
    }
}

fn wrap_with_clones(
    tokens: TokenStream,
    used: &HashSet<String>,
    clones: &HashSet<String>,
) -> TokenStream {
    let mut to_clone: Vec<&String> = used.iter().filter(|name| clones.contains(*name)).collect();
    if to_clone.is_empty() {
        return tokens;
    }
    to_clone.sort();
    let lets = to_clone.into_iter().map(|name| {
        let ident = Ident::new(name, Span::call_site());
        quote! { let #ident = ::core::clone::Clone::clone(&#ident); }
    });
    quote! {
        {
            #(#lets)*
            #tokens
        }
    }
}
