//! Expose only registered checks to the Callgrind runner.

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{ItemFn, parse_macro_input};

#[proc_macro_attribute]
pub fn checkct(_: TokenStream, input: TokenStream) -> TokenStream {
    let item = parse_macro_input!(input as ItemFn);
    let name = &item.sig.ident;
    let test = format_ident!("__ctverify_probe_{}", name);
    quote! {
        #item
        #[test]
        fn #test() {
            crate::sample(#name);
        }
    }
    .into()
}

include!("rng.rs");
