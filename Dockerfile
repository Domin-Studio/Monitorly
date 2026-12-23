# syntax=docker/dockerfile:1
#
# docker build -t monitorly .                        the server, with the dashboard built in
# docker build -t monitorly-agent --target agent .   the agent

FROM --platform=$BUILDPLATFORM node:26-trixie-slim AS dashboard
WORKDIR /src/apps/dashboard
RUN npm install --global pnpm@12.16.1
COPY apps/dashboard/package.json apps/dashboard/pnpm-lock.yaml apps/dashboard/pnpm-workspace.yam[l] ./
RUN pnpm install --frozen-lockfile
COPY apps/dashboard ./
RUN pnpm build

FROM rust:1.100-trixie AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY crates crates
COPY apps/server apps/server
COPY apps/agent apps/agent
COPY apps/cli apps/cli
COPY --from=dashboard /src/apps/dashboard/dist apps/dashboard/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --locked --release -p monitorly-server -p monitorly-agent \
    && mkdir -p /out/data \
    && cp target/release/monitorly-server target/release/monitorly-agent /out/

# Distroless: C library, root certificates and time zones, but no shell and no package manager.
FROM gcr.io/distroless/cc-debian13:nonroot AS agent
LABEL org.opencontainers.image.source="https://github.com/Domin-Studio/Monitorly" \
      org.opencontainers.image.description="Monitorly agent" \
      org.opencontainers.image.licenses="Apache-2.0"
COPY --from=build /out/monitorly-agent /usr/local/bin/monitorly-agent
COPY --from=build --chown=65532:65532 /out/data /var/lib/monitorly-agent
VOLUME /var/lib/monitorly-agent
HEALTHCHECK --interval=30s --timeout=6s --start-period=20s CMD ["/usr/local/bin/monitorly-agent", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/monitorly-agent"]
CMD ["run"]

# Last, so that it is what a plain `docker build` produces.
FROM gcr.io/distroless/cc-debian13:nonroot AS server
LABEL org.opencontainers.image.source="https://github.com/Domin-Studio/Monitorly" \
      org.opencontainers.image.description="Monitorly: self-hosted monitoring, incidents and status pages" \
      org.opencontainers.image.licenses="Apache-2.0"
COPY --from=build /out/monitorly-server /usr/local/bin/monitorly-server
COPY --from=build --chown=65532:65532 /out/data /data
ENV MONITORLY_DATA_DIR=/data MONITORLY_BIND=0.0.0.0:8080
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=6s --start-period=30s CMD ["/usr/local/bin/monitorly-server", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/monitorly-server"]
