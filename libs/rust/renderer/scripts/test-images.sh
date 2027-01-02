#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname -- "${BASH_SOURCE[0]}")/.."

build=(docker buildx build --cache-from "type=gha,scope=renderer" --build-arg PROFILE=dev --file Dockerfile)
image=(--load --tag lorebay-renderer:test)

# A prebuilt binary comes from build-rust; a change to how the image compiles one needs the image's own build.
if [[ "${RENDERER_PREBUILT:-}" == true ]] && git diff --quiet HEAD^1 -- Dockerfile Dockerfile.dockerignore; then
  prebuilt="$(mktemp -d)"
  trap 'rm -rf -- "$prebuilt"' EXIT
  "${build[@]}" --target pdfium --output "type=local,dest=$prebuilt" ../../..
  cp ../../../target/debug/lorebay-renderer "$prebuilt/"
  cp ../../../target/release-archives/x86_64-unknown-linux-gnu/lorebay-renderer/THIRD-PARTY-NOTICES.txt "$prebuilt/"
  # A named context replaces the stage of the same name, so the runtime stage stays as shipped.
  image+=(--build-context "build=$prebuilt")
fi

"${build[@]}" "${image[@]}" ../../..
docker buildx build --load --tag lorebay-renderer-probe:test tests/probe
# The first container from a new image unpacks its layers; this keeps that wait out of the timed scenarios.
docker run --rm --network none --entrypoint /bin/true lorebay-renderer:test
