//! Derive macros for the YDB Rust SDK.
//!
//! Prefer importing [`YdbEnum`] via `kisloydb`: `use kisloydb::YdbEnum`.

use darling::ast::NestedMeta;
use proc_macro::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Expr, Fields, Ident, Lit, Meta, parse_macro_input};

/// Derive [`From`] / [`TryFrom`] between a unit enum and `kisloydb::Value`.
///
/// # Container attributes (`#[ydb(...)]`)
///
/// | Attribute | Meaning |
/// |-----------|---------|
/// | `repr = "text"` | Store as `Value::Text` (default) |
/// | `repr = "int32"` | Store as `Value::Int32` |
/// | `rename_all = "..."` | Transform variant names (text mode) |
/// | `crate = "path"` | Path to the SDK crate (default `::kisloydb`) |
///
/// `rename_all` values: `snake_case`, `camelCase`, `PascalCase`,
/// `SCREAMING_SNAKE_CASE`, `kebab-case`, `lowercase`, `UPPERCASE`.
///
/// # Variant attributes
///
/// | Attribute | Meaning |
/// |-----------|---------|
/// | `rename = "..."` | Exact wire string (text) or overrides `rename_all` |
/// | `alias = "..."` | Extra accepted string when decoding (repeatable) |
/// | `value = N` | Explicit `Int32` discriminant (`repr = "int32"`) |
///
/// For `int32`, you may also use Rust discriminants (`Variant = 1`).
#[proc_macro_derive(YdbEnum, attributes(ydb))]
pub fn derive_ydb_enum(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand_ydb_enum(&input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Repr {
    Text,
    Int32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum RenameAll {
    #[default]
    None,
    Snake,
    Camel,
    Pascal,
    ScreamingSnake,
    Kebab,
    Lower,
    Upper,
}

impl RenameAll {
    fn parse(raw: &str) -> syn::Result<Self> {
        Ok(match raw {
            "none" | "identity" => Self::None,
            "snake_case" => Self::Snake,
            "camelCase" => Self::Camel,
            "PascalCase" => Self::Pascal,
            "SCREAMING_SNAKE_CASE" => Self::ScreamingSnake,
            "kebab-case" => Self::Kebab,
            "lowercase" => Self::Lower,
            "UPPERCASE" => Self::Upper,
            other => {
                return Err(syn::Error::new(
                    proc_macro2::Span::call_site(),
                    format!(
                        "unsupported rename_all = \"{other}\"; expected snake_case, camelCase, \
                         PascalCase, SCREAMING_SNAKE_CASE, kebab-case, lowercase, UPPERCASE, none"
                    ),
                ));
            }
        })
    }

    fn apply(self, ident: &str) -> String {
        match self {
            Self::None | Self::Pascal => to_pascal_like(ident),
            Self::Snake => to_snake_case(ident),
            Self::Camel => to_camel_case(ident),
            Self::ScreamingSnake => to_snake_case(ident).to_ascii_uppercase(),
            Self::Kebab => to_snake_case(ident).replace('_', "-"),
            Self::Lower => ident.to_ascii_lowercase(),
            Self::Upper => ident.to_ascii_uppercase(),
        }
    }
}

/// For `None`/`PascalCase`, keep the Rust ident as written (already PascalCase for enums).
fn to_pascal_like(ident: &str) -> String {
    ident.to_string()
}

fn split_words(ident: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for (i, ch) in ident.chars().enumerate() {
        if ch == '_' || ch == '-' {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            continue;
        }
        if ch.is_ascii_uppercase()
            && !current.is_empty()
            && current
                .chars()
                .last()
                .is_some_and(|prev| prev.is_ascii_lowercase() || prev.is_ascii_digit())
        {
            words.push(std::mem::take(&mut current));
        } else if ch.is_ascii_uppercase()
            && current
                .chars()
                .last()
                .is_some_and(|prev| prev.is_ascii_uppercase())
        {
            // acronym boundary: HTTPServer -> HTTP, Server
            let next_lower = ident
                .chars()
                .nth(i + 1)
                .is_some_and(|n| n.is_ascii_lowercase());
            if next_lower && current.len() > 1 {
                words.push(std::mem::take(&mut current));
            }
        }
        current.push(ch);
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn to_snake_case(ident: &str) -> String {
    split_words(ident)
        .into_iter()
        .map(|w| w.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join("_")
}

fn to_camel_case(ident: &str) -> String {
    let words = split_words(ident);
    let mut out = String::new();
    for (i, word) in words.into_iter().enumerate() {
        let lower = word.to_ascii_lowercase();
        if i == 0 {
            out.push_str(&lower);
        } else {
            let mut chars = lower.chars();
            if let Some(first) = chars.next() {
                out.push(first.to_ascii_uppercase());
                out.push_str(chars.as_str());
            }
        }
    }
    out
}

#[derive(Default)]
struct ContainerAttrs {
    repr: Option<Repr>,
    rename_all: RenameAll,
    crate_path: Option<syn::Path>,
}

#[derive(Default)]
struct VariantAttrs {
    rename: Option<String>,
    aliases: Vec<String>,
    value: Option<i32>,
}

fn parse_container_attrs(attrs: &[syn::Attribute]) -> syn::Result<ContainerAttrs> {
    let mut out = ContainerAttrs {
        rename_all: RenameAll::None,
        ..Default::default()
    };
    for attr in attrs {
        if !attr.path().is_ident("ydb") {
            continue;
        }
        let Meta::List(list) = &attr.meta else {
            return Err(syn::Error::new_spanned(attr, "expected #[ydb(...)]"));
        };
        let nested = NestedMeta::parse_meta_list(list.tokens.clone())?;
        for meta in nested {
            match meta {
                NestedMeta::Meta(Meta::NameValue(nv)) if nv.path.is_ident("repr") => {
                    let s = lit_str(&nv.value)?;
                    out.repr = Some(match s.as_str() {
                        "text" | "Text" => Repr::Text,
                        "int32" | "Int32" => Repr::Int32,
                        other => {
                            return Err(syn::Error::new_spanned(
                                &nv.value,
                                format!("unsupported repr = \"{other}\"; expected text or int32"),
                            ));
                        }
                    });
                }
                NestedMeta::Meta(Meta::NameValue(nv)) if nv.path.is_ident("rename_all") => {
                    out.rename_all = RenameAll::parse(&lit_str(&nv.value)?)?;
                }
                NestedMeta::Meta(Meta::NameValue(nv)) if nv.path.is_ident("crate") => {
                    let s = lit_str(&nv.value)?;
                    out.crate_path = Some(syn::parse_str(&s)?);
                }
                other => {
                    return Err(syn::Error::new_spanned(
                        other,
                        "unknown ydb container attribute; expected repr, rename_all, crate",
                    ));
                }
            }
        }
    }
    Ok(out)
}

fn parse_variant_attrs(attrs: &[syn::Attribute]) -> syn::Result<VariantAttrs> {
    let mut out = VariantAttrs::default();
    for attr in attrs {
        if !attr.path().is_ident("ydb") {
            continue;
        }
        let Meta::List(list) = &attr.meta else {
            return Err(syn::Error::new_spanned(attr, "expected #[ydb(...)]"));
        };
        let nested = NestedMeta::parse_meta_list(list.tokens.clone())?;
        for meta in nested {
            match meta {
                NestedMeta::Meta(Meta::NameValue(nv)) if nv.path.is_ident("rename") => {
                    out.rename = Some(lit_str(&nv.value)?);
                }
                NestedMeta::Meta(Meta::NameValue(nv)) if nv.path.is_ident("alias") => {
                    out.aliases.push(lit_str(&nv.value)?);
                }
                NestedMeta::Meta(Meta::NameValue(nv)) if nv.path.is_ident("value") => {
                    out.value = Some(lit_i32(&nv.value)?);
                }
                other => {
                    return Err(syn::Error::new_spanned(
                        other,
                        "unknown ydb variant attribute; expected rename, alias, value",
                    ));
                }
            }
        }
    }
    Ok(out)
}

fn lit_str(expr: &Expr) -> syn::Result<String> {
    match expr {
        Expr::Lit(syn::ExprLit {
            lit: Lit::Str(s), ..
        }) => Ok(s.value()),
        _ => Err(syn::Error::new_spanned(expr, "expected string literal")),
    }
}

fn lit_i32(expr: &Expr) -> syn::Result<i32> {
    match expr {
        Expr::Lit(syn::ExprLit {
            lit: Lit::Int(i), ..
        }) => i.base10_parse(),
        Expr::Unary(syn::ExprUnary {
            op: syn::UnOp::Neg(_),
            expr,
            ..
        }) => match expr.as_ref() {
            Expr::Lit(syn::ExprLit {
                lit: Lit::Int(i), ..
            }) => Ok(-i.base10_parse::<i32>()?),
            _ => Err(syn::Error::new_spanned(expr, "expected integer literal")),
        },
        _ => Err(syn::Error::new_spanned(expr, "expected integer literal")),
    }
}

struct VariantInfo {
    ident: Ident,
    wire: String,
    aliases: Vec<String>,
    int_value: Option<i32>,
}

fn expand_ydb_enum(input: &DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    let enum_ident = &input.ident;
    let data = match &input.data {
        Data::Enum(data) => data,
        _ => {
            return Err(syn::Error::new_spanned(
                input,
                "YdbEnum can only be derived for enums",
            ));
        }
    };

    let container = parse_container_attrs(&input.attrs)?;
    let repr = container.repr.unwrap_or(Repr::Text);
    let ydb_crate = container
        .crate_path
        .unwrap_or_else(|| syn::parse_quote!(::kisloydb));

    let mut variants = Vec::new();
    let mut next_auto = 0i32;
    for variant in &data.variants {
        if !matches!(variant.fields, Fields::Unit) {
            return Err(syn::Error::new_spanned(
                &variant.ident,
                "YdbEnum only supports unit variants",
            ));
        }
        let v_attrs = parse_variant_attrs(&variant.attrs)?;
        let name = variant.ident.to_string();
        let wire = v_attrs
            .rename
            .clone()
            .unwrap_or_else(|| container.rename_all.apply(&name));

        let int_value = match repr {
            Repr::Text => None,
            Repr::Int32 => {
                let v = if let Some(v) = v_attrs.value {
                    v
                } else if let Some((_, expr)) = &variant.discriminant {
                    lit_i32(expr)?
                } else {
                    let v = next_auto;
                    next_auto += 1;
                    v
                };
                next_auto = next_auto.max(v.saturating_add(1));
                Some(v)
            }
        };

        variants.push(VariantInfo {
            ident: variant.ident.clone(),
            wire,
            aliases: v_attrs.aliases,
            int_value,
        });
    }

    if variants.is_empty() {
        return Err(syn::Error::new_spanned(
            enum_ident,
            "YdbEnum requires at least one variant",
        ));
    }

    match repr {
        Repr::Text => expand_text(enum_ident, &ydb_crate, &variants),
        Repr::Int32 => expand_int32(enum_ident, &ydb_crate, &variants),
    }
}

fn expand_text(
    enum_ident: &Ident,
    ydb_crate: &syn::Path,
    variants: &[VariantInfo],
) -> syn::Result<proc_macro2::TokenStream> {
    let from_arms = variants.iter().map(|v| {
        let ident = &v.ident;
        let wire = &v.wire;
        quote! { #enum_ident::#ident => #ydb_crate::Value::Text(#wire.to_string()) }
    });

    let try_arms = variants.iter().flat_map(|v| {
        let ident = &v.ident;
        let names = std::iter::once(v.wire.as_str()).chain(v.aliases.iter().map(String::as_str));
        names.map(move |name| {
            quote! { #name => Ok(#enum_ident::#ident), }
        })
    });

    let enum_name = enum_ident.to_string();
    Ok(quote! {
        impl ::std::convert::From<#enum_ident> for #ydb_crate::Value {
            fn from(value: #enum_ident) -> Self {
                match value {
                    #(#from_arms,)*
                }
            }
        }

        impl ::std::convert::TryFrom<#ydb_crate::Value> for #enum_ident {
            type Error = #ydb_crate::YdbError;

            fn try_from(value: #ydb_crate::Value) -> ::std::result::Result<Self, Self::Error> {
                let text = match value {
                    #ydb_crate::Value::Text(s) => s,
                    #ydb_crate::Value::Optional(opt) => match opt.value {
                        Some(inner) => return <#enum_ident as ::std::convert::TryFrom<#ydb_crate::Value>>::try_from(inner),
                        None => {
                            return Err(#ydb_crate::YdbError::Convert(
                                "optional enum value is null".to_string(),
                            ));
                        }
                    },
                    other => {
                        return Err(#ydb_crate::YdbError::Convert(format!(
                            "expected Text for {}, got {}",
                            #enum_name,
                            other.kind_static()
                        )));
                    }
                };
                match text.as_str() {
                    #(#try_arms)*
                    _ => Err(#ydb_crate::YdbError::Convert(format!(
                        "unknown {} variant: {text}",
                        #enum_name,
                    ))),
                }
            }
        }
    })
}

fn expand_int32(
    enum_ident: &Ident,
    ydb_crate: &syn::Path,
    variants: &[VariantInfo],
) -> syn::Result<proc_macro2::TokenStream> {
    let from_arms = variants.iter().map(|v| {
        let ident = &v.ident;
        let value = v.int_value.expect("int32 variant has value");
        quote! { #enum_ident::#ident => #ydb_crate::Value::Int32(#value) }
    });

    let try_arms = variants.iter().map(|v| {
        let ident = &v.ident;
        let value = v.int_value.expect("int32 variant has value");
        quote! { #value => Ok(#enum_ident::#ident), }
    });

    let enum_name = enum_ident.to_string();
    Ok(quote! {
        impl ::std::convert::From<#enum_ident> for #ydb_crate::Value {
            fn from(value: #enum_ident) -> Self {
                match value {
                    #(#from_arms,)*
                }
            }
        }

        impl ::std::convert::TryFrom<#ydb_crate::Value> for #enum_ident {
            type Error = #ydb_crate::YdbError;

            fn try_from(value: #ydb_crate::Value) -> ::std::result::Result<Self, Self::Error> {
                let int = match value {
                    #ydb_crate::Value::Int32(i) => i,
                    #ydb_crate::Value::Int16(i) => i.into(),
                    #ydb_crate::Value::Int8(i) => i.into(),
                    #ydb_crate::Value::Uint8(i) => i.into(),
                    #ydb_crate::Value::Optional(opt) => match opt.value {
                        Some(inner) => return <#enum_ident as ::std::convert::TryFrom<#ydb_crate::Value>>::try_from(inner),
                        None => {
                            return Err(#ydb_crate::YdbError::Convert(
                                "optional enum value is null".to_string(),
                            ));
                        }
                    },
                    other => {
                        return Err(#ydb_crate::YdbError::Convert(format!(
                            "expected Int32 for {}, got {}",
                            #enum_name,
                            other.kind_static()
                        )));
                    }
                };
                match int {
                    #(#try_arms)*
                    _ => Err(#ydb_crate::YdbError::Convert(format!(
                        "unknown {} discriminant: {int}",
                        #enum_name,
                    ))),
                }
            }
        }
    })
}
