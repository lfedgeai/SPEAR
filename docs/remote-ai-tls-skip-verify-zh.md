# 远端 AI TLS 跳过校验

## 用途

`spearlet.ai.insecure_skip_verify` 仅建议用于开发环境或受控内网环境，适合容器内暂时没有安装企业 TLS 拦截证书、但需要先联通远端 AI endpoint 的场景。

## 配置方式

- 默认行为：

  现在本地 SPEARlet 开发默认会开启 `spearlet.ai.insecure_skip_verify = true`，这样在企业 TLS 拦截环境里接远端 AI backend 时不需要额外手动配置。

- 配置文件：`config/spearlet/config.toml`

```toml
[spearlet.ai]
insecure_skip_verify = true
```

- Docker Compose 环境变量：

```bash
SPEARLET_AI_INSECURE_SKIP_VERIFY=true
```

- 如需显式关闭：

```bash
SPEARLET_AI_INSECURE_SKIP_VERIFY=false
```

## 生效范围

这个开关会影响：

- 节点侧 remote backend preflight
- assignment controller 的 remote backend 校验
- AI backend 运行时发出的 HTTP JSON 请求

## 风险提示

- 这个开关会关闭远端 AI HTTP 流量的 TLS 证书校验。
- 当前默认开启的行为仅面向本地开发场景。
- 不建议在生产环境或公网部署中启用。
- 只要条件允许，仍然应该优先把正确的企业 CA 安装到容器 trust store 中。
