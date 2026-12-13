#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

bin_dir=${AEROFILE_BIN_DIR:-"$HOME/.local/bin"}
data_dir=${XDG_DATA_HOME:-"$HOME/.local/share"}
target_dir=${CARGO_TARGET_DIR:-target}
binary="$bin_dir/aerofile"

if [[ $bin_dir != /* || $data_dir != /* || $binary == *[=$'\n\r\t']* ]]; then
    printf '%s\n' 'Use absolute install directories and keep the binary path free of = and control characters.' >&2
    exit 1
fi

case $# in
    0)
        cargo build --release --locked --bin aerofile --target-dir "$target_dir"
        source_binary="$target_dir/release/aerofile"
        ;;
    2)
        if [[ $1 != --prebuilt || ! -f $2 || ! -x $2 ]]; then
            printf '%s\n' 'Usage: install-local.sh [--prebuilt EXECUTABLE]' >&2
            exit 2
        fi
        source_binary=$2
        ;;
    *)
        printf '%s\n' 'Usage: install-local.sh [--prebuilt EXECUTABLE]' >&2
        exit 2
        ;;
esac

# Stage package files without putting the temporary root in the launcher.
bin_dir=${DESTDIR:-}$bin_dir
applications="${DESTDIR:-}$data_dir/applications"
icons="${DESTDIR:-}$data_dir/icons/hicolor/scalable/apps"
install -d -- "$bin_dir" "$applications" "$icons"
stage=$(mktemp -d "$bin_dir/.aerofile-install.XXXXXX")
trap 'rm -f -- "$stage/aerofile" "$stage/aerofile.desktop"; rmdir -- "$stage"' EXIT

# Desktop entries parse string escapes before decoding quoted Exec arguments.
quoted_binary=$(printf '%s' "$binary" | sed -e 's/\\/\\\\\\\\/g' -e 's/["$\x60]/\\\\&/g' -e 's/%/%%/g')
cat > "$stage/aerofile.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=AeroFile
Comment=Transfer files between nearby devices
Exec="$quoted_binary" %f
Icon=aerofile
Terminal=false
Categories=Network;FileTransfer;
DESKTOP

if command -v desktop-file-validate >/dev/null; then
    desktop-file-validate "$stage/aerofile.desktop"
fi

install -m 0755 -- "$source_binary" "$stage/aerofile"
mv -fT -- "$stage/aerofile" "${DESTDIR:-}$binary"
install -m 0644 -- assets/aerofile.svg "$icons/aerofile.svg"
install -m 0644 -- "$stage/aerofile.desktop" "$applications/aerofile.desktop"

if [[ -n ${DESTDIR:-} ]]; then
    printf 'Staged AeroFile at %s\n' "$DESTDIR$binary"
    exit 0
fi

printf 'Installed AeroFile at %s\nLaunch AeroFile from your application menu.\n' "$binary"
