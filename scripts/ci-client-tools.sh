#!/usr/bin/env bash
# CI : outils du build du client GPUI (scripts/build-client.mjs).
# - rustup (préinstallé sur les runners GitHub et self-hostés, installé à la
#   volée sinon) ; la toolchain et la cible wasm viennent de
#   zra-gpui/rust-toolchain.toml ;
# - wasm-bindgen à la version exacte du crate de zra-gpui/Cargo.lock (sinon il
#   refuse le .wasm), installé seulement s'il manque ou diffère.
set -euo pipefail

if ! command -v rustup >/dev/null 2>&1; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
  echo "$HOME/.cargo/bin" >> "$GITHUB_PATH"
  export PATH="$HOME/.cargo/bin:$PATH"
fi

cd zra-gpui
# rustup ≥ 1.28 : `toolchain install` sans argument lit rust-toolchain.toml ;
# avant, `rustup show` l'installait d'office.
rustup toolchain install 2>/dev/null || rustup show

# Cargo.lock peut être en CRLF (checkout Windows).
version=$(tr -d '\r' < Cargo.lock | awk '/^name = "wasm-bindgen"$/ { getline; gsub(/version = |"/, ""); print; exit }')
if [ "$(wasm-bindgen --version 2>/dev/null || true)" != "wasm-bindgen $version" ]; then
  cargo install wasm-bindgen-cli --version "$version" --locked
fi
wasm-bindgen --version
