# rust-krb5-src

[![crates.io](https://img.shields.io/crates/v/krb5-src.svg)](https://crates.io/crates/krb5-src)
[![CI](https://github.com/MaterializeInc/rust-krb5-src/workflows/CI/badge.svg)](https://github.com/MaterializeInc/rust-krb5-src/actions?query=workflow%3ACI+branch%3Amaster)
[![Rust Documentation](https://img.shields.io/badge/api-rustdoc-blue.svg)][docs]

Rust build system integration for [libkrb5], MIT's Kerberos implementation.

**[View documentation.][docs]**

## Installation

```toml
# Cargo.toml
[dependencies]
krb5-src = "0.3.4"
```

[libkrb5]: https://web.mit.edu/kerberos/
[docs]: https://docs.rs/krb5-src/0.3.4/krb5_src

## Reuse a local install across development checkouts

For native Unix dev builds with the default features, build once from this
checkout and copy the resulting install directory to a new, private path.
Run the following in a shell with `jq` installed.

```sh
unset KRB5_SRC_PREBUILT
prefix=$(mktemp -d "$HOME/.krb5-dev.XXXXXXXX")
out=$(cargo build --message-format=json | jq -r 'select(.reason == "build-script-executed" and (.package_id | contains("krb5-src"))) | .out_dir')
test -n "$out" && cp -R "$out/install" "$prefix/" && export KRB5_SRC_PREBUILT="$prefix/install"
```

Use the same environment variable for downstream builds. Keep the directory
immutable. Only use archives you built and trust. The build script checks the
MIT version, target and required files, not their provenance or ABI. Rebuild
after changing the source revision, SDK, toolchain or native build settings.
Unset the variable to resume source builds. Cross builds, release builds,
Windows and non-default features always build from source.
