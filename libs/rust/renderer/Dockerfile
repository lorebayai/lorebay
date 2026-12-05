FROM rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578 AS build
# Tests build the dev profile; every shipped image is release.
ARG PROFILE=release
RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates curl fonts-dejavu-core \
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
WORKDIR /repo
COPY . .
RUN cargo build --locked --profile "$PROFILE" --package lorebay-renderer --features sidecar --bin lorebay-renderer \
    && if [ "$PROFILE" = dev ]; then out=debug; else out="$PROFILE"; fi \
    && cp "target/${out}/lorebay-renderer" /lorebay-renderer

FROM gcr.io/distroless/cc-debian13:nonroot@sha256:cb87acc574abe719b6e5c547384defa2f7b1f24af9605d3f618cf852495d8be2
COPY --from=build /lorebay-renderer /usr/local/bin/lorebay-renderer
COPY --from=build /pdfium/lib/libpdfium.so /usr/local/lib/libpdfium.so
COPY --from=build /usr/share/fonts/truetype/dejavu /usr/share/fonts/truetype/dejavu
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/lorebay-renderer"]
