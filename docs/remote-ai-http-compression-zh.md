# 远端 AI HTTP 压缩响应支持

## 摘要

SPEAR 远端 HTTP AI backend 现在支持对 gzip 压缩的 JSON 响应进行自动解压。

## 为什么重要

部分 OpenAI-compatible provider 会对 chat 响应返回 `Content-Encoding: gzip`。
如果运行时没有解压响应体，就会把压缩字节直接当成 JSON 解析，并出现类似下面的错误：

```text
expected value at line 1 column 1
```

## 当前行为

- `reqwest` 运行时已启用 `gzip` 解码支持。
- `chat_http` 和共享的 `http_json` 执行路径现在可以正常解析解压后的 JSON 响应体。
- 现有 backend 配置不需要修改。

## 影响场景

- DeepSeek 以及其他 OpenAI-compatible 的远端 chat backend
- 任意返回 gzip 压缩 JSON 载荷的远端 AI HTTP backend

## 验证方式

- 已新增回归测试：本地返回一个 gzip 压缩的 JSON 响应，并验证 `post_json_blocking(...)` 返回的 body 已被正确解压且可以成功解析。
