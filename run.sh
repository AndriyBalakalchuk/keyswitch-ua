#!/usr/bin/env bash
# Builds the Linux KeySwitch UA binary and starts it, passing arguments on: `./run.sh`, `./run.sh --diagnose`.
set -euo pipefail

project_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"

cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin"
if ! command -v cargo > /dev/null && [[ -x "$cargo_bin/cargo" ]]; then
    PATH="$cargo_bin:$PATH"
fi
if ! command -v cargo > /dev/null; then
    printf '%s\n' "Не знайдено cargo. Встановіть Rust через rustup (https://rustup.rs):" \
        "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" >&2
    exit 1
fi

missing=()
command -v cc > /dev/null || missing+=(build-essential)
pkg-config --exists gtk4 gtk4-x11 2> /dev/null || missing+=(libgtk-4-dev)
pkg-config --exists libadwaita-1 2> /dev/null || missing+=(libadwaita-1-dev)
if (( ${#missing[@]} > 0 )); then
    printf '%s\n' "Для збірки не вистачає пакетів. Встановіть їх:" "  sudo apt install ${missing[*]}" >&2
    exit 1
fi
if ! pkg-config --exists 'libadwaita-1 >= 1.5'; then
    printf 'Потрібна libadwaita 1.5 або новіша (Ubuntu 24.04+), встановлена %s.\n' \
        "$(pkg-config --modversion libadwaita-1)" >&2
    exit 1
fi

cd "$project_dir"
export KEYSWITCH_RESOURCES="$project_dir/resources"
exec cargo run --release -p ks-linux --bin keyswitch -- "$@"
