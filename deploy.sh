#!/bin/sh
# 构建镜像并用 docker run 直接启动（不使用 docker compose）。
# 用法：在仓库根目录或 evo 部署目录执行 `cp .env.example .env` 并按需修改后运行 ./deploy.sh。
# 说明：deploy.sh 会去掉 .env 值外层成对的单/双引号后写入临时 env 文件（chmod 600），
# 以 `docker run --env-file` 方式启动，保证容器内环境变量顺序与 .env 一致。
set -e
cd "$(dirname "$0")"

if [ -f Dockerfile ]; then
  # 仓库根：标准多阶段 Dockerfile（从源码构建）
  BUILD_CONTEXT=.
elif [ -f image/Dockerfile ]; then
  # 部署目录：image/ 轻量镜像（预编译二进制）
  BUILD_CONTEXT=./image
else
  echo "找不到 Dockerfile（仓库根标准 Dockerfile 或部署目录 image/Dockerfile）" >&2
  exit 1
fi

if [ ! -f .env ]; then
  echo ".env 不存在：请先 cp .env.example .env 并按需修改" >&2
  exit 1
fi

docker build -t eikabill:latest "$BUILD_CONTEXT"

TMP_ENV=$(mktemp)
trap 'rm -f "$TMP_ENV"' EXIT
python3 - "$TMP_ENV" <<'PY'
import sys

dst = sys.argv[1]
lines = []
with open(".env", encoding="utf-8") as f:
    for raw in f:
        line = raw.rstrip("\r\n")
        s = line.strip()
        if not s or s.startswith("#") or "=" not in s:
            continue
        key, value = s.split("=", 1)
        key = key.strip()
        if len(value) >= 2 and value[0] == value[-1] and value[0] in ("'", '"'):
            value = value[1:-1]
        lines.append(f"{key}={value}\n")
with open(dst, "w", encoding="utf-8") as f:
    f.writelines(lines)
PY
chmod 600 "$TMP_ENV"

HOST_PORT="${HOST_PORT:-8101}"
mkdir -p data

docker rm -f eikabill >/dev/null 2>&1 || true
docker run -d \
  --name eikabill \
  --restart unless-stopped \
  -p "${HOST_PORT}:8101" \
  --env-file "$TMP_ENV" \
  -v "$(pwd)/data:/data" \
  --user "$(id -u):$(id -g)" \
  eikabill:latest
