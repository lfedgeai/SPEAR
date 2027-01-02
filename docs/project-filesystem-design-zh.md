# Project 虚拟文件系统设计

> 分布式写入更新：下方原 SMS buffer 架构及验证结果为历史记录，不代表当前验收。持久控制、浏览器直传与共享 Spearlet 写 runtime 已接通，旧服务端字节传输与缓冲已移除。当前行为与未完成验证见 [RocksDB 改造方案](project-filesystem-distributed-write-zh.md)与[当前控制接口](project-filesystem-api-zh.md)。

> 当前存储实现已收敛为 RocksDB（持久化）和 Memory（易失）。本文涉及 Sled/evmap、旧工厂和旧环境变量的内容仅作历史记录，不再是可执行配置。当前命令、数据保护和验收边界见[后端清理说明](storage-backend-cleanup-zh.md)。

状态：运行入口、旧授权退出和索引元数据已实现。当前验证覆盖 RocksDB metadata 持久化、Memory 可见性/abort 行为，以及通过生产内容适配层执行的隔离 RustFS/S3 验收。剩余边界记录在[后端验证](./project-filesystem-validation-zh.md)及[索引元数据](./project-filesystem-indexes-zh.md)中。当前 API 见 [ProjectFS 传输契约](./project-filesystem-api-zh.md)。[English version](./project-filesystem-design-en.md)。

基础阶段的 9 个用例和服务阶段新增的 14 个用例已通过。当前已接入 SMS 单例文件服务、目录操作、受限写句柄、显式 close、Project 删除保护和后台回收。类型化 RPC、管理 HTTP、Project 浏览器、MCP、双 Wasm 引擎及 C/Rust SDK 均已接通，见 [API 契约](./project-filesystem-api-zh.md)。现有 Objects 保持不变。旧授权创建和读取 RPC 已移除，仅保留查询与撤销；SMS 在撤销完成前阻止访问独立 FS。独立的真实 RustFS/S3 验收和 RocksDB 异常退出验证现已通过，但这并不代表物理断电恢复或所有 S3 provider 的验收。

## 1. 已确定的方向

- 每个 Project 有独立虚拟文件系统，根目录固定为 `/`，不保留 `/files` 前缀。
- 全部当前及未来直属 Task 共享；父、子、兄弟 Project 之间不继承。Project 树不等于文件目录树。
- 与现有 Spear Objects 完全分离：没有 Object 记录、Object picker 依赖或 `project_file` consumer。可以共用存储基础设施，但数据命名空间和生命周期独立。
- metadata 继续使用现有 KV，每个节点一个 key，不新增 SQLite/PostgreSQL，不把整棵树保存成一个 value。
- 支持目录浏览、上传、下载、目录管理，以及 Agent 的读取、创建、整体替换和 append。
- 写入只修改内存 buffer；buffer 上限可配置，超限返回错误，不自动扩容超过上限或转存磁盘。
- 仅显式关闭写 FD 时上传并发布。不增加 `flush` 或单独 `commit` API；关闭读 FD 不写入。
- 异常退出、自动 FD 清理不提交未关闭的写入。
- 首版不做持久化分块文件、随机覆盖或完整 POSIX，不建设通用分布式文件系统。

本方案取代讨论中“整树 KV 快照”“暂存磁盘”“单独 flush/commit”“持久化分段 append”的首版建议。

## 2. 架构与职责

```text
Project 管理台 / core MCP / Wasm hostcall
                    |
          ProjectFileSystem 服务
          路径、授权、句柄、关闭提交
              /              \
   ProjectFsRepository     内容存储适配层
        现有 KV            OpenDAL Local / S3
```

`ProjectFsRepository` 是代码中的目录元数据模块，不是新增数据库。管理 API 和可信 Task API 共用领域逻辑，但使用不同身份入口。Task 的 Project 由 SMS 权威任务状态解析，模型和 guest 不提供 Project ID 或内容存储键。

内容层使用共享内容存储抽象以及生产 OpenDAL Local / S3 适配器。它与 Spear Objects 无关，只处理字节存储，不实现目录、权限、原生 append 或文件版本事务。现有 Objects 后端不因本设计而重构。

首版为单 SMS 写者、多 Spearlet 客户端。SMS 是写句柄和内存 buffer 的所有者；Spearlet 复用现有 execution FD/取消机制，把文件操作传给 SMS，不重复保留完整文件 buffer。

## 3. 命名空间与目录行为

```text
/
|-- docs/
|   `-- intro.md
`-- notes.txt
```

建议契约：

- 路径为绝对路径，区分大小写；根是隐式目录，不能删除或移动。
- `list("/")` 返回根的直接子项；`list("/docs")` 返回指定目录直接子项，不递归。分页游标与目录参数分开，不承诺并发变更期间的跨页快照。
- `stat` 返回文件或目录类型；读取/打开目录返回 `EISDIR`，列举文件返回 `ENOTDIR`。
- 目录接受一个尾部 `/`；文件加尾部 `/` 返回目录类型错误。拒绝 `.`、`..`、重复分隔符、NUL，不进行 URL 解码或宿主路径拼接。
- 首版名称建议沿用 1-128 个 ASCII 字母、数字、点、下划线和连字符，拒绝名称 `.`、`..`；目录深度和总路径长度设置上限。
- 同父目录下文件和目录共用名称空间。移动不能覆盖已有目标、跨 Project 或形成环。
- 删除目录仅允许空目录，不支持隐式递归删除。移动或重命名只修改目标节点，不改写全部子节点。

此空间不是操作系统挂载点；普通 `std::fs`、libc、WASI 或 shell 文件操作不会自动接入。

## 4. 元数据与内容布局

建议 KV key：

```text
project:fs:node:<project_id>:<node_id>
```

内部节点采用带 `schema_version` 的 serde JSON 序列化；传输协议独立于 KV 格式。字段职责如下（Rust 节点身份字段为 `id`，时间字段后缀为 `_at_ms`）：

| 字段 | 含义 |
| --- | --- |
| `schema_version` | 持久化记录格式版本 |
| `node_id` | 稳定节点身份，删除后不得复用 |
| `parent_id` | 父目录 ID，空表示位于虚拟根 |
| `name` | 单个名称，不保存完整路径 |
| `kind` | directory / file；实现时明确字段约束 |
| `revision` | 节点修改版本，用于并发校验 |
| `content_revision` | 内容版本，目录没有此字段 |
| `content_key`、`size`、`content_type` | 仅文件使用，内容引用不属于 Spear Objects |
| `created_at`、`updated_at` | 创建与修改时间 |
| `last_commit_id` | 最近成功内容提交的身份，辅助识别重复关闭 |

[索引元数据实现](project-filesystem-indexes-zh.md)用节点点查及持久化 `(parent_id, name)` 索引替代原有内存整树重建。节点计数和当前内容引用同样建索引，与权威节点原子发布。启动时分页校验重复名称、悬空父节点、环、深度及索引一致性，损坏数据不得被当作空目录或开放权限。

内容使用独立根目录或 bucket/prefix，例如 `project-fs/<project_id>/content/<content_id>`。每次发布使用新的内容键，不原地覆盖当前版本。用户路径与存储键无关。

修改按文件身份、同级名称、共享祖先、配额及内容身份协调，同一 Project 的不同文件可以并行发布；上传期间不持元数据守卫。节点创建、重命名、移动和删除空目录通过同一批次修改一个节点 key 及对应索引，不重写后代节点。Project 删除沿用既有归属协调，还必须拒绝非空文件系统或活动写句柄，避免关闭时复活已删除项目。参见[协调器实施记录](./project-filesystem-distributed-write-zh.md#19-p1-领域协调记录)。

[KvStore](../src/storage/kv.rs) 现已提供有界混合 `apply_atomic` 批次，不是通用 CAS 或跨存储事务。旧默认 `batch_put` 仍逐项写入，不用于文件系统发布。Sled 原生批次后 flush 确认，RocksDB 使用同步 WAL，memory/evmap 仍显式易失。提交确认未知后，后续元数据访问前必须成功执行 `sync` 屏障，GC 同样确认此前写入。membership、Task 和领域 owned guard 在请求取消后仍保持到原生发布完成。进程内锁不支持多 SMS 写者。

## 5. 写句柄、buffer 与 append

以下描述仍在使用的字节写 API。内部持久化会话、策略 epoch、上传/append pin 和 GC 认领
已建立，但分布式提交与传输入口接线尚未完成。Project 删除同样拒绝活动持久化会话。
参见 [P2 基础](project-filesystem-distributed-write-zh.md#20-p2-会话与-gc-基础)。

建议写模式明确区分，不宣称与所有 POSIX flags 等价：

| 模式 | 打开行为 |
| --- | --- |
| 创建 | 目标必须不存在，从空 buffer 开始；名称冲突在 close 时再次检查 |
| 整体替换 | 目标必须是现有文件，从空 buffer 开始；旧内容在提交前保持可见 |
| append | 目标必须是现有文件，读取一个确定版本的全部内容作为初始 buffer，写入追加到末尾 |

写句柄保存可信所有者、Project/节点身份或创建目标、基准版本、句柄 ID、关闭操作 ID、buffer 和状态。创建目标使用稳定父目录 ID；父目录删除、文件删除或权限变化在发布时再次校验。首版写入顺序执行，不提供随机覆盖；读取 FD 保留 seek/pread。

`max_write_buffer_bytes` 针对单个句柄的完整逻辑文件大小，而非一次 write。append 计入原内容，原文件已经超过上限时拒绝打开追加句柄。读取不受此写 buffer 限制。

一次 write 会超限时，整次失败：不部分写入，不改变长度或游标，Wasm 返回 `EFBIG`，MCP 返回明确的大小超限错误。分配或复制前使用 checked arithmetic 和配额检查；并发增长必须原子预留额度。不能为每个 FD 预分配最大容量。

还需限制活动写句柄数和总 buffer 配额。该配额不是进程 RSS 的精确上限，序列化和上传库自身也可能分配内存；避免完整 buffer 的不必要复制，验证实际资源占用。

本版 append 在 close 时重新上传完整文件，不使用原生存储 append。适合有大小限制的笔记、配置及 Agent 产物，不适合大文件高频追加；关闭时提交只合并同一句柄的小写入，不消除整体重写成本。

## 6. close 是提交边界

```text
OPEN --write--> OPEN --显式 close--> CLOSING --> CLOSED
  |                                  |
  `--取消/超时清理--> ABORTED          `--> 失败或结果待确认
```

写 FD 的 close：

1. 串行化同一句柄操作，冻结 buffer，阻止并发 write/重复发起独立提交。
2. 初步检查身份、权限和版本，把内容上传到本次操作的独立内容键。
3. 获取 membership、按 Task 的访问租约（Task 调用方）及有序领域守卫，重新校验发现的资源集合、Project、父目录/文件身份、写权限、名称和基准内容版本。
4. 原子保存文件节点的新内容引用、大小、版本、关闭操作 ID 与变化的索引。此批次是可见性切换点，Task 访问租约持有至发布完成。
5. 成功后释放 buffer 和 FD；失败或结果不确定时按下述规则处理。

close 前其他句柄看到旧内容，新建文件不可见。只读 FD close 仅释放资源。即使 close 使用 multipart 上传，最终也只是一个内容对象，不引入持久化块清单。

### 失败、重试与取消

- 两个写者基于同一 `content_revision` 修改，只有一个可以发布；另一个返回冲突，不自动合并或使用最新版本重放 append。
- 改名和祖先移动不改变内容基准。close 使用稳定文件 ID 并保留最新名称/父目录；删除后同路径重建不会重新绑定旧写者。参见[分布式写入实施进度](project-filesystem-distributed-write-zh.md)。
- 明确上传失败时不发布；明确冲突时旧文件保持不变。KV 写入返回错误不一定证明没写入，必须区分明确失败与未知结果。
- 网络超时不能当作提交失败。重试必须使用同一句柄、关闭操作 ID 和原始版本，不重新追加内容。
- 只在有匹配的提交记录时返回重复成功；`last_commit_id` 不是无限历史日志。记录已被后续修改覆盖或节点被删除时，不能凭猜测报告成功或自动重放。
- 在 SMS 存活时提供同一句柄的关闭结果查询/重试，保留状态的期限需配置。重启不恢复未关闭的内存 buffer；已发布记录可用于有限结果核对。
- 上传前取消：丢弃 buffer。上传中取消：阻止尚未发生的元数据发布，并回收未引用内容。发布已经完成后取消不能撤销成功。
- execution 异常退出或 FD 自动清理只能取消未提交句柄，不能调用具有提交副作用的 close。通过所有者校验、取消通知及句柄过期回收处理失联客户端。
- close 的上传与结果确认超时应独立设置，不能直接沿用现有短读取超时。取消与最终发布的先后关系必须串行化并测试。

LocalFS 上传后同步内容文件及其父目录链，再发布并同步 KV；S3 使用后端上传确认。成功承诺仍取决于存储设备和后端保证，不得把内存 KV 描述为已持久化。这些都是内部屏障，不增加对外 `flush` API。

## 7. 读取、权限与内容回收

建议读 FD 绑定文件 ID 及打开时的内容版本，range read 不缓存整个文件。重命名/移动不使 FD 失效；删除后拒绝后续访问，同路径重建不会恢复旧 FD。打开期间固定版本以避免混读，读取前仍检查 Task、节点及当前权限。

服务层实现 Project Agent 只读/读写模式，缺省只读。管理台沿用管理员认证，Task 身份不能代替服务间认证。写入和最终 close 均重新校验；撤销写权限取消现存 Agent 写句柄，重新授权也不会复活这些句柄。

失败上传、被替换和删除的内容需要回收。先取消元数据引用，再清理内容；保护当前节点引用、活动读版本、上传中内容和结果待确认提交。不得只按对象年龄删除，也不得沿用 Objects consumer 进行保护。

重启后，以持久化节点为当前内容权威进行核对；损坏或不可读元数据时停止相应清理，不能当作“没有引用”。清理可重试，允许保守多保留，不能误删有效内容。

## 8. 管理台、MCP 与 Wasm

| 入口 | 待实现内容 |
| --- | --- |
| Project 页面 | 文件列表、面包屑、分页、上传、下载、新建目录、重命名、移动、删除文件/空目录 |
| core MCP | list、stat、范围读取、创建/整体替换、append、目录管理 |
| Wasm | 扩展 fs_list 的目录参数与 fs_stat 类型，增加写入/目录操作，fs_close 对写 FD 执行提交 |
| SDK | 同步 C/Rust 低层签名、模式、错误码及关闭结果处理说明 |

HTTP 上传、MCP 写入和 Wasm 使用相同的限额与提交规则，不提供绕过 buffer 上限的第二条上传路径。下载和读取应有界流式或范围传输。

MCP 单次 write/append 可以封装打开、分段传输和 close，但只有最终提交成功才能向模型报告成功；文本/二进制编码明确，JSON 不静默截断。大文件采用有界读取分页，不把文件内容无限塞入模型上下文。

Wasmi 与 WasmEdge 使用共享 ABI；复用现有 FD 归属、guest 内存检查及取消机制。写入失败不部分消费，guest 复制失败不推进读游标。Spearlet 本地 FD 与 SMS 句柄是必要的边界适配，不新建重复调度框架。

UI 显示文件大小/类型、加载/失败/空目录、上传与提交状态、冲突、超限和删除确认；不得在上传已完成但 close 未确认时显示保存成功。首版不做在线编辑器、批量目录上传。

## 9. 配置与待确认默认值

以下是已实现的 SMS 配置示例：

```toml
[project_fs]
# Per-write-handle file buffer limit / 每个写句柄的文件 buffer 上限
max_write_buffer_bytes = 16777216

[project_fs.storage]
backend = "s3"
bucket = "sms-project-fs"
prefix = "projects"
region = "us-east-1"
endpoint = "http://rustfs:9000"
allow_http = true
```

Docker Compose 与 Helm 现在默认共用 RustFS 服务，使用独立的 `sms-objects` 与 `sms-project-fs` bucket。SMS 启动前先完成初始化；凭证来自 AWS 环境 provider，不写入元数据。裸 SMS 未显式配置时仍保留本地开发默认值。环境配置、显式本地存储及迁移注意事项见[部署指南](./docker-local-guide-zh.md#sms-存储与权限)。选择新后端不会迁移已有内容。

当前服务执行 16 MiB 单句柄、128 MiB 总 buffer、256 句柄（含结果保留记录）、4096 节点、16 层目录、300 秒空闲期限、120 秒上传超时、300 秒结果保留期限。单次读写最多 64 KiB；目录默认 64 条，最多 128 条。后台每 `min(handle_idle_secs, 30)` 秒清理一次，锁与配额在清理后释放；上传或存储调用中的句柄由该操作持有，之后再清理。进一步接线时还需核对：

1. 总 buffer 字节配额、写句柄数，以及公平性是否需要 Project 级限额。
2. 节点数、名称/路径长度、目录深度、单次 RPC/分页上限。
3. 读写句柄空闲期限、close 超时、关闭结果保留期限及清理周期。
4. 独立内容根目录/bucket/prefix、`object_store` 的兼容版本及后端配置。
5. Agent 模式默认只读的建议，以及旧配置的明确退出步骤。

配置必须在启动时验证合法性。降低运行中配额不得静默截断已有 buffer；首版建议配置重启生效。

## 10. 现有功能切换

已退出的[只读实现](./project-file-access-zh.md) 使用 `/files/<name>`、Object 引用和 `project_file` consumer。运行时现使用独立 ProjectFS，不保留隐式 `/files` 别名或两套并行文件系统。

不复制或删除旧 Object 内容，不在读取时临时映射旧绑定。非空旧绑定在 SMS 授权入口阻止普通 FS 操作，并提示管理员先撤权。保存的句柄 owner 仍可执行 abort。

撤权先持久化并 sync 更新后的绑定，再释放 consumer。重试及启动 reconciliation 修复中断的清理，保留 Task executable 等其他 Object consumers。旧管理仅保留查询/撤销；POST 授权及全部旧运行时 RPC 已移除。空 Project 删除也会移除写策略键。

## 11. 分阶段实施与验收

仅勾选完整验收阶段。核心服务、逐节点 KV、目录、句柄、类型化 RPC、管理 HTTP、运行时适配器和旧授权退出已落地。后端专项验收尚未完成。

核心测试见 [句柄与资源测试](../src/sms/project_fs/handle_tests.rs)、[目录与权限测试](../src/sms/project_fs/service_tests.rs)、[故障与持久化测试](../src/sms/project_fs/durability_tests.rs)。覆盖整调用失败不变更、16/1024 上限下实际 buffer 容量、冻结不复制、同版本写竞争、读版本保护、撤权/过期清理、上传失败重试、KV 确认丢失和 Sled 重开。另有三个[后端验收用例](./project-filesystem-validation-zh.md)通过，覆盖真实 RustFS/S3、Sled 未执行析构的进程退出和 evmap 可见性。RocksDB 运行验证被缺少 C++ 标准头文件阻塞；物理断电注入和完整 chat 工具编排仍待验证。

新增的 8 个 [RPC 测试](../src/sms/project_fs/rpc_tests.rs)和 [HTTP 测试](../src/sms/project_fs/http_tests.rs)已通过。覆盖缺失/伪造身份、模式校验、owner 隔离、Task deleting/删除后的清理、目录分页、二进制读写、create/append/replace、close 重试、读取固定版本以及恰好/超过传输限额。HTTP 测试使用真实管理路由、回环 gRPC 服务与隔离 LocalFS。

运行时阶段新增 5 个 [MCP/宿主测试](../src/sms/project_fs/runtime_tests.rs)和 2 个[真实引擎写入测试](../src/spearlet/execution/runtime/wasm/backends/tests_hostcall_contracts/project_files.rs)，同时更新原有 3 个读取回归，保留身份、字节、游标及撤权检查。两个真实引擎均通过正常返回/trap 仅取消清理、目录修改、二进制写入、append 和 guest 内存访问失败验证。宿主测试覆盖固定版本读、整次超限拒绝、不重放的 close 重试、owner 隔离和 Task 删除后的清理。Rust SDK 使用仓库的 `wasm32-wasip1` 目标编译通过；现有 WASI C 编译器接受更新后的头文件。未单独测量 SDK wrapper 的运行覆盖率。

Shutdown 在排空本地工作后执行有界、尽力而为的 AbortOwner。进程丢失、SMS 不可用或 open 响应丢失时，远端释放可能延迟到过期；这不代表崩溃时同步完成清理。通用 FD 清理不发布内容。

退出回归覆盖旧 gRPC 路径返回 `Unimplemented`、HTTP 授权创建返回 405、直接 RPC/HTTP 迁移保护、迁移期间清理、撤权 sync 失败和文件系统配置删除。原有 Project 共享、range/EOF/二进制、consumer 修复及删除/分页测试已改用独立 FS 或预置旧记录。显式撤权保留完整 Object 字节及 task-executable consumer，不导入 `/files` 别名。本阶段已发布报告记录 102 个去重用例全部通过，其中 15 个为新增或更新。

浏览器阶段新增 8 个[传输测试](../web-admin/src/api/project-fs-transfer.test.ts)和 7 个 [UI 测试](../web-admin/src/features/projects/ProjectFsBrowser.test.tsx)。覆盖完整二进制分段、append 限额/版本、同句柄 close 重试、open 期间取消、读句柄清理、分页/导航、目录修改确认、Agent 策略失败、旧授权撤销与非法路径。测试执行真实组件和传输逻辑，模拟网络边界，不代表真实 Agent 集成。浏览器下载在有界分段请求后组装完整 Blob，不保证恒定内存。

使用 memory metadata 与 LocalFS 的隔离 SMS 也通过了真实浏览器 Project/目录创建、二进制上传和下载，下载字节精确为 `[0,255,13,10,65]`。939 像素视口的暗色模式没有横向溢出或错误提示。截图功能不可用，因此不视作截图视觉验收或完整响应式验收。TypeScript、定向 ESLint 和生产管理台构建均通过。

传输阶段报告记录 75 个通过用例，包括 8 个新增用例和继承回归；未采集覆盖率百分比。额外执行的 `cargo check --tests --features sms-rustfs,sled` 被 [KV 集成测试](../tests/kv_storage_integration_tests.rs#L26) 中既有的不可变 `configs` 列表阻塞，该列表在 Sled feature 下执行修改。定向的 Sled 文件系统测试通过，不代表仓库全部测试目标在 Sled 下可编译。

- [x] F1：定义协议、节点类型、错误契约和配置；实现 KV repository、目录索引、路径解析及单 Project 协调。
- [x] F2：实现独立 LocalFS/S3 内容存储、文件读取、目录操作和 Project 删除约束。
- [ ] F3：实现受限 buffer、创建/替换/append、close 发布、版本冲突、重复关闭、取消及内容回收。
- [x] F4：接入管理 HTTP 与文件浏览 UI；移除 Object picker 依赖。
- [x] F5：接入 MCP、Wasmi/WasmEdge 共享 hostcall、FD 自动清理及 C/Rust SDK。
- [ ] F6：完成旧绑定退出、双语使用文档、实际验证和报告；只在验收后更新实现状态。

每阶段随代码增加测试，不等全部接线后才补测。重点验收：

| 类别 | 必测行为 |
| --- | --- |
| 目录 | 根目录、空目录、分页、重复名、移动环、深度、非法路径、重命名不改子节点、重开 KV 后恢复 |
| 隔离 | 跨 Project 拒绝、子项目不继承、Task 删除、只读模式、读写句柄身份伪造 |
| buffer | 恰好上限、超出 1 字节、累计写超限、append 原内容计入、整次失败不改状态、并发总配额及分配观测 |
| 发布 | close 前不可见、成功后完整可见、读取固定版本、同版本竞争、内容上传失败、KV 错误及未知结果 |
| 生命周期 | 关闭请求丢失响应、重复 close 不重复 append、取消与发布竞态、execution 清理、SMS 重启、孤立内容及旧版本回收 |
| 入口 | HTTP 上传下载、MCP 文本/二进制、双真实 Wasm 引擎、SDK 编译、管理台主题与交互 |

LocalFS、内存 fake、真实 S3 兼容服务分别验证；不以 fake 通过替代后端原子性和持久性验收。保持既有测试目标，不靠降低断言通过。

## 12. 明确不做

- SQLite/PostgreSQL、新的通用 KV 框架、跨进程事务、多 SMS 写者。
- Object Group、跨 Project 内容共享、自动去重、隐式 Object 导入。
- 持久化分块清单、碎片合并、高吞吐并发日志、随机覆盖、无限大小写 buffer、磁盘溢出。
- `flush`、独立 `commit`、异常退出自动提交、未关闭 buffer 的崩溃恢复。
- POSIX `O_APPEND` 等价保证、文件锁、链接、FUSE 挂载、WASI/libc 自动兼容或完整租户沙箱。
