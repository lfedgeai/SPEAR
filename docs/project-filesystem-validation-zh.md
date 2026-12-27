# Project 文件系统后端验证

[English version](./project-filesystem-validation-en.md) | [设计](./project-filesystem-design-zh.md) | [API](./project-filesystem-api-zh.md)

## 范围

这些检查执行真实 ProjectFS 服务及既有存储适配器，不引入第二套文件系统实现，也不改变生产行为。

- [持久化后端测试](../src/sms/project_fs/backend_tests.rs)覆盖子进程未执行 Rust 析构便退出后的 RocksDB。已确认的文件创建/追加、目录移动/删除及 Agent 写策略必须保留，未关闭的创建/追加 buffer 不得发布。
- 同一测试模块验证 Memory 的 close 可见性、abort 保留原字节、删除和旧内容回收。Memory 仍然是易失存储。
- [S3 验收](../src/sms/project_fs/s3_tests.rs)启动隔离 RustFS 容器，创建专属 bucket，执行生产 OpenDAL S3 适配器。验证完整二进制追加、GC 期间的固定旧版本、关闭前不上传，以及无关 Objects 类命名空间保持不变。测试仍使用 AWS SDK 创建 bucket、使用 `object_store` 操作独立哨兵对象；两者均不是 ProjectFS 的生产内容适配器。

S3 凭证是仅用于测试的固定值，通过子进程环境传递，不写入生产配置。容器由 `testcontainers` 负责清理，不复用已有容器或 bucket。

## 复现

在仓库根目录执行，需要 Docker 可用：

```bash
bash scripts/cargo.sh test --locked -p spear-next --features sms-rustfs --lib -- \
  project_fs_backend_ --include-ignored --nocapture
```

S3 测试依赖 Docker 和 `rustfs/rustfs:latest` 镜像，与仓库本地部署一致，因此普通单测默认显式忽略它。上述命令会显式执行。Docker 启动或子进程失败会报错，不会静默算作通过。

仅验证元数据后端：

```bash
bash scripts/cargo.sh test --locked -p spear-next --lib -- \
  project_fs_backend_ --nocapture
```

每个持久化测试仅在子进程中精确执行自身测试函数，并要求退出码为 73。父进程重新打开真实后端，比较完整字节及元数据。临时元数据/内容目录由父进程持有，在验证后清理。

> 当前存储实现已收敛为 RocksDB（持久化）和 Memory（易失）。本文涉及 Sled/evmap、旧工厂和旧环境变量的内容仅作历史记录，不再是可执行配置。当前命令、数据保护和验收边界见[后端清理说明](storage-backend-cleanup-zh.md)。

## 当前结果

后端收敛之后，三个用例全部通过：RocksDB 进程突退、Memory close/abort 可见性，
以及真实 RustFS 版本与命名空间隔离。启用 feature 的库测试显式包含默认忽略项，
共 1,023 项通过，无失败或跳过。Objects RustFS 生命周期专项的一个用例也通过。
Docker 事件确认两个隔离容器均实际创建、启动，并由测试框架回收。

macOS SDK 自动发现及完整双引擎 `make test` 也通过。
数量和资源测量见[后端清理说明](storage-backend-cleanup-zh.md)。
真实 S3 测试使用 Memory 元数据，不证明持久化元数据与 S3 组合的崩溃恢复，
也不证明物理断电持久性。

以下部分仅保留后端清理之前的历史记录，不代表当前后端矩阵。

## 历史归档说明

更早阶段的记录里曾提到 Sled 和 evmap。这些名称在这里仅作为迁移历史保留，不再属于当前 ProjectFS 的后端或验证范围。

在[OpenDAL 内容迁移](content-storage-zh.md)和 Objects 共享实例装配完成后，使用 `--locked` 和 `--test-threads=1` 重新执行了同一套既有验收。三个用例再次全部通过，包含真实 RustFS 子进程。测试使用独立容器及 bucket，没有修改运行中的 Compose 部署。

在[索引元数据及首次激活保护](project-filesystem-indexes-zh.md)完成后，同一命令的三个用例也全部通过。本次验证实际覆盖当前原子索引、流式 GC 及内容预检，并非沿用索引改动前的结果。临时 RustFS 容器已清理，原有 Compose 容器继续运行。

此前后端验证阶段曾使用 `sms-rustfs,sled,rocksdb,evmap` 尝试 RocksDB 验收，但本机 C++ 工具链找不到 `memory`、`deque` 等标准头文件，导致 `librocksdb-sys` 编译失败，该 ProjectFS 专项测试未执行。未验证的新增用例已移除，既有测试和生产后端支持保持不变。后续[KV 契约测试](../src/storage/kv/contract_tests.rs)使用可用的 SDK 头文件路径，已成功验证原生 RocksDB 的原子写入、分页和重开。这些结果不能替代尚缺少的 ProjectFS 专项 RocksDB 崩溃测试。

未执行析构的进程退出不是物理断电：操作系统、文件系统及存储设备仍在运行。S3 通过只确认当前环境下 RustFS 的协议行为，不代表所有 S3 provider 或远端持久性策略。S3 测试使用易失 MemoryKV 元数据，不证明 S3/元数据组合的持久化崩溃恢复。

完整 chat 工具编排、SDK wrapper 独立运行测试、物理断电注入及 open/AbortOwner 到达竞态不在这些后端测试的覆盖范围。不根据通过用例数推算覆盖率百分比。

## 历史默认部署验收

Docker Compose 和 Helm 现在默认复用同一个 RustFS 服务，使用不同 bucket：Objects 使用 `sms-objects`，ProjectFS 使用 `sms-project-fs`，内容 key 为 `projects/<project-id>/content/<content-id>`。独立启动的 SMS 保留本地开发默认值。配置、初始化及迁移边界见[部署指南](./docker-local-guide-zh.md)。

- 定向 Cargo 测试共通过 31 个用例，涵盖 SMS 配置、ProjectFS 环境选择以及 gateway 内存/clone 行为。新增 5 个配置用例覆盖独立命名空间、安全默认值、显式覆盖、非法输入及真实 CLI/TOML 优先级。正式单测报告包含这 5 个用例及继承的 2 个 gateway 用例，不代表新增了 31 个测试。
- Compose 配置校验、Shell 语法检查、Helm lint，以及默认/开发/本地模式的 Helm 渲染均通过。bucket 首次初始化及重复执行成功；Objects 和 ProjectFS 选择同一 bucket 时，Compose 初始化及 Helm 渲染均按预期拒绝。
- 使用 `wasmi,rocksdb,sms-rustfs` 构建 Linux SMS 镜像并成功部署。真实 HTTP 与直接 S3 检查验证了 close 前不上传、不发布，完整二进制追加，bucket 内容隔离以及两个 Project 之间的隔离。
- 使用 RocksDB 元数据和 RustFS 内容时，SMS 正常重启后文件完整字节保持不变。删除 ProjectFS 文件未改变独立创建的 Objects 对象。测试资源已清理，既有数据卷未删除，随后 SMS 健康检查及 HTTPS 管理端点均通过。

本次部署检查不代表上述本机原生工具链问题已经解决，也不能替代 RocksDB 后端专项测试。它验证正常重启持久性，不验证异常终止或断电恢复。Helm 仅执行 lint 和渲染，未实际部署到 Kubernetes；本阶段未运行全量 `make test`。已有非空本地内容不会自动迁移。共用 RustFS 凭证仅提供命名空间划分，不构成凭证层访问隔离。
