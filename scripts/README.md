# Scripts 说明

本目录包含仓库内常用的脚本工具，用于本地开发、覆盖率、以及端到端（E2E）验证。

English README: [README.en.md](./README.en.md)

## E2E / 集成验证

### e2e.sh

- 用途：统一 E2E 入口，提供套件日志并在缺少前置条件时失败。
- 典型用法：`make e2e`
- 相关环境变量：
  - `E2E_SUITES=storage,project-fs,image,docker,compose` 选择逗号分隔的子集；`auto` 表示 `storage,project-fs`
  - `image` 和 `compose` 需要 `E2E_IMAGE`；`E2E_ARTIFACT_DIR` 指定日志目录
  - `E2E_LINUX=1`（在非 Linux 上通过 `make e2e-linux` 走 Linux 二进制 + Docker）
- 调用关系：被 Makefile 的 `e2e` target 调用。

### e2e-docker.sh

- 用途：使用共享隔离 Docker 夹具运行 Linux 挂载二进制验收。缺少前置条件会失败；非 Linux 宿主机须提供 `E2E_BIN_DIR` 或显式选择 `E2E_LINUX=1`。
- 典型用法：`make e2e-docker`
- 调用关系：被 `e2e.sh` 或 Makefile 的 `e2e-docker` target 调用。

### e2e-compose-rustfs.sh

- 用途：为本地拓扑叠加 E2E 覆盖层，使用生成的项目名、随机端口和专属数据卷，验证对象与凭证持久化。
- 典型用法：`make e2e-compose E2E_IMAGE=spear:e2e`
- 说明：
  - 需要 Compose 2.24.4+ 和本地运行时/RustFS 镜像，不执行构建或拉取
  - 使用自己的主密钥，忽略开发项目设置，SMS 重启后重新查询端口
  - 成功、失败或终止时保存日志/状态，仅删除自身项目资源；清理失败仍判为失败
  - 调用 `compose-credentials-smoke.py`，执行有界就绪等待和凭证创建/恢复/删除检查

套件矩阵及交叉构建要求见 [E2E 指南](../docs/e2e-testing-zh.md)。

### compose-rustfs-smoke.sh

- 用途：对已经启动的本地 `deploy/docker/compose.local.yaml` 栈执行端到端校验，覆盖 SMS 管理台对象 API 与 RustFS 健康端点。
- 典型用法：`make compose-rustfs-smoke`
- 说明：
  - 假定本地 compose 栈已经启动
  - 会上传一个临时对象，并验证 retain/pin/unpin/release/delete 语义后自动删除

## 覆盖率

### coverage.sh

- 用途：使用已安装的 `cargo-llvm-cov 0.8.5` 采集一次，导出 HTML、LCOV 和 JSON。
- 典型用法：`make coverage` 或 `make coverage COVERAGE_LANE=direct`。
- 通道：`default`（`wasmi,rocksdb`）、`direct`（增加 `sms-rustfs`）、`project-fs`（筛选测试）。
- 每轮使用新报告目录并记录工具链、特性、工作区和排除规则；失败立即停止导出，不安装工具、不切换备用方案、不删除旧报告。
- 分母见[覆盖率指南](../docs/code-coverage-zh.md)，实测范围见 [B7 总账](../docs/project-filesystem-acceptance-2027-01-02-zh.md)。

### quick-coverage.sh

- 用途：通过同一采集/导出脚本运行明确的 ProjectFS 相关测试集合。
- 典型用法：`make coverage-quick`。
- Quick 只改变测试选择，不改变失败处理或超时；结果不是完整 package 覆盖率。
