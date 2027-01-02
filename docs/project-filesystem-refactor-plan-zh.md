# ProjectFS 优化实施计划

状态：ProjectFS B0-B7 实施及本地验收完成，2027-01-02。未测环境和后续全仓热点仍明确分开；coverage CI 与百分比门禁尚未部署。

[English](project-filesystem-refactor-plan-en.md) | [全仓审查](code-review-2027-01-02-zh.md) | [分层依据](code-review-2027-01-02-zh.md#project-fs-layering)

## 1. 范围与原则

首期以 ProjectFS 为主线，覆盖 SMS、Spearlet、管理端、对应测试和覆盖率。其余全仓热点放在独立后续批次，不要求一次重构全部模块。

- 保留 RocksDB、单 SMS 元数据权威、Spearlet 直接上传、细粒度锁和唯一生产写链路。
- 不改变公开 RPC/HTTP/Wasm 契约、持久化 schema、内容版本和 append 冲突语义；内部引用一次性更新，不加旧入口兼容层。
- 不新增依赖、修改锁文件、删除用户数据、自动 commit/push。若实施中发现额外变更确有必要，先明确影响再决定。
- 每个行为修复与机械移动单独组织；每批同步双语注释、现行文档和相关测试。
- 不以方法数、文件数或覆盖率数字为唯一指标；不禁用测试、不扩大排除范围求绿。

## 2. 目标职责

| 归属 | 优化后的职责 | 明确不承担 |
| --- | --- | --- |
| `ProjectFileSystem` | 公开文件用例、授权/锁/IO 的执行顺序、资源守卫移交 | 锁集合内部算法、所有状态变化细节、对象存储协议实现 |
| 锁规划模块 | 根据操作及元数据发现完整资源集合 | 上传、授权决策、元数据写入、独立锁注册器 |
| `WriteSession` | 给定时间、限制和状态下的 Prepare/Renew/Abort 规则 | 仓储访问、Task 查询、签名票据、后台提交 |
| `ProjectFsRepository` | 路径/索引、领域原子写入、pins、发布与恢复 | RPC DTO、前端状态、重复实现访问策略 |
| `TaskFilesClient` / runtime / Buffer | 控制流程 / execution 资源生命周期 / 字节预算 | 把本地状态与服务端持久状态合成一个通用状态机 |
| 管理端领域 hook | 一次传输及重试/取消/卸载的生命周期 | 目录渲染、管理员 API 与签名 PUT 混用认证 |

门面保留业务方法是正常的。目标是减少内部机制对门面的依赖，不是把它清空后增加一批仅作转发的 Service。

## 3. 批次与依赖

当前完成 B1.1 所需的局部 B0 基线、B1.1-B1.4 修复、B2 的 ProjectFS 整理、B3 锁规划与守卫分层、B4 纯状态规则、B5 用例与仓储组织及 B6 本地所有权/管理端传输。B7 已补齐 B0 行为/职责矩阵、独立本地覆盖率基线和真实后端验收。一个批次可以包含多个独立可审查变更，不等于一个大 PR，也不代表授权 Git commit。

| 批次 | 范围 | 前置条件 | 完成标准 |
| --- | --- | --- | --- |
| B0 | 行为、测试与职责基线 | 无 | 明确现有失败、未测范围、生产/测试身份及关键不变量 |
| B1 | 已知正确性问题 | B0；先补可复现回归 | 相关失败路径修复，原有断言保留，建立修复后基线 |
| B2 | 产品与测试代码边界 | B1 的相关测试通道可用 | 正常构建不引用测试支持，测试仍被发现且实际执行 |
| B3 | 锁规划与具名 guards | B2 | 规划器依赖收窄，完整锁集合与守卫生命周期不变 |
| B4 | 会话状态规则 | B3 | 用例主流程清楚，纯规则有表驱动测试，持久状态不变 |
| B5 | 读/目录/写/维护与仓储组织 | B4 | 同一流程集中，存储原子边界和唯一写链路不变 |
| B6 | Spearlet 与前端职责 | B1；整体回归接在 B5 后 | 本地所有权清楚，传输状态独立，取消/重试可靠 |
| B7 | 覆盖率、真实验收与交付 | B2-B6 | 分域报告可复现，相关构建/后端验收明确，文档对应实现 |

B1 的 Kubernetes、旧测试入口修复是独立正确性支线，不构成锁规划重构的技术依赖。应优先修复，但可独立安排，不与 ProjectFS 机械整理混做。

## 4. 每批具体操作

### B0：固定行为和阅读地图

1. 记录当前工作区、feature 组合、测试发现清单与产品/测试模块注册；不能把未提交基线简单等同于 HEAD。
2. 建立 Begin/Prepare/Commit/Abort/Read/GC 调用地图，标明授权重验、锁外 IO、持锁重读、guard 移交和原子持久化点。
3. 运行第 5 节相关基线命令，区分既有失败、环境缺失和新回归；缺 Docker、WasmEdge 或 coverage 工具时明确未验证。
4. 固定覆盖率分母和工具版本；条件具备时采集相关模块基线。默认 feature 失败不得用仅运行直传 feature 来掩盖。

交付：执行记录、行为清单、测试发现清单和依赖图。历史通过数字不替代本次基线。

### B1：先修行为问题，不夹带重命名

| 子项 | 代码范围 | 验收重点 |
| --- | --- | --- |
| B1.1 取消重试 | [task_files.rs](../src/spearlet/task_files.rs)、[runtime.rs](../src/spearlet/task_files/runtime.rs)、对应测试 | 首次 AbortWrite 未执行时失败；再次调用仍是 AbortWrite。保留有界、可信归属的待取消身份，不依赖会把 cancelled Write 移除的普通 get 路径；远端最终 ABORTED，不发布 |
| B1.2 未知结果恢复 | [ProjectFsBrowser](../web-admin/src/features/projects/ProjectFsBrowser.tsx)、[传输 API](../web-admin/src/api/project-fs-transfer.ts) | Status/Abort 双 404 后能明确确认并退出未知状态、刷新目录；不声称已保存，不重新执行 append |
| B1.3 测试可信度 | 默认/直传 fixture、[RustFS E2E](../tests/rustfs_blobstore_e2e.rs)、[daemon fixture](../tests/common/project_fs_daemon.rs) | 保留默认 unsupported 契约和真实直传 lane；显式 E2E 缺前置条件必须失败；restart/panic 日志留存在制品目录 |
| B1.4 独立全仓修复 | [Kubernetes](../src/spearlet/execution/runtime/kubernetes.rs)、[Makefile](../Makefile) | 区分内外层 Result；结构化 Job 序列化覆盖非空 env；测试只清理本次拥有的进程，不按端口 kill |

已有测试覆盖时增强原断言，不重复堆积同义用例。P1 修复先建立失败用例，再实现最小修复，最后固定修复后基线。

B1.1 实施记录：

- 真实 RPC 初测复现：首次 AbortWrite 被存储拒绝后，第二次取消返回成功但远端仍为 OPEN。
- 复用现有 Write 注册记录；本地取消释放缓冲、拒绝 write/close，但保留同 ID/归属和两级准入名额供 AbortWrite 重试。确认后移除，idle/absolute 过期仍可回收，无新增注册表或后台 RPC。
- 24 项 runtime/RPC 回归、路径深度及架构边界各 1 项通过；包含请求丢弃、客户端重建、owner 接管、身份隔离、期限和配额。未重跑全仓、真实 Docker 验收或测量覆盖率。
- 具体行为见[分布式写文档第 40 节](project-filesystem-distributed-write-zh.md#40-单句柄取消重试)。

B1.2 实施记录：

- 初测复现 append 提交响应丢失后 HTTP 状态被吞、会话缺失时没有明确确认退出入口的问题。
- 保留原始错误，区分会话不可查询与其他失败；明确确认后才释放本地 pending 并刷新。不宣称成功、不回滚内容、不重放 append。
- 37 项限定前端测试与 26 项继承 Rust 回归全部通过，类型检查和修改文件的 lint 通过。未增加依赖、兼容旁路或第二套上传器。
- 具体行为见[分布式写文档第 41 节](project-filesystem-distributed-write-zh.md#41-浏览器写会话不可查询)。本次不代表结构重构已经完成。

B1.3 实施记录：

- 默认 ProjectFS 初测 62 项通过、35 项失败，均与测试要求直传能力有关。仅将实际上传用例归入 `sms-rustfs` 通道，保留全部原用例及断言；默认目录深度改为直接验证元数据控制层，并保留直传入口断言。
- 默认通道 66 项通过，新增 RPC/HTTP 不支持上传、精确二进制读取和删除身份隔离回归。直传复验发现 B1.1 后一条旧并发取消断言过时，现同时验证确认前 `Cancelled`、确认后 `NotFound` 与远端 `ABORTED`。
- 原生 fixture 每代日志直接写入 `E2E_ARTIFACT_DIR/native-<UUID>/`，配置和数据库仍在自动清理的独立临时目录。新增重启、正常退出、启动失败和 panic 回归，不引入端口扫描或额外日志复制。
- 显式 RustFS E2E 缺少 Docker 必须失败，子进程回归隔离 PATH，不修改宿主环境。CI 增加默认、直传和诊断契约三个入口；YAML 语法校验通过。
- 直传/runtime 回归 142 项、架构检查 1 项、daemon 诊断回归 3 项、缺少 Docker 回归 1 项全部通过；基线失败的 35 个测试名称均在直传通道执行成功，没有删除用例。库中原有的 2 个 Docker 测试仍为 ignored，不能计入通过。
- 通过统一分发器实际执行 `storage,project-fs`：RustFS 校验和/不可变上传/CORS、BlobStore 生命周期，以及 SMS＋双 Spearlet 并发追加和 RocksDB 重启恢复，共 3 项通过。macOS 本轮冲突结果 `[0,-70]`，内容版本 2，最终字节 `00 ff 0d 0a 41`。
- 正常退出后保留 4 份 daemon 日志（SMS 两代、两个 Spearlet 各一代）和两个套件日志；本次 RustFS 容器已清理，既有本地开发容器未动。格式、差异空白与 workflow YAML 校验通过。
- 执行边界见 [E2E 测试组织](e2e-testing-zh.md#projectfs-本地契约通道)。未改变产品逻辑、依赖或锁文件；未重跑全仓、发布镜像或测量覆盖率。

B1.4 实施记录：

- 区分 `Ok(Ok(()))`、`Ok(Err(error))` 和外层超时。查询错误在尽力删除 Job 后原样返回，删除失败不覆盖它；只有已确认完成才返回成功，超时响应保持不变。
- 使用既有 `serde_json` 构造完整 Job，环境变量位于容器内部，正确保留引号、换行、反斜杠和 Unicode。资源配置、命令和默认值不变，成功日志的 CRLF 和末尾空行完整保留。
- 初测另外复现 apply 失败后遗留临时清单，同批调整为先清理再传播 apply 错误，不改异常内容。
- `test-ui` 复用 `web-admin-test`，删除按端口/名称终止外部进程、无关 bundle 构建及 Playwright 安装。四项入口回归验证外部监听进程存活、不扫描进程、安装/测试失败透传和缺少 npm 明确失败；CI 已接入。
- 9 项 Kubernetes 单元测试、6 项隔离公开入口测试、26 项继承 Rust 回归、37 项继承前端回归全部通过，UI 入口 4 项通过。子进程专用辅助测试仅由父用例显式调用，不当成被跳过的功能覆盖。
- Rust 格式、差异空白与 workflow YAML 校验通过。未修改依赖或锁文件，未连接真实 Kubernetes 集群，也未重跑 RustFS/镜像验收或全仓覆盖率。行为与命令见[运行时与 UI 契约](e2e-testing-zh.md#运行时与-ui-契约)。

### B2：让测试用途与编译隔离一致

1. 将 ProjectFS 的 write/HTTP/process 夹具归入领域 `test_support/`，保留实际 `cfg(test)` 和 feature gate。
2. 将仓储私有测试/夹具放回 `repository/tests/`、`repository/test_support/`；MCP/Wasm 大块内联测试后续按各模块处理。
3. 使用准确的 `*Fixture`、`TestRpcServer`、`WriteTestDriver` 等名称；真实生产调用链不因 Mock 注释被归为测试。
4. 优先保持逻辑模块名，只改物理位置。确需改变模块层级时，同步 `super`、可见性、`#[path]` 注册和 process 自重启的 `--exact` 选择器。
5. 对照移动前后的测试名称与数量，运行正常构建、测试构建和 AST/source-boundaries 检查。

验收：测试辅助不进入正常产品依赖；集成测试继续通过公开 API 驱动产品，不为访问辅助而扩大生产可见性。

B2 实施记录：

- 将 16 个测试专用文件归入领域 `test_support/`、`repository/tests/` 和 `repository/test_support/`。通过 `#[path]` 保留逻辑父模块、私有访问和原 feature gate；不增加生产可见性、兼容别名或另一条写链路。
- 使用 `WriteTestDriver`、`HttpTestHarness`、`TestRpcServer`、`TestWorkerProcess` 和 `TestUploadServer` 表达辅助代码用途。原有断言、测试全名和 process 自重启选择器不变。
- 新增 4 项 AST 边界检查，验证全部移动文件的注册映射、test/feature 隔离和精确子进程选择器；包含拒绝仅 feature 或可选 test 条件的负例。与原有 2 项架构检查一起通过，并接入 CI。
- 移动前后的默认 66 项、直传 127 项测试全名逐一相同。默认 66 项通过；直传及关联 SMS、Spearlet、Wasm 调用方合计 152 项通过，快速执行中原有 2 项 Docker 测试仍为 ignored，未计入通过。
- 默认及 `sms-rustfs` 两种配置下的 `cargo check --lib --bins` 均通过，分别验证正常产品构建与测试构建的隔离。
- 另行显式运行 `process_tests::distributed_writes_across_processes` 并通过，使用真实 RustFS、独立 OS 子进程和 RocksDB 验证并发追加单胜者、owner 清理、进程丢失及数据库重开；证明移动后的 `--exact` 自重启仍有效。
- 位置与编译边界见[测试代码地图](e2e-testing-zh.md#projectfs-测试代码地图)。现行设计文档和历史审查的文件链接已更新，历史审查结论保持原时点语义。
- 边界测试格式、差异空白、458 个相对文件链接和 workflow YAML 校验通过。未修改依赖或锁文件；本批未测量覆盖率，也未重跑镜像/Compose 或全仓回归。
- 本批仅处理 ProjectFS 测试组织；其他领域的大块 MCP/Wasm 内联测试继续按各自模块治理，不借本批扩大源码重构范围。

### B3：提取锁规划，明确 guard 所有权

1. 将原 [coordination.rs](../src/sms/project_fs/coordination.rs) 中的规划提取为 [LockPlanner](../src/sms/project_fs/lock_plan.rs)，依赖仓储及必要深度配置；迁出 `plan/trace/ancestors`。统一 `coordinate` 暂留门面。
2. 不改变“乐观发现 -> 按全序加锁 -> 持锁重算 -> 集合相同才继续”的流程和最多八次重试，不让规划器持有整个门面。
3. 规划逻辑归入 `lock_plan.rs`，`coordination.rs` 保留短协调入口；机械调整 `coordinator.rs -> domain_locks.rs`。明确 Session 操作中的 quota 意图，不借机改变请求集合。
4. 将 `PublicationGuards` 改为具名字段，在独立变更中核对获取顺序、移交、drop 次序和后台 worker 的 guard 持有期。

测试：Read/List/Create/Move/Remove/Begin/Session/Publish 的完整资源集合和读写模式；同 ID 重试、append 双内容保护、namespace 变化重试、Unknown/取消期间守卫保持。复用 [domain_locks_tests](../src/sms/project_fs/domain_locks_tests.rs) 和 [repository/coordination_tests](../src/sms/project_fs/repository/tests/coordination_tests.rs)。

B3 实施记录：

- `LockPlanner` 只持有共享仓储引用和 `max_depth`，不持有门面，不承担授权、上传、元数据写入或加锁；允许元数据 IO，不称为纯函数。`coordination.rs` 保留约 50 行统一发现/获取/重验入口，仍最多八次、集合变化后整体释放重试。
- `DomainLocks` 替代旧 `MutationCoordinator` 名称；资源全序、取消释放和条目回收不变，无兼容别名或独立锁注册器。`Session` / `MaintainSession` 替代 bool，明确后者才持有 WriteQuota。
- `PublicationGuards` 改为 membership、domains、task_access 三个具名持有字段，保留字段释放次序和整个值向后台 worker 的移交。没有提前解构或释放，也没有改变 publication admission。
- 新增 7 项完整规划契约测试，加强取消发布时三类守卫持有和释放的既有测试，新增 1 项架构依赖检查。首次架构检查误将可见性与 `self` 当成依赖，已按 AST 语义修正，正反例均保留，未削弱产品断言。
- 默认 ProjectFS 73 项通过；直传及关联调用方 179 项通过，原有 2 项显式 Docker 用例在快速通道保持 ignored；架构 3 项、测试隔离 4 项及继承前端 37 项通过。
- 默认及 `sms-rustfs` 正常产品 `cargo check --lib --bins` 均通过。另行显式运行真实 RustFS 多进程测试并通过，覆盖并发追加单胜者、owner 清理、进程丢失及 RocksDB 重开；不是以 mock 上传代替对象存储验收。
- 相关 Rust 格式、差异空白及 418 个相对文件链接检查通过；依赖声明和锁文件未修改。本批未重跑镜像/Compose 或远端 CI。
- 现行分层说明见[锁规划与守卫分层](project-filesystem-distributed-write-zh.md#42-锁规划与守卫分层)。历史审查保留当时问题描述，并补充当前实现位置。本批没有进行覆盖率测量或全仓回归。

### B4：提取状态规则，保留用例中的 IO 顺序

1. 沿 [WriteSession](../src/sms/project_fs/write_session.rs) 增加 Prepare/Renew/Abort 的纯状态行为，显式传入时间和限制，不增加状态机依赖。
2. 简化 [change_write](../src/sms/project_fs/writes/mod.rs)：加锁、加载、核对 owner、按操作校验、计算新状态、原子保存。Abort/status 不能被统一写权限检查挡住。
3. 将被领域模型引用的共享数据类型从 `service.rs` 归入现有模型或一个小型 `types.rs`，消除 `WriteSession` 对门面模块的类型依赖；不为每个类型建文件。
4. Begin 目标解析、Commit 的 HEAD/复验、GC 的声明仍属 IO 用例；不要移动到状态对象或改变持久记录格式。

测试：Open/Prepared/所有终态；相同/不同 frozen spec；append 总大小；idle/max deadline；重复 Abort；Task 删除后 status/abort；RPC 错误码和序列化结果不变。

B4 实施记录：

- `WriteSession::prepare/renew/abort` 接收显式时间和必要限额，返回新值，不访问时钟或仓储。Prepare 保持有效期/epoch、规格、Append 长度、冻结一致性和期限的既有检查顺序；失败不修改原值。
- `change_write` 保留 membership、Task lease、领域守卫、owner 检查、按操作授权/读取 epoch 和原子保存。终态 Abort 直接返回，不重复发布；Status/Abort 仍允许已删除 Task 的原 owner 清理与查询。
- 小型 `types.rs` 承载 `FsAccessContext`、`FileInfo`、`DirectoryPage`；所有调用点直接引用新位置，无旧路径 alias/re-export。字段、serde 属性及持久状态格式保持不变。Begin、Commit 和 GC 的 IO 没有迁入状态对象。
- 新增 8 项纯规则测试、3 项序列化测试、3 项仓储用例边界测试和 1 项架构检查，共 15 项；覆盖六种状态、deadline 单调/上限/溢出、错误优先级、冻结字段、幂等清理、JSON 转义和未知字段。纯测试不启动服务或使用时钟。
- 首轮直传及关联调用方 193 项、架构 4 项、测试隔离 4 项、继承前端 37 项通过。既有 RPC/HTTP、RocksDB 重开、取消发布及 pins 测试继续执行，未禁用或削弱。
- 默认 ProjectFS 87 项通过；默认/直传正常产品 `cargo check --lib --bins` 均通过，真实 RustFS 多进程验收另行显式执行并通过。快速通道中两项既有 Docker 用例的 ignored 标记未改变。
- 本轮 Rust 格式、差异空白及六份双语文档的 440 个相对文件链接检查通过。依赖和锁文件未改变；未测覆盖率，未重跑全仓、镜像/Compose 或远端 CI。
- 分层细节见 [WriteSession 纯状态规则](project-filesystem-distributed-write-zh.md#43-writesession-纯状态规则)。本批不新增状态机库、完整门面重写或覆盖率结论。

### B5：集中用例，整理仓储与读生命周期

1. 将 `commit.rs` 的读关闭并入读模块，消除与写提交的名称混淆；明确 snapshot、active pin、关闭结果保留三种不同责任。
2. 按读、目录、写会话、维护归组现有用例。写会话可收敛到 `writes/` 的入口/commit/maintenance；目录归组本身不算完成职责提取。
3. 区分上传配置装配、`UploadError` 映射、票据生成与提交用例；复用已有 `S3UploadStore`，不恢复 SMS 字节写入。
4. 仓储明确查询/路径、领域原子写入、publication/recovery 三组入口。保持同一 KV、共享恢复屏障和跨记录 batch，不拆独立 NodeStore/SessionStore。
5. GC 保留恢复与过期、持锁保护判断/DELETING 声明、锁外删除三阶段；除非证明有独立生命周期需要，不新增万能 GC Service。

测试：读关闭幂等、改名后快照、删除后的读取权限、append read pin；同基础版本单胜者、历史 COMMITTED、quota、永久墓碑/late PUT；异常期间不提前放锁。

B5 实施记录：

- `reads.rs` 集中 open/read/abort/close/expiry，`directories.rs` 集中 stat/list 与目录变更；`service.rs` 保留共享装配、身份、授权与设置，`types.rs` 在既有记录之外承载 OpenFile 和 FileInfo 转换。
- `writes/` 归组持久控制、提交、维护和上传票据用例；`upload_backend.rs` 仅装配既有 S3UploadStore 和映射错误，不依赖门面。旧模块移除，调用者直接更新，无兼容别名。
- 仓储 `queries.rs` 与 `mutations.rs` 分开查询和领域批次，`publication.rs` 集中原生 KV 访问、准入、恢复及分离请求后的执行。保留同一 KV、屏障、跨记录 batch 和守卫移交，不新增 NodeStore/SessionStore 或第二上传器。
- 新增五项生命周期/恢复测试，区分打开快照、活动保护和关闭结果保留，验证改名/删除/owner、在途读取过期，以及查询不得绕过未知提交恢复。新增两项 AST 检查约束方法归属和原生 KV 访问；既有断言继续启用。
- 默认 ProjectFS 92 项、直传及关联调用方 198 项、架构 6 项、测试隔离 4 项、前端 37 项全部通过。直传快速执行保留两项既有显式 Docker ignored 标记，不计通过。
- 默认及 sms-rustfs 正常产品构建通过；真实 RustFS 多进程测试另行显式执行并通过，覆盖并发追加、owner 清理、进程丢失和 RocksDB 重开。
- 相关 Rust 格式、差异空白及相对文件链接检查通过，依赖和锁文件未改变，既有 dead-code 警告保留。未进行全仓覆盖率、新镜像/Compose、远端 CI 或 WasmEdge 验收。
- 详见[用例归属与读生命周期](project-filesystem-distributed-write-zh.md#44-用例归属与读生命周期)。历史审查/覆盖率保留原时点和路径含义，源码链接指向当前模块。

### B6：整理 Spearlet 所有权与管理端传输

1. 独立机械重命名 `Owner/Write/State/Admission`，表达 execution owner、本地会话和准入名额；补资源生命周期表。
2. 从 `write.rs` 提取 `load_append_base`；保留 `OpenCleanup`、固定 deadline、freeze 时机和最后一个 bytes clone 持有预算的规则。
3. 前端提取领域 hook 管 transfer/retry/cancel/dispose；复用现有 API 传输协调，不另写一套上传器。业务 phase、数值 progress、显示文案分离。
4. Browser 保留目录查询与渲染；signed PUT 不携带管理认证，不套用管理员 API base URL。

测试：32 个 owner 名额/全局名额、pending open/close/owner cancel、buffer 释放、同一 ID/spec/bytes 重试；挂载中取消 retry、卸载、迟到响应、未知结果退出。默认不改变 Committed 是否占 admission 的容量取舍。

B6 实施记录：

- Owner/Admission/Write/State 已明确为 ExecutionFileOwner/WriteAdmission/LocalWriteSession/LocalWriteState，无别名。[生命周期表](project-filesystem-distributed-write-zh.md#45-spearlet-所有权与浏览器传输生命周期)区分 client、owner 屏障、名额、冻结字节和保留结果。
- [load_append_base](../src/spearlet/task_files/append.rs) 集中有界原始基础内容拼接和远端续租，仍在固定打开期限内。OpenCleanup 与冻结留在 write.rs，字节预算所有权不变。
- [useProjectFsTransfer](../web-admin/src/features/projects/useProjectFsTransfer.ts) 集中同 ID pending 重试、取消、销毁及迟到响应隔离，使用数值进度和结构化通知。Browser 保留元数据/查询/渲染/翻译/下载 URL 职责，复用既有 API 协调器。
- 挂载中的重试在 PUT 返回前显示基于 phase 的取消按钮，中英文交互均验证；继续保证同 Blob/spec/ID 重试、缺失会话确认以及取消后不再发布。
- 新增十项通过：两项本地生命周期/输入测试、六项 hook 测试、两项本地化页面测试。四项继承 Rust 测试仅适配类型名称，原断言继续启用。
- 默认相关 Rust 111 项、直传及调用方 200 项、架构 6 项、测试隔离 4 项、前端 45 项通过；两种正常 lib+bins 产品构建及另行显式执行的真实 RustFS 多进程验收通过。快速库执行保留两项既有显式 Docker ignored，不计通过。
- TypeScript、改动文件 ESLint、相关 Rust 格式、空白和相对链接通过；既有 dead-code 警告保留，依赖/锁文件未修改。不宣称新增覆盖率、完整 B0 矩阵、新 Linux 镜像/Compose、远端 CI 或 WasmEdge 验收。

### B7：覆盖率与整体验收

1. 收敛已有 cargo-llvm-cov/V8 入口，固定版本、feature、source inventory 和排除原因；一次采集输出 HTML/LCOV 等格式。
2. 先稳定本地可复现报告，再接入活动 CI。Rust 后端、SDK host/guest、Admin/Console/共享 UI 分别报告，不用 `--all-features`。
3. 纯生产代码移动前后保持同口径；区分测试 harness、daemon 和 guest 的命中。没有插桩证据的 guest 标 N/A，不冒充已覆盖。
4. 相关默认/直传测试、AST 边界和 native E2E 通过后，用当前源码新构建的 Linux 镜像执行 image 验收；不得复用旧镜像冒充本次通过。
5. 更新现行 API/indexes/distributed-write、module-owners、E2E 与 coverage 文档，审查报告保留历史性质；附未测量清单。

覆盖率门禁在稳定基线后逐步启用：模块不退步、变更行门禁及关键路径人工检查。建议阈值见[审查第 11 节](code-review-2027-01-02-zh.md#coverage-plan)，不是本计划已经部署的规则。

实施记录（2027-01-02）：

- 固定 cargo-llvm-cov 0.8.5 通道先清理工作区插桩产物和 profiles，再一次采集、三格式导出，不吞清理/测试/导出失败。11 项覆盖率契约及全部 21 项工具契约通过。早期非法 report 参数、跨通道 profiles 和旧二进制映射均已记录、修正并独立复测；旧报告保留，但不提供当前基线。
- V8 清单纳入共享 UI 真实路径，并按 Admin/Console 消费方分别统计。Admin 299 项、Console 79 项测试通过，两端生产构建及最终 TypeScript 检查通过。
- 默认完整 package 1,358 项、直传完整 package 1,436 项、SDK native 43 项通过。两个既有 Wasm 用例分别验证默认 EIO 拒绝与直传成功，保留 return/trap 清理及完成标记；没有修改生产错误映射。
- 真实 RustFS 存储、原生 SMS/双 Spearlet、新构建 Linux ARM64 runtime 及隔离 Compose 验收全部通过。镜像来自当前业务源码，不是旧 release；清理和重启产物保留。
- 正式单测 trigger `2711709e-565a-4274-b65f-f138452dfb01` 发布 84 个通过的独立用例，四个历史缺陷复验 fixed；B3-B6 报告保持不变。
- [B7 总账](project-filesystem-acceptance-2027-01-02-zh.md)补齐行为/职责矩阵，记录分域分母、证据和未测范围。三条 workspace 清理后的 LLVM 通道全部导出 JSON、LCOV、HTML；完整默认/直传行覆盖率为 77.47%/78.63%，可移植清单分别记录各通道，默认清单不包含直传专属源码映射。不宣称远端 coverage CI/门禁、WasmEdge 和 guest/daemon 插桩完成。

## 5. 验证入口

以下命令从仓库根目录执行；各批实际验证范围以上方实施记录为准，列出入口不代表全部已完成。先检查工具、系统库与 Docker 等前置条件。相关过滤测试通过后仍需完整 package 回归。

```bash
bash scripts/cargo.sh check --locked -p spear-next --no-default-features --features wasmi,rocksdb --lib --bins
bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb --lib sms::project_fs
bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs --lib sms::project_fs
bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs --lib spearlet::task_files
bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs --test architecture_boundaries --test project_fs_test_boundaries
npm --prefix web-admin run test -- src/features/projects/ProjectFsBrowser.test.tsx src/features/projects/useProjectFsTransfer.test.ts src/api/project-fs-transfer.test.ts --maxWorkers=2
npm --prefix web-admin run build
E2E_SUITES=storage,project-fs bash scripts/e2e.sh
```

最终完整回归：

```bash
bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb --lib --bins --tests --no-fail-fast
bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs --lib --bins --tests --no-fail-fast
```

ignored/外部服务测试需按已有显式入口另跑，不能由上述两条证明通过。WasmEdge 在满足依赖的独立环境选对应 feature；image/compose 要显式指定新镜像 `E2E_IMAGE`。B7 固定工具、统计范围及失败传播入口见[当前覆盖率指南](code-coverage-zh.md)，不要使用保留的历史命令。

## 6. 停止条件与后续范围

- 某批关键断言失败时，停在该批定位，不继续叠加重构；环境缺失单列阻塞，不删除/ignore 测试。
- 发现需要改变 quota、保留期、协议、schema 或依赖时，作为独立决策，不藏在机械优化里。
- 保留现有用户改动；需要撤回时只处理本批明确拥有的改动，不 reset 整个工作区。
- ProjectFS 首期完成后，再分别处理 Wasmi bindings/执行调度、SMS 装配/gateway 方向、配置加载阶段、Console 请求身份、SDK Boa 等热点。

后续每个热点沿用“先契约与测试 -> 单一职责提取 -> 构建/行为验证”的顺序，不预先创建框架。**B7 本地验收已完成**；后续 CI 门禁及上述全仓热点需要单独定范围，不继续扩展本次 ProjectFS 批次。
