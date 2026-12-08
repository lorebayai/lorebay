# Tests build the dev profile; every shipped image is release.
ARG PROFILE=release

FROM rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578 AS chef
RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates curl \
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
    && tar --extract --gzip --file pdfium.tgz lib/libpdfium.so
RUN cargo install --locked cargo-chef --version 0.1.78
WORKDIR /repo

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS deps
ARG PROFILE
COPY --from=planner /repo/recipe.json recipe.json
RUN cargo chef cook --locked --profile "$PROFILE" --package lorebay-renderer --features sidecar --recipe-path recipe.json

FROM deps AS build
ARG PROFILE
COPY . .
RUN cargo build --locked --profile "$PROFILE" --package lorebay-renderer --features sidecar --bin lorebay-renderer \
    && if [ "$PROFILE" = dev ]; then out=debug; else out="$PROFILE"; fi \
    && cp "target/${out}/lorebay-renderer" /lorebay-renderer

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
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/lorebay-renderer"]
