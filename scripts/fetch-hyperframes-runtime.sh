#!/bin/bash
# Fetch the approved HyperFrames runtime without running package scripts or installing dependencies.
set -euo pipefail

VERSION=0.9.67
ARCHIVE_SHA256=37dda836b5f83b7da8da4789c3c19df4bec66ba8baac91234a3dc9488fde3dd3
RUNTIME_SHA256=86a2ef6f99a452f41a285a4644e91a0aed2ecbd865ad50d0828d958092d1cf53
DEST=${1:?Usage: fetch-hyperframes-runtime.sh DESTINATION_DIRECTORY}
WORK=$(mktemp -d)
trap 'rm -rf -- "$WORK"' EXIT

npm pack "hyperframes@$VERSION" --ignore-scripts --silent --registry https://registry.npmjs.org/ --pack-destination "$WORK" >/dev/null
ARCHIVE="$WORK/hyperframes-$VERSION.tgz"
printf '%s  %s\n' "$ARCHIVE_SHA256" "$ARCHIVE" | shasum -a 256 -c -
tar -xOzf "$ARCHIVE" package/dist/hyperframe.runtime.iife.js > "$WORK/hyperframe.runtime.iife.js"
printf '%s  %s\n' "$RUNTIME_SHA256" "$WORK/hyperframe.runtime.iife.js" | shasum -a 256 -c -
mkdir -p "$DEST"
cp "$WORK/hyperframe.runtime.iife.js" "$DEST/hyperframe.runtime.iife.js"
