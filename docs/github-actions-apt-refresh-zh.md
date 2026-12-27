# GitHub Actions Apt 刷新修复

## 概述

`SPEAR Build and Test` 这个 GitHub Actions workflow 现在会在安装 Ubuntu
系统依赖前先刷新 apt 包索引，将 Linux runner 固定到 `ubuntu-24.04`，并让
Rust 构建继续使用默认 GNU linker 工具链。

## 原因

此前的 workflow 在 `ubuntu-latest` 上直接执行 `apt install`。当 runner
镜像缓存了过期的包索引，而上游镜像站已经轮转了对应的包文件时，依赖安装就可能
因为 `404 Not Found` 失败，例如 `libasound2-dev`。

## 变更

- 将脚本中的 `apt` 用法替换为更适合 CI 的 `apt-get`
- 在安装依赖前执行 `sudo apt-get update`
- 使用 `-y --no-install-recommends` 安装依赖，以提高 CI 稳定性
- 将 workflow runner 固定到 `ubuntu-24.04`，避免 `ubuntu-latest` 漂移
- 移除临时的 Linux `clang + lld` 覆盖配置，因为 GitHub 托管 runner 上的
  Rust 测试链接在 LLVM `ld.lld` 内部发生崩溃
- **仅在此 CI 作业中**关闭 Cargo dev 和 test 配置的调试信息及增量编译。
  WasmEdge 测试完成后，runner 报告仅剩 39 MB，随后在链接 Wasmi 测试程序时耗尽磁盘。
  两套测试和调试断言均保留；代价是 CI 中的错误回溯细节较少。

## 受影响的 Workflow

- `.github/workflows/core-build.yaml`

## 影响

- 让 GitHub 托管 Ubuntu runner 上的 CI 依赖安装步骤能够抵抗镜像与索引不同步问题
- 让固定 LTS runner 上的 Rust 与 vendored RocksDB 构建回到更稳定的默认 GNU linker 路径
- 不改变 SMS、Spearlet、Web Admin 或 samples 的运行时行为
