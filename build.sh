#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

case "${1:-}" in
    --release)
        export GPC_BUILD_CHANNEL=release
        output_dir=dist/release
        output_name=GimpPaletteConverter
        cli_name=GimpPaletteConverter-cli
        ;;
    "")
        mkdir -p .build
        number=1
        if [[ -f .build/dev-counter.txt ]]; then
            previous=$(cat .build/dev-counter.txt)
            [[ "$previous" =~ ^[0-9]+$ ]] || { printf 'Invalid development build counter.\n' >&2; exit 1; }
            number=$((10#$previous + 1))
        fi
        printf '%s' "$number" > .build/dev-counter.txt
        export GPC_BUILD_CHANNEL=dev
        export GPC_BUILD_NUMBER="$number"
        output_dir=dist/dev
        output_name="GimpPaletteConverter-dev.$number"
        cli_name="GimpPaletteConverter-cli-dev.$number"
        ;;
    *)
        printf 'Usage: bash build.sh [--release]\n' >&2
        exit 1
        ;;
esac

cargo build --release --locked
mkdir -p "$output_dir"
cp target/release/GimpPaletteConverter "$output_dir/$output_name"
cp target/release/GimpPaletteConverter-cli "$output_dir/$cli_name"
chmod +x "$output_dir/$output_name"
chmod +x "$output_dir/$cli_name"
printf 'Built %s/%s\n' "$output_dir" "$output_name"
