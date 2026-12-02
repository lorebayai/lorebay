#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname -- "${BASH_SOURCE[0]}")/.."

python3 -B - <<'PY'
import json
import subprocess
import sys
import tomllib

with open(".moon/layers.toml", "rb") as source:
    table = tomllib.load(source)
layers = table["layers"]
same_layer = table["same_layer"]
dev_only = set(table["dev_only"]["crates"])
dev_only_ceiling = table["dev_only"]["max_dependency_layer"]

metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked", "--offline"],
    text=True,
))
crates = {package["name"]: package for package in metadata["packages"]}
errors = []

for name in sorted(crates.keys() - layers.keys() - dev_only):
    errors.append(f"{name}: no layer in .moon/layers.toml")
for name in sorted(layers.keys() - crates.keys()):
    errors.append(f"{name}: in .moon/layers.toml but not in the workspace")

for name, package in sorted(crates.items()):
    for dependency in package["dependencies"]:
        target = dependency["name"]
        if target not in crates or dependency["kind"] == "dev":
            continue
        if target in dev_only:
            errors.append(f"{name}: {target} is a dev-dependency only")
            continue
        if name in dev_only:
            if layers.get(target, 0) > dev_only_ceiling:
                errors.append(f"{name}: depends on {target}, above layer {dev_only_ceiling}")
            continue
        if name not in layers or target not in layers:
            continue
        if layers[target] < layers[name]:
            continue
        if layers[target] == layers[name] and target in same_layer.get(name, []):
            continue
        errors.append(f"{name} (layer {layers[name]}): depends on {target} (layer {layers[target]})")

if errors:
    print("Layer violations:", file=sys.stderr)
    for error in errors:
        print(error, file=sys.stderr)
    sys.exit(1)
print("Layer check passed.")
PY
