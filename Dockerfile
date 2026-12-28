# syntax=docker/dockerfile:1

# The web UI, built once and embedded in the binary through MEMI_UI_DIST.
FROM node:24-bookworm-slim AS ui
WORKDIR /src/web/ui
COPY web/ui/package.json web/ui/package-lock.json ./
RUN --mount=type=cache,target=/root/.npm npm ci
COPY web/ui/ ./
RUN npm run build

# The server. .git is not in the context, so the build SHA comes from a build argument.
FROM rust:1-bookworm AS build
ARG MEMI_BUILD_SHA=unknown
WORKDIR /src
COPY . .
COPY --from=ui /src/web/ui/dist /ui-dist
ENV MEMI_UI_DIST=/ui-dist MEMI_BUILD_SHA=${MEMI_BUILD_SHA}
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --features lua \
    && install -Dm755 target/release/memi /out/memi

# Debian slim rather than distroless: the health check needs a shell to read `server status`
# (which exits 0 when no server runs), and ca-certificates serve https embedding endpoints.
FROM debian:bookworm-slim
ARG VERSION=dev
LABEL org.opencontainers.image.title="memi" \
      org.opencontainers.image.description="Local-first memory server for AI agents" \
      org.opencontainers.image.source="https://github.com/zatevakhin/memi" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.licenses="MIT"
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --user-group --home-dir /data --no-create-home memi \
    && install -d -o memi -g memi -m 0700 /data
COPY --from=build /out/memi /usr/local/bin/memi
USER memi
ENV MEMI_HOME=/data MEMI_HTTP_HOST=0.0.0.0
VOLUME /data
EXPOSE 3040
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD memi --deadline 3s server status | grep -q '"pid"'
CMD ["memi", "serve"]
