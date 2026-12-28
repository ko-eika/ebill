# syntax=docker/dockerfile:1

# ── 阶段 1：构建前端（Vue 3 + Vite + Naive UI）──────────────────────
FROM node:24-bookworm-slim AS web-builder
WORKDIR /build/web
ARG NPM_REGISTRY=https://registry.npmmirror.com

COPY web/package.json web/package-lock.json ./
RUN npm ci --ignore-scripts --registry=${NPM_REGISTRY}

COPY web/ ./
RUN npm run build

# ── 阶段 2：编译 Rust 后端（前端产物编译期内嵌到二进制）────────────
FROM rust:1.93-bookworm AS server-builder
WORKDIR /build

COPY Cargo.toml Cargo.lock build.rs ./
COPY .cargo ./.cargo
COPY src ./src
COPY tests ./tests
COPY migrations ./migrations
COPY --from=web-builder /build/web/dist ./web/dist

RUN cargo build --release --locked --bin eikabill-server

# ── 阶段 3：运行镜像（单个二进制 + 数据卷）──────────────────────────
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home --home-dir /home/eikabill eikabill \
    && mkdir -p /data \
    && chown -R eikabill:eikabill /data

COPY --from=server-builder /build/target/release/eikabill-server /usr/local/bin/eikabill-server

ENV PORT=8101 \
    DATA_DIR=/data \
    COOKIE_SECURE=false

VOLUME ["/data"]
EXPOSE 8101

USER eikabill

HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:${PORT}/api/health" || exit 1

ENTRYPOINT ["eikabill-server"]
