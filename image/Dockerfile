# 运行镜像：基于宿主已有的 ubuntu:latest（不拉取 Docker Hub），二进制由本机交叉编译后上传
# 日常发布（evo）：本机 cargo build --release --target x86_64-unknown-linux-musl 得到静态二进制，
# 上传到部署目录的 image/eikabill-server，再执行 ./deploy.sh（自动以 image/ 为构建上下文）。
FROM ubuntu:latest

COPY eikabill-server /usr/local/bin/eikabill-server

RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --create-home --home-dir /home/eikabill eikabill \
 && mkdir -p /data \
 && chown -R eikabill:eikabill /data \
 && chmod 0755 /usr/local/bin/eikabill-server

ENV PORT=8101 \
    DATA_DIR=/data \
    COOKIE_SECURE=false

VOLUME ["/data"]
EXPOSE 8101

USER eikabill

HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:${PORT}/api/health" || exit 1

ENTRYPOINT ["eikabill-server"]
