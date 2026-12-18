// Keep the generated PrivateRng and PublicRng implementations, including
// compatibility with multiple rand_core versions. Only the source of bytes
// changes between BINSEC and the sampling backends.
#[proc_macro]
pub fn rng(_: TokenStream) -> TokenStream {
    let source = include_str!("../../driver/src/rng.rs");
    let mut rng = syn::parse_file(source).expect("invalid cargo-checkct RNG template");
    let original = rng.items.len();
    rng.items.retain(|item| {
        !matches!(item, syn::Item::Fn(f) if f.sig.ident == "__checkct_private_rand"
            || f.sig.ident == "__checkct_public_rand")
    });
    if original - rng.items.len() != 2 {
        return quote!(compile_error!("expected both cargo-checkct RNG hooks");).into();
    }
    quote! {
        mod rng {
            #rng
            pub use crate::{__checkct_private_rand, __checkct_public_rand};
        }
    }
    .into()
}
