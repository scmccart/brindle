#!/bin/sh
# Removes what install.sh, or a release's one-command install.sh
# (scripts/get.sh), installed for PREFIX: the launcher entry and icons,
# brindle, the helper beside it and this script's installed copy. PREFIX
# defaults to the prefix this copy is installed in ($PREFIX/share/brindle/),
# and otherwise to ~/.local. Your config in ~/.config/brindle is kept.
#
# Quit Brindle first. The terminal server is stopped, which ends its sessions,
# so with any running it asks first.
#
#   scripts/uninstall.sh
#   scripts/uninstall.sh --force         # end running sessions without asking
#   scripts/uninstall.sh --keep-server   # leave the server and its sessions running
#   PREFIX=/usr/local scripts/uninstall.sh
set -eu

die() {
    echo "uninstall.sh: $*" >&2
    exit 1
}

force=
keep=
for arg in "$@"; do
    case $arg in
        --force) force=1 ;;
        --keep-server) keep=1 ;;
        *) die "unknown option '$arg' (--force, --keep-server)" ;;
    esac
done

self=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
if [ -z "${PREFIX:-}" ]; then
    case $self in
        */share/brindle/uninstall.sh)
            PREFIX=${self%/share/brindle/uninstall.sh}
            [ -n "$PREFIX" ] || PREFIX=/
            ;;
        *) PREFIX=$HOME/.local ;;
    esac
fi
case $PREFIX in
    /*) ;;
    *) PREFIX=$(pwd)/$PREFIX ;;
esac
bin=$PREFIX/bin/brindle

writable() {
    d=$1
    while [ ! -e "$d" ]; do d=$(dirname "$d"); done
    [ -w "$d" ]
}
if writable "$PREFIX/bin" && writable "$PREFIX/share"; then sudo=; else sudo=sudo; fi

# Whether process directory $1 is a tray (the tray runs brindle too).
is_tray() {
    tr '\0' '\n' 2>/dev/null < "$1/cmdline" | grep -qx -e --tray
}

brindle_running() {
    [ -d "$PREFIX/bin" ] || return 1
    real=$(cd "$PREFIX/bin" && pwd -P)/brindle
    for p in /proc/[0-9]*; do
        exe=$(readlink "$p/exe" 2>/dev/null) || continue
        case $exe in
            "$real" | "$real (deleted)") is_tray "$p" || return 0 ;;
        esac
    done
    return 1
}

# Whether a tray for this server directory runs.
tray_running() {
    for p in /proc/[0-9]*; do
        case $(readlink "$p/exe" 2>/dev/null) in
            */brindle | */"brindle (deleted)") ;;
            *) continue ;;
        esac
        is_tray "$p" || continue
        dir=$(tr '\0' '\n' 2>/dev/null < "$p/environ" | sed -n 's/^BRINDLE_SERVER_DIR=//p') || continue
        [ "$dir" = "${BRINDLE_SERVER_DIR:-}" ] && return 0
    done
    return 1
}

confirm() {
    [ -n "$force" ] && return 0
    if [ "$1" -eq 1 ]; then what='1 session'; else what="$1 sessions"; fi
    if ! (: < /dev/tty) 2>/dev/null; then
        die "$what still running, and there is no terminal to ask on; nothing was removed. --force ends them, --keep-server leaves them running"
    fi
    printf 'Uninstalling stops the terminal server and ends %s running in it. Continue? [y/N] ' "$what" > /dev/tty
    answer=
    read -r answer < /dev/tty || true
    case $answer in
        y | Y | yes | YES | Yes) ;;
        *) die "cancelled; nothing was removed" ;;
    esac
}

stop_server() {
    helper=
    for name in brindle-remote-linux-x86_64 brindle-remote; do
        if [ -x "$PREFIX/bin/$name" ]; then
            helper=$PREFIX/bin/$name
            break
        fi
    done
    if [ -z "$helper" ]; then
        echo "uninstall.sh: no helper in $PREFIX/bin, so a terminal server that is running wasn't stopped" >&2
        return 0
    fi
    listed=$("$helper" list) || die "can't ask the terminal server for its sessions; nothing was removed. --keep-server uninstalls without stopping it"
    if [ -n "$listed" ]; then
        confirm "$(printf '%s\n' "$listed" | wc -l)"
    fi
    "$helper" stop || die "brindle-remote stop failed; nothing was removed. --keep-server uninstalls without stopping the server"
    # The tray exits by itself once it has found no server for 15 s.
    waited=0
    while tray_running; do
        if [ "$waited" -ge 25 ]; then
            echo "uninstall.sh: the tray is still running; it exits once it finds no server" >&2
            break
        fi
        sleep 1
        waited=$((waited + 1))
    done
}

if brindle_running; then
    die "Brindle is running from $PREFIX. Quit it, then run this again; nothing was removed"
fi
[ -n "$keep" ] || stop_server

if [ -x "$bin" ]; then
    $sudo "$bin" --uninstall-desktop --prefix "$PREFIX"
else
    # Without the binary, remove the files it would have (see src/desktop.rs).
    $sudo rm -f "$PREFIX/share/applications/brindle.desktop" \
        "$PREFIX/share/icons/hicolor/scalable/apps/brindle.svg" \
        "$PREFIX/share/icons/hicolor/symbolic/apps/brindle-tray-symbolic.svg" \
        "$PREFIX/share/icons/hicolor/symbolic/apps/brindle-tray-attention-symbolic.svg"
fi
# The helper is brindle-remote from install.sh, brindle-remote-linux-x86_64
# from a release.
$sudo rm -f "$bin" "$PREFIX/bin/brindle-remote" "$PREFIX/bin/brindle-remote-linux-x86_64" \
    "$PREFIX/share/brindle/uninstall.sh"
if [ -d "$PREFIX/share/brindle" ] && [ -z "$(ls -A "$PREFIX/share/brindle")" ]; then
    $sudo rmdir "$PREFIX/share/brindle"
fi
echo "uninstalled Brindle from $PREFIX"
