#!/usr/bin/env bash
# Build the redistributable Reveal.js runtime from the pinned submodule.
# The extra symlinks let older Pandoc templates use the Reveal.js 6 bundles.
set -euo pipefail

if [[ $# != 2 ]]; then
    echo "Usage: $0 REVEAL_SOURCE EMPTY_DESTINATION" >&2
    exit 2
fi

source_dir=$1
dest_dir=$2

test -f "$source_dir/dist/reveal.js"
test -f "$source_dir/dist/plugin/notes.js"
mkdir -p "$dest_dir"
if [[ -n $(ls -A "$dest_dir") ]]; then
    echo "Destination must be empty: $dest_dir" >&2
    exit 1
fi
cp -a "$source_dir/dist" "$dest_dir/"
cp "$source_dir/LICENSE" "$dest_dir/LICENSE"
for plugin in notes search zoom math highlight markdown; do
    mkdir -p "$dest_dir/plugin/$plugin"
    test -f "$dest_dir/dist/plugin/$plugin.js"
    ln -s "../../dist/plugin/$plugin.js" "$dest_dir/plugin/$plugin/$plugin.js"
done
for theme in zenburn monokai; do
    test -f "$dest_dir/dist/plugin/highlight/$theme.css"
    ln -s "../../dist/plugin/highlight/$theme.css" "$dest_dir/plugin/highlight/$theme.css"
done
