# ProjectFS B7 验收

## 范围

这是基于 commit `3b433c366ee6ae729816381c478a01bde8b1e722` 的未提交工作区 B7 工程总账，不回写已关闭的 B3-B6 单测报告。不授权修改依赖或锁文件。后端、SDK、浏览器和真实进程证据分通道记录。

## 复现条件

- Rust：`rustc 1.91.1`、LLVM `21.1.2`、`cargo-llvm-cov 0.8.5`，macOS ARM64。
- Rust 后端组合：`wasmi,rocksdb` 和 `wasmi,rocksdb,sms-rustfs`，均关闭默认 feature。WasmEdge 是独立通道，不通过 `--all-features` 混用。
- 前端：使用锁文件选定的 Vitest/V8 和 Vite，两个 worker，统计应用源码和共享 UI 包。真实路径与 React 去重避免链接源码被当作 `node_modules` 遗漏。
- Docker：Linux ARM64。新 `runtime` 构建使用当前业务源码及 Wasmi/直传 feature 组合。证书问题只能使用[既有的临时公开 CA secret](docker-local-guide-zh.md)，不得关闭 TLS 验证。
- LLVM 每轮在新目录保存 `run.txt`、排除表达式、summary JSON、LCOV 和 HTML。先用 `clean --locked --workspace` 清理工作区插桩产物和 profiles，保留依赖缓存与历史报告；共享缓存执行必须顺序完成全部导出。不安装工具、不删除旧报告、不静默更换 runner、不吞测试失败。

```bash
bash scripts/coverage.sh default /tmp/spear-cov-default-new
bash scripts/coverage.sh direct /tmp/spear-cov-direct-new
bash scripts/quick-coverage.sh /tmp/spear-cov-project-fs-new

COVERAGE_REPORT_DIR=/tmp/spear-admin-new npm --prefix web-admin run coverage -- src source-boundaries.test.ts --maxWorkers=2
COVERAGE_REPORT_DIR=/tmp/spear-console-new npm --prefix web-console run coverage -- src source-boundaries.test.ts --maxWorkers=2

bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb --lib --bins --tests --no-fail-fast
bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs --lib --bins --tests --no-fail-fast
bash scripts/cargo.sh test --manifest-path sdk/rust/Cargo.toml --locked --workspace --no-fail-fast
E2E_SUITES=storage,project-fs bash scripts/e2e.sh
E2E_SUITES=image,compose E2E_IMAGE=spear-b7:20270102 bash scripts/e2e.sh
```

## 分母

Rust 已知测试专用路径只在导出报告时排除，测试仍执行。混有生产/内联测试的文件保持可见，因此不宣称完全净化的生产代码分母。Rust 分支未采集，LLVM region 不是 branch。手写构建逻辑由构建契约验证，不冒充生成代码。

V8 源码清单是完整逐文件 `coverage-summary.json`，不只统计已导入应用文件。应用行不包含共享 UI；共享 UI 按消费方分别列出。不同转换可能生成不同可执行行数，不能将两行简单相加或平均为 union。缺失或未 emitted 的源码不能自动认定为零或 100% 覆盖。

Daemon 和 guest 行为验收不等于源码覆盖率。真实 daemon 的 profile 传递/回收和 wasm guest 插桩是独立未测项目，除非下方明确记录。

## 行为与职责矩阵

以下用当前实现证据补齐 B0 阅读/测试地图，不重建改动前的测量。所列测试文件已在相关/完整通道执行；真实进程证据仍单独记录。

| 契约 | 职责归属 | 回归入口 |
| --- | --- | --- |
| Begin/Prepare/Renew/Abort 保持 owner、冻结规格、pins 和终态历史 | 写用例负责授权与持久化；WriteSession 负责纯规则 | [纯规则](../src/sms/project_fs/write_session_tests.rs)、[持久会话](../src/sms/project_fs/repository/tests/session_tests.rs)、[授权顺序](../src/sms/project_fs/repository/tests/session_transitions.rs) |
| Commit 跟随移动后的 node 身份；同基础版本只有一个胜者；重试返回已提交历史 | Commit 持领域守卫重读并原子发布 | [内容身份](../src/sms/project_fs/content_version_tests.rs)、[提交契约](../src/sms/project_fs/repository/tests/session_commit_tests.rs) |
| 无关文件可前进；路径变化重新规划完整锁集；无 Project 写大锁 | LockPlanner 发现；DomainLocks 获取；用例复验 | [协调](../src/sms/project_fs/repository/tests/coordination_tests.rs)、[守卫生命周期](../src/sms/project_fs/domain_locks_tests.rs) |
| 不确定发布需要恢复；请求取消不能在原子完成前释放守卫 | 仓储 publication/barrier 共享同一 KV | [发布](../src/sms/project_fs/repository/tests/publication_tests.rs)、[原子删除](../src/sms/project_fs/repository/tests/project_deletion_tests.rs) |
| Snapshot、活动 read pin、保留的 close 结果具有不同生命周期 | 读用例与仓储保护记录 | [读取生命周期](../src/sms/project_fs/repository/tests/read_lifecycle.rs)、[在途 pins](../src/sms/project_fs/read_pin_tests.rs) |
| DELETING 禁止重新发布/复用 ID，覆盖已遗忘会话和重启后的 late PUT | Maintenance 将持锁保护判断与对象 DELETE 分离 | [持久栅栏](../src/sms/project_fs/repository/tests/layout_tests.rs)、[索引 GC](../src/sms/project_fs/repository/tests/nodes.rs) |
| 本地取消、pending opening、admission 和最后 body 引用按各自生命周期释放 | Spearlet runtime、ExecutionFileOwner、LocalWriteSession、Buffer | [本地所有权](../src/spearlet/task_files/tests.rs)、[RPC 清理](../src/sms/project_fs/repository/tests/runtime_lifecycle.rs) |
| Pending transfer 重试保留身份；dispose 拒绝迟到 UI 更新；仅缺失会话可确认退出 | Transfer hook 管生命周期；Browser 管 query/render/翻译 | [Hook](../web-admin/src/features/projects/useProjectFsTransfer.test.ts)、[Browser](../web-admin/src/features/projects/ProjectFsBrowser.test.tsx)、[传输 API](../web-admin/src/api/project-fs-transfer.test.ts) |
| 默认上传能力沿既有映射返回 EIO；两条 feature 通道均清理 return/trap 执行 | Host ABI 与既有错误映射，不增加回退写链路 | [Wasm 契约](../src/spearlet/execution/runtime/wasm/backends/tests_hostcall_contracts/project_files.rs) |
| 私有 fixtures 不进入正常构建；依赖方向保持向内 | cfg(test) 注册及架构检查 | [架构](../tests/architecture_boundaries.rs)、[测试隔离](../tests/project_fs_test_boundaries.rs) |

## 当前结果

| 通道 | 当前观测 |
| --- | --- |
| 覆盖率入口契约 | 11 项通过：显式通道、一次采集三种导出、编译/导出参数分离、清理/测试/导出失败传播、profile 隔离、源码排除、版本检查和保留旧报告；全部 21 项工具契约通过 |
| Admin 应用 | 299 项测试通过；可执行行 2,066/2,871，分支 2,343/3,546 |
| Admin 消费的共享 UI | 行 124/133，分支 81/87，14 个 emitted 文件 |
| Console 应用 | 79 项测试通过；可执行行 724/968，分支 510/791 |
| Console 消费的共享 UI | 行 95/130，分支 53/87，13 个 emitted 文件 |
| 前端生产构建 | 两端通过，最终 TypeScript 检查也通过 |
| 默认完整 Rust package | 57 个 Cargo target 共 1,358 项通过、零失败、两项 ignored；库 1,177 项通过。未重复累计子进程摘要 |
| 直传完整 Rust package | 57 个 target 共 1,436 项通过、零失败、九项 ignored；库 1,251 项通过/两项 ignored。Wasm 测试修正后的当前完整插桩复验再次得到相同总数 |
| ProjectFS LLVM | 隔离复测：库 200 项、架构六项、隔离四项通过，库中两项显式 Docker 测试仍 ignored。单次采集成功导出 summary JSON、LCOV 和 HTML |
| 完整直传 LLVM | Workspace 清理后复测：行 48,454/61,619（78.63%），region 64,308/82,406；345 个 emitted 文件；JSON、LCOV、HTML 全部导出 |
| 完整默认 LLVM | Workspace 清理后复测：行 47,448/61,244（77.47%），region 62,936/81,908；343 个 emitted 文件；JSON、LCOV、HTML 全部导出 |
| SDK native | 独立 workspace 共 43 项通过、零失败，不等于 wasm guest 源码覆盖率 |
| 新 Linux 镜像 | 当前源码 `spear-b7:20270102`、Linux ARM64，使用既有临时公开 CA secret 构建成功 |
| 存储 E2E | 显式启用外部服务测试，两个真实 RustFS 契约通过 |
| 原生 ProjectFS E2E | 一个真实 SMS/双 Spearlet 场景通过，包含重命名、追加唯一胜者和 SMS 重启 |
| 镜像 E2E | 两项通过，包含场景 panic 清理及共享发布/重启场景 |
| Compose E2E | 对象生命周期和 SMS 重启后的加密凭证恢复通过；所属容器、网络及卷清理完成 |
| 正式单测报告 | Trigger `2711709e-565a-4274-b65f-f138452dfb01` 已发布：84 个独立用例通过，含两个修改的 Wasm 用例；四个继承缺陷 fixed，零 open，无 notices |

## 覆盖率结果

下方 Rust 数值来自 workspace 清理后的复测，同时隔离 profiles 和二进制覆盖率映射。三条通道全部通过，JSON 与 LCOV 行计数一致，HTML 报告均存在。早期混合 profiles 及 profile-only 导出已被替代，不进行合并。

[可移植逐文件清单](project-filesystem-coverage-2027-01-02.json)保留三条 Rust 通道及两个前端消费方的相对源码路径和工具计数。以下 Rust 数据来自 **ProjectFS 筛选直传通道**，不是完整 package 覆盖率：

| 范围 | Emitted 文件数 | 命中/可执行行 | 命中/总 Region |
| --- | ---: | ---: | ---: |
| SMS ProjectFS | 32 | 2,872/3,058 | 4,155/4,609 |
| Spearlet task_files | 6 | 764/798 | 979/1,047 |
| 共享存储 content | 2 | 205/380 | 283/548 |

ProjectFS 筛选的 emitted Rust 清单有 345 个文件，命中 10,007/61,619 行，包含未选择执行的无关模块。因此 16.24% **不是**全仓完整测试基线。Rust 分支计数为零是因为未采集 branch coverage，不表示所有分支均未命中。

通道隔离可在 [writes/commit.rs](../src/sms/project_fs/writes/commit.rs)观察：直传命中 125/133 行，默认命中 0/133；此前污染的默认报告错误继承了 125 行命中。默认不支持直传，因此这里为零符合预期，不是恢复回退写链路的理由。

默认清单还不再包含 feature 专属的 `src/storage/content/upload.rs` 和 `src/sms/blob_store_rustfs.rs`，直传清单仍保留它们。共享文件中受 feature 控制的代码块也会改变可执行行数。因此各通道分母不同符合预期，不能平均为 union。

ProjectFS/task_files 共 38 个包含可执行代码的生产文件均出现在清单中。唯一剩余的非测试 Rust 文件 [ProjectFS mod.rs](../src/sms/project_fs/mod.rs)只包含模块声明和重导出，没有可执行行覆盖率分母。

## 证据与修正

- 工程证据根目录：`/tmp/spear-b7-20270102`。完整回归日志为 `rust-default-final.log` 和 `rust-direct.log`，SDK 为 `sdk-native.log`。最终 LLVM 目录为 `rust-project-fs-clean/`、`rust-direct-clean/`、`rust-default-clean/`，各有同名 `.log` 及 `html/html/index.html`。
- 前端清单位于 `web-admin-canonical/` 和 `web-console-canonical/`。上方应用/共享 UI 行刻意采用各自分母。
- 新镜像身份：`sha256:40c5b2b25ae0712170b780f73a03479f67e8b2312ded7cc5bab2ee2f0a08fe14`。`e2e-final/` 保留存储/原生/镜像日志、镜像身份、优雅退出结果、Compose 状态及清理检查。
- 默认回归首轮因两处旧上传假设失败。既有用例现保留直传成功与默认 EIO 拒绝、二进制内容不变、return/trap 清理；完成标记防止前序断言 trap 冒充预期 trap。没有为测试修改生产行为。
- LLVM 首轮采集测试全部通过，但 `report` 拒绝编译专用 feature 参数。失败日志保留，修正脚本及新的成功执行验证全部导出。主动中止的前期执行不计失败或通过。
- 随后发现共享缓存的 `--no-report` 跨通道累积 raw profiles，已停止当时执行链。早期 `rust-*-coverage/`、`rust-*-final-reports/`、`rust-project-fs-final/` 和 `rust-project-fs-exported/` 导出保留为历史证据，不作为独立基线。Profile-only 的 `rust-*-isolated/` 执行隔离了命中，但保留旧二进制映射，使默认分母仍包含直传专属源码。因此最终采集使用工具原生 workspace 清理，保留依赖缓存但重建工作区插桩产物。最终分母排除五个由 cfg(test) 注册的 helper/契约文件，测试仍执行。
- 首次单测发布因测试目录绑定过宽被拒绝。按精确测试专用路径重新执行后，同一 trigger 发布成功，无 errors/notices。不回写历史 B3-B6 报告。

## PR 127 CodeQL 后续修正

CodeQL 告警 82（`rust/unsafe-deserialization`）指出[进程控制夹具](../src/sms/project_fs/test_support/process.rs)在无界换行读取后直接解析 JSON。该模块要求 `test`、`sms-rustfs` 和 `rocksdb`，不是生产 RPC 入口。本次直接修复夹具，不 dismiss 告警，也不将其排除出扫描。

命令和回复现在共用有界读取器：每帧最多 64 KiB，包含换行。最多多接收一个字节来识别超长帧，即使对端不发送分隔符且保持连接，也能及时拒绝。JSON 解析前先检查长度和帧完整性；拒绝未知 schema 字段，并保留 serde_json 的递归深度限制。正常 EOF 与截断帧分别处理。

[协议回归](../src/sms/project_fs/process_protocol_tests.rs)覆盖恰好达到上限、超限、超限后仍保持连接、截断、畸形数据、未知字段、嵌套及二进制命令/回复顺序保持。既有真实进程验收继续启用。上方 B7 计数和覆盖率保持原测量时点；本次仅修正测试夹具，不改变生产 API，也不回写已关闭的 UT 报告。

本地后续验证通过：八项协议用例、四项隔离检查及既有真实 RustFS/多进程场景。本地未安装 CodeQL CLI；告警是否解除必须由 PR 新一轮远端分析确认，不能由单测通过推断。

```bash
bash scripts/cargo.sh test --locked -p spear-next --no-default-features \
  --features wasmi,rocksdb,sms-rustfs --lib sms::project_fs::process_protocol_tests
bash scripts/cargo.sh test --locked -p spear-next --no-default-features \
  --features wasmi,rocksdb,sms-rustfs --test project_fs_test_boundaries
bash scripts/cargo.sh test --locked -p spear-next --no-default-features \
  --features wasmi,rocksdb,sms-rustfs --lib \
  sms::project_fs::process_tests::distributed_writes_across_processes \
  -- --ignored --exact --nocapture
```

## 未测范围

本轮 B7 未测 WasmEdge、wasm guest 插桩、daemon profile 传递、远端 CI 执行及挂载二进制 Docker 通道。原生 SDK 测试不证明 guest-only 文件系统封装的源码覆盖率。百分比门禁和活动 CI 采集尚未部署。[覆盖率指南](code-coverage-zh.md)和[审查](code-review-2027-01-02-zh.md)的历史百分比保持原时点。永久墓碑压缩和大文件分块仍是独立的未实施设计。
