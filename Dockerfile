# syntax=docker/dockerfile:1

# ---------- 1. 前端构建 ----------
FROM node:22-bookworm-slim AS client-builder
WORKDIR /app

COPY package.json package-lock.json ./
COPY client/package.json ./client/package.json
RUN npm ci --ignore-scripts

COPY client ./client
RUN npm run build -w @eikabill/client

# ---------- 2. Rust 后端构建（前端产物编译期内嵌到二进制） ----------
FROM rust:1.93-bookworm AS server-builder
WORKDIR /app/server

COPY server/Cargo.toml server/Cargo.lock ./
COPY server/src ./src
COPY server/tests ./tests
COPY server/build.rs ./build.rs
COPY --from=client-builder /app/client/dist /app/client/dist
RUN cargo build --release --locked

# ---------- 3. 运行镜像（单个二进制 + 数据卷） ----------
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home --home-dir /home/eikabill eikabill \
    && mkdir -p /data \
    && chown -R eikabill:eikabill /data

COPY --from=server-builder /app/server/target/release/eikabill-server /usr/local/bin/eikabill-server

ENV PORT=3000 \
    DATA_DIR=/data \
    COOKIE_SECURE=false

VOLUME ["/data"]
EXPOSE 3000

USER eikabill

HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:${PORT}/api/health" || exit 1

ENTRYPOINT ["eikabill-server"]
