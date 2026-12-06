# SPEAR 本地 Docker Compose 快速指南

本文档描述如何在本地使用 Docker Compose 启动一套默认的 SPEAR 开发与验证环境。

当前这条路径适合：

- 第一次接触 SPEAR
- 想最快速启动一套本地可访问栈
- 想先验证 `sms`、`spearlet`、浏览器 Console 和 Web Admin

默认拓扑会启动：

- `rustfs`
- `sms`
- `spearlet`

如果叠加 HTTPS overlay，还会额外启动：

- `https-proxy`

## 前置依赖

请先确保本机已经安装并可正常运行：

- `docker`
- `docker compose`

可选自检命令：

```bash
docker version
docker compose version
```

## 启动默认本地栈

```bash
docker compose -f deploy/docker/compose.local.yaml up -d --build
```

这个命令会构建并启动默认 HTTP 本地栈。

## 默认访问地址

- Console: <http://127.0.0.1:18080/console>
- SMS Health: <http://127.0.0.1:18080/health>
- Swagger UI: <http://127.0.0.1:18080/swagger-ui/>
- Web Admin: <http://127.0.0.1:18082/>
- SPEARlet Health: <http://127.0.0.1:18081/health>

## 快速验证

可以直接执行：

```bash
curl -fsS http://127.0.0.1:18080/health
curl -I -fsS http://127.0.0.1:18080/console
curl -I -fsS http://127.0.0.1:18082/
curl -fsS http://127.0.0.1:18081/health
```

如果主链路正常，通常可以观察到：

- `sms /health` 返回 `healthy`
- `spearlet /health` 返回 `healthy`
- Console 与 Web Admin 返回 `200 OK`

## 查看服务状态

```bash
docker compose -f deploy/docker/compose.local.yaml ps
```

查看日志：

```bash
docker compose -f deploy/docker/compose.local.yaml logs -f
```

## 停止与清理

停止：

```bash
docker compose -f deploy/docker/compose.local.yaml down
```

清理本地数据：

```bash
docker compose -f deploy/docker/compose.local.yaml down -v
```

## HTTPS 本地访问

如果你希望浏览器页面通过 HTTPS 暴露，可以叠加本地 HTTPS overlay：

```bash
docker compose \
  -f deploy/docker/compose.local.yaml \
  -f deploy/docker/compose.https.yaml \
  up -d --build
```

默认 HTTPS 地址：

- Web Admin: <https://127.0.0.1:18443/admin>
- Console: <https://127.0.0.1:18444/console>

HTTPS 的完整说明请参考：

- [deploy/docker/README-https.md](../deploy/docker/README-https.md)

## 什么时候用 Docker，什么时候用 Kind

- `Docker Compose`
  - 更适合第一次上手和最快速的本地验证
- `kind + Helm`
  - 更适合验证 Kubernetes 部署路径

如果你想在本地 Kubernetes 环境里验证 Helm，请参考：

- [本地 Kind + Helm 快速指南](./kind-local-helm-guide-zh.md)
