#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
package_version=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml | head -n 1)
[[ -n "$package_version" ]] || { printf 'Package version was not found in Cargo.toml.\n' >&2; exit 1; }

release=false
include_source=false
while (($#)); do
    case "$1" in
        --release) release=true ;;
        --include-source) include_source=true ;;
        -h|--help)
            printf 'Usage: bash build.sh [--release] [--include-source]\n'
            exit 0
            ;;
        *)
            printf 'Unknown option: %s\nUsage: bash build.sh [--release] [--include-source]\n' "$1" >&2
            exit 1
            ;;
    esac
    shift
done

command -v tar >/dev/null || { printf 'Linux packaging requires tar.\n' >&2; exit 1; }

if [[ "$release" = true ]]; then
    export GPC_BUILD_CHANNEL=release
    output_dir=dist/release/linux
    output_name=GimpPaletteConverter
    cli_name=GimpPaletteConverter-cli
    build_version="$package_version"
else
    mkdir -p .build/dev-counters
    counter_path=".build/dev-counters/$package_version.txt"
    last_number=0
    if [[ -f "$counter_path" ]]; then
        previous=$(cat "$counter_path")
        [[ "$previous" =~ ^[0-9]+$ ]] || { printf 'Invalid development build counter.\n' >&2; exit 1; }
        last_number=$((10#$previous))
    fi
    for candidate in "dist/dev/$package_version-dev."* "dist/dev/GimpPaletteConverter-v$package_version-dev."* "dist/dev/GimpPaletteConverter-cli-v$package_version-dev."*; do
        [[ -e "$candidate" ]] || continue
        candidate_number=${candidate##*-dev.}
        candidate_number=${candidate_number%.exe}
        [[ "$candidate_number" =~ ^[0-9]+$ ]] || continue
        candidate_number=$((10#$candidate_number))
        if ((candidate_number > last_number)); then
            last_number=$candidate_number
        fi
    done
    number=$((last_number + 1))
    printf '%s' "$number" > "$counter_path"
    export GPC_BUILD_CHANNEL=dev
    export GPC_BUILD_NUMBER="$number"
    output_dir="dist/dev/$package_version-dev.$number/linux"
    output_name="GimpPaletteConverter-v$package_version-dev.$number"
    cli_name="GimpPaletteConverter-cli-v$package_version-dev.$number"
    build_version="$package_version-dev.$number"
fi

cargo build --release --locked
mkdir -p "$output_dir"
cp target/release/GimpPaletteConverter "$output_dir/$output_name"
cp target/release/GimpPaletteConverter-cli "$output_dir/$cli_name"
chmod +x "$output_dir/$output_name"
chmod +x "$output_dir/$cli_name"
cp install.sh "$output_dir/install.sh"
chmod +x "$output_dir/install.sh"
archive_name=GimpPaletteConverter-linux-x86_64.tar.gz
if [[ "$release" != true ]]; then
    archive_name="GimpPaletteConverter-v$build_version-linux-x86_64.tar.gz"
fi
temporary_archive=$(mktemp "$output_dir/.package-XXXXXX.tmp")
trap 'rm -f -- "$temporary_archive"' EXIT
tar -czf "$temporary_archive" -C "$output_dir" "$output_name" "$cli_name" install.sh
mv -f -- "$temporary_archive" "$output_dir/$archive_name"
trap - EXIT
printf 'Linux archive: %s/%s\n' "$output_dir" "$archive_name"
if [[ "$include_source" = true ]]; then
    source_archive="$output_dir/GimpPaletteConverter-v$build_version-source.tar.gz"
    temporary_archive=$(mktemp "$output_dir/.source-XXXXXX.tmp")
    trap 'rm -f -- "$temporary_archive"' EXIT
    tar -czf "$temporary_archive" \
        --exclude=.git --exclude=target --exclude=dist --exclude=archive \
        --exclude=.build --exclude=__pycache__ --exclude='*.pdb' \
        --exclude='*.tmp' --exclude=.DS_Store --exclude=Thumbs.db .
    mv -f -- "$temporary_archive" "$source_archive"
    trap - EXIT
    printf 'Source archive: %s\n' "$source_archive"
fi
printf 'Built %s/%s\n' "$output_dir" "$output_name"
