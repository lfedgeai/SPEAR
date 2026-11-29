## 概要

- 本地 Docker Compose 栈现在会在 `deploy/docker/compose.local.yaml` 中把 `spearlet` 的默认日志级别设为 `debug`。
- 这样本地开发时可以默认看到 backend 请求相关诊断，无需再额外传 `SPEARLET_LOG_LEVEL=debug`。

## 影响范围

- 影响文件：`deploy/docker/compose.local.yaml`
- 调整项：`SPEARLET_LOG_LEVEL`
- 旧默认值：`info`
- 新默认值：`debug`

## 说明

- 这次变更只影响本地 Docker Compose 工作流。
- 如果希望本地栈更安静，仍然可以通过环境变量显式覆盖该值。
