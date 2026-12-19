//! Give each check a zero-argument export accepted by Wasmcop's call grammar.

use proc_macro::TokenStream;
use quote::quote;
use std::sync::atomic::{AtomicUsize, Ordering};
use syn::{ItemFn, parse_macro_input};

/// Install the Wasmcop input hooks and panic handler in the driver crate.
#[proc_macro]
pub fn wasmcop(_: TokenStream) -> TokenStream {
    include_str!("wasmcop.rs").parse().unwrap()
}

#[proc_macro_attribute]
pub fn checkct(_: TokenStream, input: TokenStream) -> TokenStream {
    let mut function = parse_macro_input!(input as ItemFn);
    // Two macro expansions can have the same name in different modules.
    // Rust paths contain '::', which Wasmcop can't call. This number is
    // local to one driver compilation and is never persisted as a test ID.
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = function.sig.ident.to_string();
    let name = name.trim_start_matches("r#");
    let export = format!("__ctverify_probe_{id}_{name}");
    function.sig.abi = Some(syn::parse_quote!(extern "C"));
    quote! {
        #[unsafe(export_name = #export)]
        #function
    }
    .into()
}

include!("rng.rs");
