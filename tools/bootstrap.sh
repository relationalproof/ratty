#!/usr/bin/env bash
# Prepare sibling dependencies without switching or resetting existing worktrees.
set -euo pipefail
cd "$(dirname "$0")/../.."

case "$*" in
    ""|--coverage-only) ;;
    *) echo "Usage: tools/bootstrap.sh [--coverage-only]" >&2; exit 2 ;;
esac

checkout_dependency() {
    local directory=$1 repository=$2 revision=$3
    if [[ ! -e $directory ]]; then
        git init -q "$directory"
        git -C "$directory" remote add origin "https://github.com/$repository.git"
        git -C "$directory" fetch --depth=1 origin "$revision"
        git -C "$directory" checkout -q --detach "$revision"
    fi
    if [[ $(git -C "$directory" rev-parse HEAD) != "$revision" ]]; then
        echo "Expected $directory at $revision. Use a fresh parent directory to keep existing worktrees." >&2
        exit 1
    fi
}

checkout_dependency osc7501 RattleNative/rattle-osc7501 3926598341a20f80d7e3ab186081e452f63cffd4
if [[ $* == --coverage-only ]]; then exit 0; fi
if [[ $(uname -sm) != "Linux x86_64" ]]; then
    echo "The pinned native binaries require x86-64 Linux." >&2
    exit 1
fi
checkout_dependency rattle relationalproof/rattle 5584ef617bb750a2ec46247d2822e75f1314264c
mkdir -p rattle/rattle/build
cd rattle/rattle/build
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
compiler=f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0
bazel=7f775b54bbec487efaf0f49ccda1d2ed02cd34f582edfdd6aeeec76e39ef585c
if [[ ! -e rattle ]]; then
    curl -fsSL --retry 3 -o "$tmp/compiler.tar.gz" \
        https://github.com/Abreto/rattle-prebuilt/releases/download/build-3237c1496/rattle-3237c1496-x86_64-linux.tar.gz
    echo "5839afeabfed76712ef7ad3cb74ba0469b19f2681ea384dd570c9beedfcd43fc  $tmp/compiler.tar.gz" | sha256sum -c -
    tar xzf "$tmp/compiler.tar.gz" -C "$tmp"
    echo "$compiler  $tmp/rattle" | sha256sum -c -
    install -m 755 "$tmp/rattle" rattle
fi
if [[ ! -e bazel ]]; then
    curl -fsSL --retry 3 -o "$tmp/bazel" \
        https://releases.bazel.build/9.3.1/release/bazel-9.3.1-linux-x86_64
    echo "$bazel  $tmp/bazel" | sha256sum -c -
    install -m 755 "$tmp/bazel" bazel
fi
echo "$compiler  rattle" | sha256sum -c -
echo "$bazel  bazel" | sha256sum -c -
