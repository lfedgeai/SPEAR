# E2E 测试组织

## 测试分层

将不同失败来源分开组织。存储集成测试不能证明发布镜像可以启动，连通性冒烟测试也不能证明写入一致性。

| 层级 / 套件 | 现有入口 | 职责 |
| --- | --- | --- |
| 快速契约 | [Dockerfile 契约](../tests/docker_image_contracts.rs)、[分发契约](../tests/e2e_entrypoint_contracts.rs)、[脚本生命周期契约](../tests/e2e_scripts_test.py) | Feature 选择、非法输入、失败传播和清理；无需 Docker |
| 存储 / `storage` | [BlobStore](../tests/rustfs_blobstore_e2e.rs)、[不可变上传](../tests/project_fs_upload_integration.rs) | 真实 RustFS 生命周期、校验和、不可变 PUT/重试及 CORS |
| 原生进程 / `project-fs` | [daemon 验收](../tests/project_fs_daemon_integration.rs) | 当前宿主机构建的 SMS、两个 Spearlet、Wasm ABI 和 RocksDB 恢复 |
| 发布镜像 / `image` | [镜像验收](../tests/project_fs_image_e2e.rs) | 在 Linux 运行时镜像上验证相同业务契约，并检查权限与停机 |
| 挂载二进制 / `docker` | [连通性测试](../tests/testcontainers_e2e.rs) | 隔离容器中的 Linux 二进制、结构化健康/注册状态及正常停机 |
| 部署冒烟 / `compose` | [Compose 脚本](../scripts/e2e-compose-rustfs.sh) | 隔离的真实 Compose 拓扑、对象存储和凭证持久化 |

真实模型/provider、麦克风/设备以及浏览器 UI 测试仍为独立的显式套件，不会隐式加入这些隔离 E2E 执行；它们可能需要凭证、网络服务或硬件。

## 执行命令

使用仓库 Rust 工具链和正常运行的本地 Docker daemon。原生与镜像运行器支持 Linux 和 macOS；被测镜像必须为 Linux 且可由 Docker 执行。不需要新增依赖或修改锁文件。

```bash
make test-e2e-contracts
make e2e-list
make e2e                     # storage + project-fs，不是所有可选套件
make e2e-storage
make e2e-project-fs

make image-spear-wasmi IMAGE_REPO=spear IMAGE_TAG=e2e USE_CARGO_MIRROR=0
make e2e-image E2E_IMAGE=spear:e2e
make e2e-compose E2E_IMAGE=spear:e2e
make e2e-docker              # Linux 宿主机，构建本机二进制
# macOS 上显式提供 Linux 二进制：
E2E_BIN_DIR=/tmp/linux-binaries E2E_DOCKER_IMAGE=spear:e2e make e2e-docker

E2E_SUITES=storage,project-fs,image E2E_IMAGE=spear:e2e make e2e
```

[分发入口](../scripts/e2e.sh)显式选择 `wasmi,rocksdb,sms-rustfs`，使用 `--locked`，并通过 `--ignored --nocapture --test-threads=1` 执行被忽略的测试。Docker 不可用、镜像不存在、套件名称非法或测试失败均返回非零状态，不得作为跳过后的成功。

### ProjectFS 本地契约通道

默认通道保留目录、元数据、读取、授权和不支持直传的契约；`Fixture::create` 仅预置读取数据，不代表完成了一次生产上传。需要 Spearlet 缓冲、签名票据、PUT 和 Commit 的测试显式要求 `sms-rustfs`，原有断言不变。混合测试模块不整体关闭，元数据发布、协调和恢复测试仍在默认构建执行。

```bash
bash scripts/cargo.sh test --locked -p spear-next --lib sms::project_fs::
bash scripts/cargo.sh test --locked -p spear-next --features sms-rustfs --lib sms::project_fs::
bash scripts/cargo.sh test --locked -p spear-next --features sms-rustfs \
  --test project_fs_daemon_integration --test rustfs_blobstore_e2e
```

第二条使用本地 HTTP 后端夹具验证真实客户端直传流程，不要求 Docker，也不替代 RustFS 验收。第三条运行非 ignored 的 daemon 生命周期与缺失 Docker 回归；真实后端用例仍须通过显式 E2E 套件执行。CI 分别运行这三个入口，不能用直传通道全绿代替默认通道。

### ProjectFS 测试代码地图

以下均为测试代码，正常产品构建不包含这些模块。目录表达物理归属；实际隔离由 [ProjectFS 注册](../src/sms/project_fs/mod.rs)和[仓储注册](../src/sms/project_fs/repository.rs)上的 `cfg(test)` 决定，而不是靠文件名或注释。

| 位置 / 类型 | 用途 | 编译条件 |
| --- | --- | --- |
| [test_support/mod.rs](../src/sms/project_fs/test_support/mod.rs) / `Fixture` | 隔离项目、元数据与本地内容，准备读取数据 | `test` |
| [write_driver.rs](../src/sms/project_fs/test_support/write_driver.rs) / `WriteTestDriver` | 使用真实 Spearlet 缓冲、gRPC 控制与直传 PUT；不是 SMS 的第二条写链路 | `test`；实际上传场景要求 `sms-rustfs` |
| [http.rs](../src/sms/project_fs/test_support/http.rs) / `HttpTestHarness` | 用真实管理路由及 gRPC 服务验证 HTTP 契约 | `test` |
| [process_backend.rs](../src/sms/project_fs/test_support/process_backend.rs) / `TestRpcServer` | 进程测试的 SMS 权威与隔离 RustFS 装配 | `test + sms-rustfs + rocksdb` |
| [process.rs](../src/sms/project_fs/test_support/process.rs) / `TestWorkerProcess` | 管理测试拥有的子进程，传递命令给生产 `TaskFilesClient` | `test + sms-rustfs + rocksdb` |
| [observed_kv.rs](../src/sms/project_fs/repository/test_support/observed_kv.rs) / `ObservedKv` | 基于真实 MemoryKv 的观测、阻塞与故障注入 | `test` |
| [upload_server.rs](../src/sms/project_fs/repository/test_support/upload_server.rs) / `TestUploadServer` | 受控 HEAD / 条件 PUT 后端；不证明 S3 签名或 RustFS 兼容性 | `test + sms-rustfs` |
| [repository/tests/](../src/sms/project_fs/repository/tests/) | 仓储私有契约及[真实 RPC 生命周期测试](../src/sms/project_fs/repository/tests/runtime_lifecycle.rs) | `test`，保留各模块原 feature gate |

物理移动通过 `#[path]` 保留原逻辑模块，因此 `super` 私有访问、测试全名以及 process 自重启的 `--exact` 选择器不变。`test_support/mod.rs` 只承载原 `test_support` 模块；同目录其余文件仍按原模块分别注册，不通过新增 re-export 或兼容别名维持引用。`tests/common/` 中的进程验收继续通过公开 API 驱动产品，不为夹具扩大生产可见性。

```bash
bash scripts/cargo.sh test --locked -p spear-next \
  --test project_fs_test_boundaries --test architecture_boundaries
bash scripts/cargo.sh check --locked -p spear-next --lib --bins
bash scripts/cargo.sh check --locked -p spear-next --features sms-rustfs --lib --bins
```

[AST 边界检查](../tests/project_fs_test_boundaries.rs)核对所有已移动文件与模块注册一一对应、精确的 test/feature gate，以及子进程选择器；负例确保 `any(test, feature)` 和仅 feature 的条件不能冒充测试隔离。CI 已接入边界检查。移动时还须逐名比较默认与直传通道的 `--list` 清单，并实际执行两条测试通道；仅编译成功不能证明测试未遗漏。

### 运行时与 UI 契约

```bash
bash scripts/cargo.sh test --locked -p spear-next --test kubernetes_runtime_contracts
make test-ui-contracts
make test-ui WEB_TEST_WORKERS=2
```

[Kubernetes 契约](../tests/kubernetes_runtime_contracts.rs)通过隔离子进程中的假 `kubectl` 验证公开运行时入口，覆盖成功日志字节、查询错误、超时、清理错误，以及含引号、换行和 Unicode 的非空环境变量完整 Job 结构，不连接真实集群。状态查询错误会在尽力清理 Job 后返回；清理失败不能覆盖查询错误。外层超时仍返回失败的 timeout 响应。Job 使用 `kubectl` 接受的结构化 JSON，`env` 位于容器内部；apply 成功或失败后都会移除临时清单。

`test-ui` 委托统一 Web Admin Vitest 入口，限制 worker 并正常传播失败，不构建静态包、不安装 Playwright、不启动 daemon、不扫描端口，也不终止已有进程。缺少 npm 时明确失败，不作为跳过后的成功。[入口测试](../tests/ui_test_entrypoint_test.py)使用测试持有的临时监听进程和命令替身验证这些规则，不安装依赖。CI 独立运行这些契约，不与浏览器 E2E 混淆。

### 真实后端套件

镜像构建与验收保持分离。`E2E_IMAGE` 必须已经存在于本地；夹具记录并使用其不可变 image ID。`E2E_RUSTFS_IMAGE` 可覆盖镜像套件使用的 RustFS 引用，默认 `rustfs/rustfs:latest`；需要可复现的后端验证时请使用 digest。企业 Cargo CA 要求见[部署指南](./docker-local-guide-zh.md#企业-cargo-ca)，不得关闭 TLS。

`docker` 和 `compose` 仍需显式选择，不属于 `auto`。所有 Make 入口现在使用同一个分发器及产物目录。`docker` 默认使用 Wasmi；设置 `WASM_BACKEND=wasmedge` 时，还需通过 `E2E_WASMEDGE_LIB_DIR` 或既有 Cargo 构建输出提供匹配的 Linux 动态库。`E2E_DOCKER_IMAGE` 选择运行时基础镜像，默认 `debian:trixie-slim`，须与二进制的架构及系统库匹配。

`make e2e-linux` 优先使用 `E2E_BIN_DIR`，否则使用已安装的 `cross` 构建带锁文件约束的 x86_64 GNU 二进制。不再安装 Rust target 或静默切换到 musl。不支持的宿主环境或缺失前置条件均报错，不再作为跳过后的成功。

`compose` 需要 Docker Compose 2.24.4+ 和已有的统一 `E2E_IMAGE`。它在现有本地拓扑上叠加 [compose.e2e.yaml](../deploy/docker/compose.e2e.yaml)，使用生成的项目名、动态回环端口和项目专属卷，并忽略继承的开发项目名、URL 和主密钥，不执行构建或拉取。原有对象生命周期检查保留；SMS 重启前后使用[凭证冒烟助手](../scripts/compose-credentials-smoke.py)，重启后刷新宿主机端口。覆盖层为统一镜像规范化数据路径，不代表已验收分离镜像。

## 共享场景

原生与镜像入口共用 `tests/common/` 下的模块：

- [project_fs_guest.rs](../tests/common/project_fs_guest.rs)：唯一的 Wasm 程序，覆盖初始写入、未关闭写入与同步并发追加。
- [project_fs_client.rs](../tests/common/project_fs_client.rs)：有界公开 RPC/HTTP 调用、对象注册、权威分配对账、读取及 RustFS bucket 初始化。
- [project_fs_scenario.rs](../tests/common/project_fs_scenario.rs)：发布断言和重启后验证，与进程启动方式无关。
- [project_fs_daemon.rs](../tests/common/project_fs_daemon.rs)：原生子进程配置、生命周期和独立临时目录。
- [project_fs_image.rs](../tests/common/project_fs_image.rs)：SMS/双 worker/RustFS 容器拓扑与重启。
- [image_resources.rs](../tests/common/image_resources.rs)：所拥有的 Docker ID、隔离网络、随机回环端口和诊断信息。

共享场景验证精确种子字节、未 close 不发布、改名前两个 append 均打开同一基础版本、恰好一个成功和一个 `ESTALE`、稳定节点身份、`content_revision == 2` 以及精确最终字节。终止 SMS 并使用同一个 RocksDB 目录重启后，完整条目和字节必须保持一致；未关闭路径和改名前旧路径必须仍不存在。

镜像夹具额外验证 UID 10001、可写工作目录、不残留构建 CA 挂载/环境以及应用正常退出码 0；重启后重新查询映射端口。`ESTALE` 期望取决于服务平台：原生 daemon 使用宿主机 errno，镜像使用 Linux 的 116。

## 隔离与证据

默认套件只创建自己的资源。镜像夹具在启动前记录容器 ID，只删除这些容器、其匿名卷以及自己的网络。正常清理检查命令成功；panic 展开时保留诊断并尝试清理，不触碰用户已有容器或命名卷。强制终止测试运行器时，无法保证析构函数执行。

分发入口输出产物目录并按套件保存日志。可通过 `E2E_ARTIFACT_DIR` 指定目录，否则在系统临时目录下创建。每次镜像验收还创建独立子目录，包含镜像身份、容器日志、容器状态，以及检查清理成功后写入的成功结果。不导出完整容器环境元数据。

原生 daemon 在上述目录下各自创建 `native-<UUID>/`，每次启动直接写入新的 `daemon-1.log`、`daemon-2.log` 等文件，同时记录二进制路径和代次。重启不覆盖旧日志，启动失败及 panic 展开也不依赖额外复制。日志不属于自动删除的配置/数据库临时目录；正常停机和 panic 后仍可读取。仅测试持有的 child 会被终止，不扫描端口或进程名称，不导出配置、环境变量或数据库。

挂载二进制测试复用镜像资源持有者，不再使用固定网络/容器名称。Compose 始终先保存日志和状态，再仅删除本次生成项目的容器、网络及卷。EXIT/INT/TERM 清理保留原始错误；断言成功后若清理失败，同样判为失败。旧 `E2E_CLEANUP`/`KEEP_DOCKER_RESOURCES` 设置不再阻止清理。SIGKILL 或 Docker daemon 不可用仍可能阻止清理。独立的 `make compose-rustfs-smoke` 仍是对已运行开发栈的显式检查，不负责该栈生命周期。

## CI

[Isolated E2E](../.github/workflows/e2e.yaml)在相关 pull request、main push 和手动触发时执行。初始矩阵为原生 Linux ARM64 + Wasmi。它依次运行快速契约、存储和原生进程验收，构建真实统一 `runtime` 镜像，再执行镜像、挂载二进制和隔离 Compose 验收；失败时同样上传诊断。不推送镜像、不部署服务、不需要模型 API key，也不修改 registry 凭证。

该工作流不替代已有 core 或 release 流水线。必需检查和分支保护属于仓库管理设置，不会仅因新增此文件而自动启用。加入 x86_64、WasmEdge、分离镜像或 Node/llama 目标时，必须显式构建并运行对应组合；当前 job 不能替它们提供验收证明。

## 扩展规则

Cargo 测试入口保留在 `tests/`，共享夹具放在 `tests/common/`。两种启动方式都要满足的行为断言加入共享场景，仅与启动方式有关的检查留在对应夹具。使用公开 API、有界就绪等待及精确内容/状态断言，不在夹具里复制业务状态转换，也不通过固定 sleep 协调并发写入。

依赖外部服务的测试在普通快速执行中仍保持 ignored，但其所属套件必须显式启用。避免用一个“运行全部”命令隐式消耗外部凭证、修改现有 Compose 栈或跳过缺失的前置条件。

## B7 本地验收

2027-01-02，`E2E_SUITES=storage,project-fs,image,compose E2E_IMAGE=spear-b7:20270102 bash scripts/e2e.sh` 使用新构建的 Linux ARM64 runtime 通过。存储执行两个契约，原生 daemon 执行一个场景，镜像执行两个场景（含 panic 清理）。原生和镜像场景均观测到追加只有一个胜者，重命名后 node 身份不变，SMS 重启后成功恢复。

Compose 验证对象生命周期及 SMS 重启前后的加密凭证，并仅移除本次生成项目的资源。镜像 ID 和清理证据记录于 [B7 总账](project-filesystem-acceptance-2027-01-02-zh.md)。本地执行不是远端 CI 结果，也不是 daemon/guest 覆盖率 profile；B7 未重跑挂载二进制 Docker 或 WasmEdge 通道。
