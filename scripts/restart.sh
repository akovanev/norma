#!/bin/sh
# Rebuild Norma and restart the window this is run from.
#
#   scripts/restart.sh             # same arguments the running Norma had
#   scripts/restart.sh <args>...   # or these instead
#   scripts/restart.sh --dry-run   # say what would happen, touch nothing
#
# Run it in Norma's own terminal. It builds first (output here); only if the
# build succeeds does it end the Norma this terminal belongs to and start the
# new build with the same arguments, in the folder the old one was started
# in. The relaunch runs in a session of its own, since Norma hangs up on its
# terminals' process groups as it goes. Its output goes to
# target/restart.log.
#
# Run from another terminal, it restarts the one Norma started from this
# repository's target/ (and refuses if there are several).

set -eu

repo=$(cd "$(dirname "$0")/.." && pwd -P)
dry=
if [ "${1-}" = "--dry-run" ]; then
    dry=1
    shift
fi

# The Norma this terminal runs in: walk up the parents.
find_ancestor() {
    pid=$$
    while [ "$pid" -gt 1 ]; do
        pid=$(ps -o ppid= -p "$pid" | tr -d ' ')
        [ -n "$pid" ] || return 1
        comm=$(ps -o comm= -p "$pid")
        case "$comm" in
            */norma | norma) echo "$pid"; return 0 ;;
        esac
    done
    return 1
}

if ! old=$(find_ancestor); then
    old=$(pgrep -f "^(${repo}/)?target/(release|debug)/norma( |\$)" || true)
    count=$(printf '%s\n' "$old" | grep -c . || true)
    if [ "$count" -gt 1 ]; then
        echo "restart: several Norma processes are running ($(echo $old)); run this in the one to restart" >&2
        exit 1
    fi
fi

if [ -n "$old" ]; then
    # What it was started with, after the program itself. Split at spaces:
    # a path with a space in it has to be given again by hand.
    old_args=$(ps -o args= -p "$old" | sed 's/^[^ ]*//')
    old_cwd=$(lsof -a -p "$old" -d cwd -Fn 2>/dev/null | sed -n 's/^n//p')
else
    old_args=
    old_cwd=
fi
[ -n "$old_cwd" ] || old_cwd=$repo

if [ $# -gt 0 ]; then
    set -- "$@"
else
    # shellcheck disable=SC2086
    set -- $old_args
fi

if [ -n "$dry" ]; then
    echo "running Norma: ${old:-none}"
    echo "would build:   cargo build --release (in $repo)"
    echo "would start:   $repo/target/release/norma $* (in $old_cwd)"
    exit 0
fi

echo "restart: building…"
(cd "$repo" && cargo build --release)

log="$repo/target/restart.log"
echo "restart: starting the new build (log: $log)"

# Wait for the old one to be gone, then start the new one. setsid puts the
# waiter in a session of its own, out of reach of the hang-up Norma sends
# this terminal; it must not write to the terminal, which is about to close.
perl -MPOSIX=setsid -e '
    setsid();
    my ($old, $cwd, $bin, @args) = @ARGV;
    if ($old) {
        for (1 .. 100) { last unless kill 0, $old; select undef, undef, undef, 0.1 }
        kill "KILL", $old if kill 0, $old;
    }
    chdir $cwd or die "cd $cwd: $!";
    exec $bin, @args or die "exec $bin: $!";
' "${old:-0}" "$old_cwd" "$repo/target/release/norma" "$@" \
    </dev/null >"$log" 2>&1 &

if [ -n "$old" ]; then
    # Give a change typed in the last moment its auto-save.
    sleep 1.5
    kill -TERM "$old"
fi
