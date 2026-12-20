#!/usr/bin/env bash
# Run Verus deductive proofs over rust/cx_core (zero Cargo dependencies; cfg(verus_keep_ghost)).
# Uses $VERUS_BIN if set; otherwise fetches the pinned x86_64-linux Verus release (SHA-256 checked)
# and ensures its matching rustup toolchain is installed.
set -euo pipefail
cd "$(dirname "$0")/.."

VERUS_VERSION="0.2026.11.29.f823b28"
VERUS_TOOLCHAIN="1.100.0-x86_64-unknown-linux-gnu"
VERUS_ZIP_SHA256="1cb9ec46bb68674a46697f1abb50b2471eda7bd91604cc5fca616821678acb16"
VERUS_URL="https://github.com/verus-lang/verus/releases/download/release/${VERUS_VERSION}/verus-${VERUS_VERSION}-x86-linux.zip"

ensure_toolchain() {
  if ! command -v rustup >/dev/null 2>&1 && command -v nix >/dev/null 2>&1; then
    local rustup_out
    rustup_out=$(nix --extra-experimental-features nix-command build --no-link --print-out-paths -f . pkgs.rustup) || true
    if [ -n "$rustup_out" ] && [ -x "${rustup_out}/bin/rustup" ]; then
      export PATH="${PATH}:${rustup_out}/bin"
    fi
  fi
  if ! command -v rustup >/dev/null 2>&1; then
    echo "!! verify-verus: rustup not found in PATH (needed for ${VERUS_TOOLCHAIN})" >&2
    exit 1
  fi
  if ! rustup toolchain list | grep -qF "${VERUS_TOOLCHAIN}"; then
    echo ">> verify-verus: installing rustup toolchain ${VERUS_TOOLCHAIN}..."
    rustup toolchain install "${VERUS_TOOLCHAIN}" --profile minimal --no-self-update
  fi
}

verus_bin="${VERUS_BIN:-}"
if [ -z "$verus_bin" ]; then
  cache_root="${XDG_CACHE_HOME:-$HOME/.cache}"
  mkdir -p -m 700 "$cache_root"
  verus_dir="${VERUS_DIR:-${cache_root}/cx-verus-${VERUS_VERSION}}"
  verus_bin="${verus_dir}/verus-x86-linux/verus"
  verus_stamp="${verus_dir}/.verus-bin.sha256"
  if [ ! -x "$verus_bin" ] || [ ! -f "$verus_stamp" ] || ! sha256sum -c "$verus_stamp" >/dev/null 2>&1; then
    rm -rf "$verus_dir"
    mkdir -p -m 700 "$verus_dir"
    chmod 700 "$verus_dir"
    zip_path="${verus_dir}/verus.zip"
    echo ">> verify-verus: fetching Verus ${VERUS_VERSION}..."
    curl -fsSL -o "$zip_path" "$VERUS_URL"
    printf '%s  %s\n' "$VERUS_ZIP_SHA256" "$zip_path" | sha256sum -c - >/dev/null
    unzip -q -o "$zip_path" -d "$verus_dir"
    rm -f "$zip_path"
    sha256sum "$verus_bin" > "$verus_stamp"
  fi
fi

ensure_toolchain

echo ">> verify-verus: verifying rust/cx_core/src/lib.rs..."
"$verus_bin" --triggers-mode silent --crate-type=lib --edition=2024 rust/cx_core/src/lib.rs "$@"
