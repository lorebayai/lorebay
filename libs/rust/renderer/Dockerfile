# Tests build the dev profile; every shipped image is release.
ARG PROFILE=release

FROM rust:1.101.0-slim-trixie@sha256:dd77d35fe86fff5409f650e7af7a216f5d9aa7b13ce1f28d2c964335b6aacb4c AS chef
RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates curl python3 xz-utils \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /pdfium
# GitHub release downloads fail now and then; a retry clears them.
RUN case "$(uname -m)" in \
        x86_64) arch=x64; sum=e1c3ce6e270cb5e0c20816b379ad9f2c1309972697c505f508de92bf5e7d6659 ;; \
        aarch64) arch=arm64; sum=8b8818f2ec57d1b213d952ca6d7f0ffeca9d0110487d0e20ad83ba918bc92efa ;; \
        *) echo "no PDFium build for $(uname -m)" >&2; exit 1 ;; \
    esac \
    && curl --fail --location --silent --show-error --retry 3 --retry-all-errors --retry-delay 5 \
        --output pdfium.tgz \
        "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/8125/pdfium-linux-${arch}.tgz" \
    && echo "${sum}  pdfium.tgz" | sha256sum --check - \
    && tar --extract --gzip --file pdfium.tgz lib/libpdfium.so LICENSE licenses
# The release binary avoids `cargo install --locked`, which warns about a yanked crate in every recent cargo-chef lock.
RUN case "$(uname -m)" in \
        x86_64) sum=aca691abfbfbbe00d482e0ed2249eec3091b65e96a0ce92947fb5b254d48b16d ;; \
        aarch64) sum=cd59b90fce5fa84c4189648fec33404ec5491791eebdb812df5e7fca8336408d ;; \
        *) echo "no cargo-chef build for $(uname -m)" >&2; exit 1 ;; \
    esac \
    && name="cargo-chef-$(uname -m)-unknown-linux-musl" \
    && curl --fail --location --silent --show-error --retry 3 --retry-all-errors --retry-delay 5 \
        --output /tmp/cargo-chef.tar.xz \
        "https://github.com/LukeMathWalker/cargo-chef/releases/download/v0.1.78/${name}.tar.xz" \
    && echo "${sum}  /tmp/cargo-chef.tar.xz" | sha256sum --check - \
    && tar --extract --xz --file /tmp/cargo-chef.tar.xz --strip-components=1 --directory "${CARGO_HOME}/bin" "${name}/cargo-chef" \
    && rm /tmp/cargo-chef.tar.xz
WORKDIR /repo

# Tests that build the binary outside the image export PDFium from here.
FROM scratch AS pdfium
COPY --from=chef /pdfium/lib/libpdfium.so /pdfium/lib/libpdfium.so
COPY --from=chef /pdfium/LICENSE /pdfium/LICENSE
COPY --from=chef /pdfium/licenses /pdfium/licenses

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS deps
ARG PROFILE
ENV CARGO_PROFILE_DEV_DEBUG=0
COPY --from=planner /repo/recipe.json recipe.json
# The skeleton's empty sources trigger unused_dependencies; scoping this to cook keeps the build stage's workspace lints active.
RUN CARGO_BUILD_WARNINGS=allow cargo chef cook --locked --profile "$PROFILE" --package lorebay-renderer --features sidecar --recipe-path recipe.json

FROM deps AS build
ARG PROFILE
COPY . .
RUN cargo build --locked --profile "$PROFILE" --package lorebay-renderer --features sidecar --bin lorebay-renderer \
    && if [ "$PROFILE" = dev ]; then out=debug; else out="$PROFILE"; fi \
    && cp "target/${out}/lorebay-renderer" /lorebay-renderer
RUN RELEASE_TARGET="$(rustc -vV | sed -n 's/^host: //p')" python3 -B .moon/release.py notices libs/rust/renderer \
    && cp target/release-archives/*/lorebay-renderer/THIRD-PARTY-NOTICES.txt /THIRD-PARTY-NOTICES.txt

FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
# The digest pins the suite; each build takes its current security fixes, since these converters parse hostile files.
RUN apt-get -o Acquire::Retries=3 update \
    && apt-get -o Acquire::Retries=3 install --yes --no-install-recommends \
        ca-certificates chromium-headless-shell ffmpeg fontconfig fonts-crosextra-caladea \
        fonts-crosextra-carlito fonts-dejavu-core fonts-liberation2 fonts-noto-cjk fonts-noto-color-emoji \
        libarchive-tools libreoffice-calc-nogui libreoffice-impress-nogui libreoffice-writer-nogui \
    && rm -rf /var/lib/apt/lists/*
# A font cache built here spares each sandbox a font scan.
RUN fc-cache --force
# Converters with a fixed temp path write to the sandbox's scratch mount.
RUN mkdir --mode=1777 /scratch \
    && rm -rf /tmp /var/tmp \
    && ln -s /scratch /tmp \
    && ln -s /scratch /var/tmp
COPY --from=build /lorebay-renderer /usr/local/bin/lorebay-renderer
COPY --from=build /pdfium/lib/libpdfium.so /usr/local/lib/libpdfium.so
COPY --from=build /pdfium/LICENSE /usr/share/doc/pdfium/LICENSE
COPY --from=build /pdfium/licenses /usr/share/doc/pdfium/licenses
COPY --from=build /THIRD-PARTY-NOTICES.txt /usr/share/doc/lorebay-renderer/THIRD-PARTY-NOTICES.txt
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/lorebay-renderer"]
