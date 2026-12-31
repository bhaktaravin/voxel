"""Writes the licences of all libraries that end up in the game, which have to come with it."""

import json
import pathlib
import subprocess
import sys

TARGET = sys.argv[1] if len(sys.argv) > 1 else "x86_64-unknown-linux-gnu"
NAMES = ("license", "licence", "copying", "copyright", "notice", "unlicense")

metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET]))
packages = {package["id"]: package for package in metadata["packages"]}
nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}

# Everything the game depends on, leaving out what is only used for building or testing.
root = metadata["resolve"]["root"]
found, waiting = set(), [root]
while waiting:
    package = waiting.pop()
    if package in found:
        continue
    found.add(package)
    for dependency in nodes[package]["deps"]:
        if any(kind["kind"] is None for kind in dependency["dep_kinds"]):
            waiting.append(dependency["pkg"])
found.remove(root)

texts, missing = {}, []
for package in sorted((packages[id] for id in found), key=lambda package: (package["name"], package["version"])):
    title = f"{package['name']} {package['version']} ({package['license']})"
    folder = pathlib.Path(package["manifest_path"]).parent
    files = [file for file in sorted(folder.iterdir()) if file.is_file() and file.name.lower().startswith(NAMES)]
    if not files:
        missing.append(f"{title}, by {', '.join(package['authors']) or 'its authors'}: {package['repository']}")
    for file in files:
        # Many share the same text, which is then printed once.
        texts.setdefault(file.read_text(errors="replace").strip(), []).append(title)

print("voxel contains the following libraries. Thank you to everyone who made them!")
for text, titles in texts.items():
    print("\n" + "=" * 80 + "\n" + "\n".join(dict.fromkeys(titles)) + "\n" + "-" * 80 + "\n" + text)
if missing:
    print("\n" + "=" * 80 + "\nThese come without a licence text of their own, but are under the licences named here:\n")
    print("\n".join(missing))
print(f"{len(found)} libraries, {len(missing)} without a licence text", file=sys.stderr)
