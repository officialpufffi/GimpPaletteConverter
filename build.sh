#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
package_version=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml | head -n 1)
[[ -n "$package_version" ]] || { printf 'Package version was not found in Cargo.toml.\n' >&2; exit 1; }

release=false
include_source=false
dev_build_number=''
while (($#)); do
    case "$1" in
        --release) release=true ;;
        --include-source) include_source=true ;;
        --dev-build-number)
            [[ "${2:-}" =~ ^[1-9][0-9]*$ ]] || { printf 'Invalid development build number.\n' >&2; exit 1; }
            dev_build_number=$2
            shift
            ;;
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

assert_dev_paths() {
    local candidate
    for candidate in dist dist/dev dist/dev/archive "dist/dev/archive/$package_version"; do
        [[ ! -L "$candidate" ]] || { printf 'Build paths must not use symbolic links: %s\n' "$candidate" >&2; exit 1; }
    done
}

archive_dev_builds() {
    assert_dev_paths
    local candidate version destination index
    local -a sources=() destinations=()
    for candidate in dist/dev/*; do
        [[ -d "$candidate" ]] || continue
        [[ "${candidate##*/}" =~ ^([0-9]+\.[0-9]+\.[0-9]+)-dev\.([1-9][0-9]*)$ ]] || continue
        version=${BASH_REMATCH[1]}
        [[ "$version" != "$package_version" ]] || continue
        destination="dist/dev/archive/$version/${candidate##*/}"
        [[ ! -L "$candidate" && ! -L "dist/dev/archive/$version" ]] || { printf 'Archive paths must not use symbolic links.\n' >&2; exit 1; }
        [[ ! -e "$destination" && ! -L "$destination" ]] || { printf 'Archive destination already exists; nothing was overwritten: %s\n' "$destination" >&2; exit 1; }
        sources+=("$candidate")
        destinations+=("$destination")
    done
    for index in "${!sources[@]}"; do
        candidate=${sources[index]}
        destination=${destinations[index]}
        mkdir -p -- "${destination%/*}"
        mv -T -n -- "$candidate" "$destination"
        [[ ! -e "$candidate" ]] || { printf 'Could not archive %s without overwriting existing files.\n' "$candidate" >&2; exit 1; }
        printf 'Archived: %s\n' "$destination"
    done
}

publish_release() {
    local current=dist/release/linux previous='' candidate destination='' number=2
    for candidate in dist dist/release dist/release/archive "$current"; do
        [[ ! -L "$candidate" ]] || { printf 'Release paths must not use symbolic links: %s\n' "$candidate" >&2; exit 1; }
    done
    if [[ -d "$current" ]]; then
        if [[ -f "$current/build-version.txt" ]]; then previous=$(cat "$current/build-version.txt"); fi
        if [[ -z "$previous" ]]; then
            for candidate in "$current"/GimpPaletteConverter-v*; do
                if [[ "${candidate##*/}" =~ ^GimpPaletteConverter-v([0-9]+\.[0-9]+\.[0-9]+)- ]]; then previous=${BASH_REMATCH[1]}; break; fi
            done
        fi
        [[ "$previous" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || previous="unversioned-$(date +%Y%m%d-%H%M%S)"
        [[ ! -L "dist/release/archive/$previous" ]] || { printf 'Archive path must not use symbolic links.\n' >&2; exit 1; }
        destination="dist/release/archive/$previous/linux"
        while [[ -e "$destination" || -L "$destination" ]]; do destination="dist/release/archive/$previous/linux-$number"; number=$((number + 1)); done
        mkdir -p -- "${destination%/*}"
        mv -T -- "$current" "$destination"
    fi
    mkdir -p dist/release
    if ! mv -T -- "$output_dir" "$current"; then
        if [[ -n "$destination" && ! -e "$current" ]]; then mv -T -- "$destination" "$current"; fi
        return 1
    fi
    [[ -z "$destination" ]] || printf 'Archived: %s\n' "$destination"
    output_dir=$current
}

if [[ "$release" = true ]]; then
    export GPC_BUILD_CHANNEL=release
    [[ ! -L .build && ! -L .build/release-output ]] || { printf 'Release staging paths must not use symbolic links.\n' >&2; exit 1; }
    mkdir -p .build/release-output
    output_dir=$(mktemp -d .build/release-output/linux-XXXXXX)
    output_name=GimpPaletteConverter
    cli_name=GimpPaletteConverter-cli
    build_version="$package_version"
else
    assert_dev_paths
    mkdir -p .build/dev-counters
    counter_path=".build/dev-counters/$package_version.txt"
    last_number=0
    if [[ -f "$counter_path" ]]; then
        previous=$(cat "$counter_path")
        [[ "$previous" =~ ^[0-9]+$ ]] || { printf 'Invalid development build counter.\n' >&2; exit 1; }
        last_number=$((10#$previous))
    fi
    for candidate in "dist/dev/$package_version-dev."* "dist/dev/GimpPaletteConverter-v$package_version-dev."* "dist/dev/GimpPaletteConverter-cli-v$package_version-dev."* "dist/dev/archive/$package_version/$package_version-dev."*; do
        [[ -e "$candidate" ]] || continue
        candidate_number=${candidate##*-dev.}
        candidate_number=${candidate_number%.exe}
        [[ "$candidate_number" =~ ^[0-9]+$ ]] || continue
        candidate_number=$((10#$candidate_number))
        if ((candidate_number > last_number)); then
            last_number=$candidate_number
        fi
    done
    number=${dev_build_number:-$((last_number + 1))}
    if [[ -z "$dev_build_number" ]]; then printf '%s' "$number" > "$counter_path"; fi
    export GPC_BUILD_CHANNEL=dev
    export GPC_BUILD_NUMBER="$number"
    output_dir="dist/dev/$package_version-dev.$number/linux"
    [[ -z "$dev_build_number" || ! -e "$output_dir" ]] || { printf 'Development output already exists: %s\n' "$output_dir" >&2; exit 1; }
    output_name="GimpPaletteConverter-v$package_version-dev.$number"
    cli_name="GimpPaletteConverter-cli-v$package_version-dev.$number"
    build_version="$package_version-dev.$number"
fi

cargo build --release --locked
mkdir -p "$output_dir"
cp "${CARGO_TARGET_DIR:-target}/release/GimpPaletteConverter" "$output_dir/$output_name"
cp "${CARGO_TARGET_DIR:-target}/release/GimpPaletteConverter-cli" "$output_dir/$cli_name"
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
        --exclude=.build --exclude=__pycache__ --exclude=ROADMAP.md --exclude=build-local.ps1 --exclude='*.local.ps1' --exclude='*.pdb' \
        --exclude='*.tmp' --exclude=.DS_Store --exclude=Thumbs.db .
    mv -f -- "$temporary_archive" "$source_archive"
    trap - EXIT
    printf 'Source archive: %s\n' "$source_archive"
fi
if [[ "$release" = true ]]; then
    printf '%s\n' "$package_version" > "$output_dir/build-version.txt"
    publish_release
    printf 'Release: %s\n' "$output_dir"
else
    if [[ "${GPC_SKIP_DEV_ARCHIVE:-0}" != 1 ]]; then archive_dev_builds; fi
fi
printf 'Built %s/%s\n' "$output_dir" "$output_name"
