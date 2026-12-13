#!/usr/bin/env bash
set -euo pipefail

source_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
prefix="$HOME/.local"
uninstall=false
development=false
configure_path=true
while (($#)); do
    case "$1" in
        --prefix)
            (($# >= 2)) || { printf 'Missing --prefix directory.\n' >&2; exit 1; }
            prefix="$2"
            shift
            ;;
        --uninstall) uninstall=true ;;
        --dev) development=true ;;
        --no-path) configure_path=false ;;
        -h|--help)
            printf 'Usage: bash install.sh [--prefix DIR] [--dev] [--no-path] [--uninstall]\n'
            exit 0
            ;;
        *) printf 'Unknown option: %s\n' "$1" >&2; exit 1 ;;
    esac
    shift
done
[[ "$prefix" = /* && "$prefix" != / ]] || { printf 'Use an absolute installation prefix other than /.\n' >&2; exit 1; }
prefix=${prefix%/}
if [[ -d "$prefix" ]]; then prefix=$(cd -- "$prefix" && pwd -P); fi

gui="$source_dir/GimpPaletteConverter"
cli="$source_dir/GimpPaletteConverter-cli"
if [[ ! -f "$cli" ]]; then
    shopt -s nullglob
    candidates=("$source_dir"/GimpPaletteConverter-cli-v*-dev.*)
    if ((${#candidates[@]} == 1)); then
        cli=${candidates[0]}
        gui="$source_dir/GimpPaletteConverter${cli##*/GimpPaletteConverter-cli}"
        development=true
    fi
fi
folder=GimpPaletteConverter
command_name=GimpPaletteConverter-cli
gui_command=GimpPaletteConverter
if [[ "$development" = true ]]; then
    folder=GimpPaletteConverter-Dev
    command_name=GimpPaletteConverter-cli-dev
    gui_command=GimpPaletteConverter-dev
fi
app_dir="$prefix/share/$folder"
bin_dir="$prefix/bin"
[[ ! -L "$app_dir" ]] || { printf 'The application directory must not be a symbolic link.\n' >&2; exit 1; }

check_link() {
    local link="$1" target="$2"
    if [[ -L "$link" ]]; then
        [[ "$(readlink -- "$link")" = "$target" ]] || { printf 'Refusing to replace another command: %s\n' "$link" >&2; exit 1; }
    elif [[ -e "$link" ]]; then
        printf 'Refusing to replace another command: %s\n' "$link" >&2
        exit 1
    fi
}
check_link "$bin_dir/$command_name" "$app_dir/GimpPaletteConverter-cli"
check_link "$bin_dir/$gui_command" "$app_dir/GimpPaletteConverter"

if [[ "$uninstall" = true ]]; then
    for name in "$command_name" "$gui_command"; do
        [[ ! -L "$bin_dir/$name" ]] || rm -- "$bin_dir/$name"
    done
    for name in GimpPaletteConverter GimpPaletteConverter-cli; do
        [[ ! -f "$app_dir/$name" ]] || rm -- "$app_dir/$name"
    done
    if [[ -d "$app_dir" ]]; then rmdir -- "$app_dir" || true; fi
    printf 'Uninstalled %s. Settings and shared PATH configuration were kept.\n' "$folder"
    exit 0
fi

[[ -f "$gui" && -f "$cli" ]] || { printf 'Run install.sh beside the built GUI and CLI executables.\n' >&2; exit 1; }
mkdir -p -- "$app_dir" "$bin_dir"
app_dir=$(cd -- "$app_dir" && pwd -P)
bin_dir=$(cd -- "$bin_dir" && pwd -P)
temporary_dir=$(mktemp -d "$app_dir/.install-XXXXXX")
trap 'rm -f -- "$temporary_dir/GimpPaletteConverter" "$temporary_dir/GimpPaletteConverter-cli"; rmdir -- "$temporary_dir"' EXIT
install -m 755 -- "$gui" "$temporary_dir/GimpPaletteConverter"
install -m 755 -- "$cli" "$temporary_dir/GimpPaletteConverter-cli"
mv -f -- "$temporary_dir/GimpPaletteConverter" "$app_dir/GimpPaletteConverter"
mv -f -- "$temporary_dir/GimpPaletteConverter-cli" "$app_dir/GimpPaletteConverter-cli"
ln -sfn -- "$app_dir/GimpPaletteConverter-cli" "$bin_dir/$command_name"
ln -sfn -- "$app_dir/GimpPaletteConverter" "$bin_dir/$gui_command"

if [[ "$configure_path" = true && ":$PATH:" != *":$bin_dir:"* ]]; then
    if [[ "$prefix" != "$HOME/.local" ]]; then
        printf 'Custom prefix: add %s to PATH in your shell configuration.\n' "$bin_dir"
    else
        path_line='case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) export PATH="$HOME/.local/bin:$PATH";; esac'
        shell_name=${SHELL:-sh}
        case "${shell_name##*/}" in
            fish)
                fish_dir="${XDG_CONFIG_HOME:-$HOME/.config}/fish/conf.d"
                mkdir -p -- "$fish_dir"
                printf 'fish_add_path --path "$HOME/.local/bin"\n' > "$fish_dir/gimppaletteconverter-path.fish"
                ;;
            zsh)
                profile="${ZDOTDIR:-$HOME}/.zshrc"
                touch -- "$profile"
                if ! grep -Fqx -- "$path_line" "$profile"; then printf '\n%s\n' "$path_line" >> "$profile"; fi
                ;;
            *)
                profiles=("$HOME/.profile" "$HOME/.bashrc")
                if [[ -f "$HOME/.bash_profile" ]]; then
                    profiles+=("$HOME/.bash_profile")
                elif [[ -f "$HOME/.bash_login" ]]; then
                    profiles+=("$HOME/.bash_login")
                fi
                for profile in "${profiles[@]}"; do
                    touch -- "$profile"
                    if ! grep -Fqx -- "$path_line" "$profile"; then printf '\n%s\n' "$path_line" >> "$profile"; fi
                done
                ;;
        esac
    fi
fi
printf 'Installed %s in %s. Open a new terminal, then run: %s --help\n' "$folder" "$app_dir" "$command_name"
