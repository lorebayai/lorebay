FROM node:26.15.1-slim@sha256:a74d637856659a6f5bb7e8e815a0c9c0be1901711ae0d0279c1e8a53e8d0c27e AS web
ENV NEXT_TELEMETRY_DISABLED=1
RUN npm install --global --ignore-scripts pnpm@12.21.0
WORKDIR /repo
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY apps/app/package.json apps/app/
COPY libs/ts/ui/package.json libs/ts/ui/
COPY libs/ts/web/package.json libs/ts/web/
COPY tests/e2e/package.json tests/e2e/
RUN pnpm install --frozen-lockfile --filter @lorebay/app...
COPY tsconfig.base.json locales.json deny.toml LICENSE ./
COPY .moon/web-notices.mjs .moon/
COPY apps/app apps/app
COPY libs/ts/ui libs/ts/ui
COPY libs/ts/web libs/ts/web
RUN cd libs/ts/ui && node scripts/tokens.ts
RUN mkdir -p apps/app/public/email \
    && cp libs/ts/ui/design/brand/logo/export/lorebay-lockup-light.png apps/app/public/email/
RUN pnpm --filter @lorebay/app exec next build && node .moon/web-notices.mjs

FROM node:26.15.1-slim@sha256:a74d637856659a6f5bb7e8e815a0c9c0be1901711ae0d0279c1e8a53e8d0c27e
# lorebayd's HTTPS clients read the system CA roots, which the slim base omits; Node carries its own.
RUN apt-get -o Acquire::Retries=3 update \
    && apt-get -o Acquire::Retries=3 install --yes --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=server lorebayd /usr/local/bin/lorebayd
COPY --from=server LICENSE THIRD-PARTY-NOTICES.txt /usr/share/doc/lorebayd/
COPY --from=web /repo/apps/app/.next/THIRD-PARTY-NOTICES-WEB.txt /usr/share/doc/lorebayd/
COPY --from=web --chown=65532:65532 /repo/apps/app/.next/standalone /opt/lorebay/web/
COPY --from=web --chown=65532:65532 /repo/apps/app/.next/static /opt/lorebay/web/apps/app/.next/static
COPY --from=web --chown=65532:65532 /repo/apps/app/public /opt/lorebay/web/apps/app/public
USER 65532:65532
WORKDIR /data
ENV LOREBAY__DATA_DIRECTORY=/data LOREBAY__USERS_FILE=/etc/lorebay/users.yaml LOREBAY__LISTEN_ADDRESS=0.0.0.0:8080 \
    LOREBAY__INTERNAL_LISTEN_ADDRESS=127.0.0.1:8081 LOREBAY__RENDER_LISTEN_ADDRESS=127.0.0.1:8082
ENTRYPOINT ["/usr/local/bin/lorebayd"]
CMD ["--config", "/etc/lorebay/lorebayd.json"]
HEALTHCHECK --interval=5s --timeout=4s --start-period=10s --retries=6 CMD ["/usr/local/bin/lorebayd", "readiness", "--config", "/etc/lorebay/lorebayd.json"]
