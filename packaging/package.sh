#!/bin/sh
# Builds the download for Linux and puts it in the folder `dist`. Run it on an old system, since
# the game won't start on systems older than the one it was built on.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
name="voxel-$version-linux-x86_64"
cargo build --release --locked
mkdir -p dist
mkdir "dist/$name"
cp "${CARGO_TARGET_DIR:-target}/release/voxel" LICENSE packaging/READ-ME-FIRST.txt "dist/$name/"
python3 packaging/licences.py > "dist/$name/THIRD-PARTY-LICENCES.txt"
tar -C dist --owner=0 --group=0 -czf "dist/$name.tar.gz" "$name"
(cd dist && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "dist/$name.tar.gz"
