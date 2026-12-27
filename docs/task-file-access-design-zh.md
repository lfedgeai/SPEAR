# Task 文件访问设计

状态：历史提案，已于 2026-12-16 被 [Project 文件访问](./project-file-access-zh.md) 取代。下方第 1-12 节保留早期设计讨论，不代表已实现契约。

当前实现采用可动态修改的 Project 文件目录，由所有直属 Task 自动共享，包括已有 Task。不再引入 `Task.files` 清单、`task_file` consumer，也不以独立的 execute grant 为前置。子项目不继承访问权限。Project 绑定使用 `project_file` consumer，撤权后重新授权使用新的绑定身份。API 签名、限制、验证情况及部署边界以当前文档为准。

## 1. 决策与范围

为每个 task 提供一份从其 Project 允许读取的 objects 中选择的、显式的只读文件清单。core MCP 与 Spear Wasm hostcall 暴露同一组虚拟文件，两个入口共用 task 作用域的客户端和 SMS Project 授权服务。

首版支持创建 task 时选文件、列举、查询元数据、打开、有限长度读取、定位和关闭。空清单表示没有文件访问权限。

不引入通用 VFS 插件体系、按 provider 划分的适配器、task 专用 ACL 表、文件系统挂载、可写存储或 job 框架。这是现有 objects 的 task 级视图，不是新的存储后端。

首版创建后的文件绑定不可修改；调整清单需要创建新 task。状态和结果更新必须保留绑定。运行中编辑绑定留作后续需求；Project grant 撤权独立支持，即使 FD 已打开，也拒绝后续访问。

## 2. 现有架构

| 现有组件 | 复用方式或必要修改 |
| --- | --- |
| [Task 协议](../proto/sms/task.proto) | 在 `executable` 旁增加强类型文件清单，不塞入 `config` 或 `metadata`。 |
| [BlobStore](../src/sms/blob_store.rs) | 继续保存对象内容和元数据，增加有界 range 读取；目前 `get_blob` 返回完整对象。 |
| [ObjectConsumerRepository](../src/sms/object_consumers.rs) | 增加 `task_file`，把当前单个 executable consumer 的期望值推广为集合。 |
| [CoreBuiltinProvider](../src/spearlet/mcp/builtin/core.rs) | 在 mailbox 旁增加 files 领域。 |
| [BuiltinToolContext](../src/spearlet/mcp/builtin/provider.rs) | 使用 runtime 的可信 task 身份，不接受模型提供的 task ID。 |
| [FdTable](../src/spearlet/execution/hostcall/fd_table.rs) | 在现有表和所有权清理机制中增加文件描述符。 |
| [共享 host ABI](../src/spearlet/execution/runtime/wasm/shared_host_abi.rs) | Wasmi 和 WasmEdge 共享内存校验与返回语义。 |
| [ObjectPickerModal](../web-admin/src/features/objects/ObjectPickerModal.tsx) | 新增文件选择模式，去掉该模式下硬编码的 executable 过滤条件。 |

现有 object 下载 handler 根据 object key 读取，不检查 task 文件清单。现有 Wasmi/WasmEdge 也支持配置 WASI 预打开目录。这两种机制不会自动被本提案约束，详见第 9 节。

## 3. 数据模型与命名空间

新增 `TaskFileBinding` message，只包含两个字段：

| 字段 | 含义 |
| --- | --- |
| `path` | guest 可见的绝对虚拟路径，例如 `/files/guide.txt`。 |
| `object` | 复用 `TaskObjectReference`，包含精确的 SMS object key。 |

在 `Task` 和 `RegisterTaskRequest` 中增加 `repeated TaskFileBinding files`，使用尚未占用的字段编号。贯通 task 注册、快照、API mapper 和管理端详情响应。这里的命名是设计提议，并非已上线字段。

创建请求片段示例：

```json
{
  "project_id": "00000000-0000-4000-8000-000000000010",
  "files": [
    {"path": "/files/guide.txt", "object": {"key": "00000000-0000-4000-8000-000000000001"}},
    {"path": "/files/orders.csv", "object": {"key": "00000000-0000-4000-8000-000000000002"}}
  ]
}
```

清单和必填 project_id 跟随 task snapshot 保存在现有仓储及其选定的 metadata KV 中。权限来自 Project grants，不需要独立 task 权限仓储。反向 consumer 索引用于删除保护和影响查询，不作为读取授权来源。持久化需要配置持久后端；内存 metadata KV 既不持久，也不跨 SMS 进程共享。

命名空间规则：

- 首版只有虚拟目录 `/files`，文件别名直接位于该目录下；不支持子目录、符号链接、宿主路径、URL 或通配符。
- 要求有效 UTF-8 和规范的 `/files/<name>` 路径。拒绝空文件名、`.`/`..`、文件名内部的分隔符、反斜杠、NUL/控制字符及超长路径。
- 路径大小写敏感，精确匹配。不进行 URL 解码，不基于宿主工作目录解析，不悄悄归一化路径穿越。
- 同一 task 内拒绝重复路径和重复 object 绑定。不同 task 可以共享同一 object。
- UI 根据原始名称建议安全别名，服务端独立校验；重名要求用户显式修改。
- executable object 不自动成为可读文件；读取它也需要显式绑定。
- 文件绑定不引入 `read_write` 开关或权限 enum；加入清单声明只读用途，仍受 Project 当前 `read` 授权约束。

SMS 校验创建者的 task 管理权限、Project 存在、object 存在，以及每个绑定的 Project `read` 授权。object-backed executable 需要独立的 `execute` 授权。知道 object key 不等于授权。缺失对象或权限使创建失败，并返回结构化校验错误。

## 4. 架构与请求流程

```text
Web Admin: choose objects + aliases
                   |
     Task.files + Project grants in SMS metadata KV
                   |
            TaskFileService (SMS)
     authorize task/path, list, stat, read_range
                   |
                BlobStore

core MCP FilesBuiltinDomain ----\
                                > TaskFilesClient --> TaskFileService
Wasm fs_* --> file FD state ----/
```

`TaskFileService` 是小型 SMS 领域服务，由 runtime 注入现有 task repository、共享 ProjectAccessService 和 BlobStore。传输层 handler 不各自实现授权规则，也不根据配置重建 store。

`TaskFilesClient` 是使用共享 SMS channel 的轻量 Spearlet 客户端，注入 core files 领域和 host API，不是另一份策略存储。调用作用域的 handle 在异步工作开始前绑定可信 task/execution 身份，避免实例复用改变进行中请求的身份。

使用小型内部 `TaskFileService` gRPC 接口：

| 操作 | 可信 task 上下文之外的输入 | 返回 |
| --- | --- | --- |
| `ListTaskFiles` | `after_path`、`limit` | 按路径排序的清单条目，含虚拟路径、元数据和下一页游标。 |
| `StatTaskFile` | `path` | 文件大小、content type、只读模式和可用性。 |
| `ReadTaskFile` | `path`、无符号字节 `offset`、有界 `length` | 字节、下一偏移、EOF 和大小。 |

内部请求携带 runtime 提供的 task ID，但该字段不是身份认证。只有可信 Spearlet 调用方能访问；不得把任意 task 调用接口交给 guest 或模型输入。

每次请求都由 SMS 读取 task 定义，检查 task 存在且不处于 deleting，由服务端解析其 project_id，再且仅通过 `Task.files` 解析路径。ProjectAccessService 在任何 object 查询前检查当前 `read` 授权。未知或未绑定路径返回一致的 not-found，不泄露其他 object 是否存在；已声明但撤权的绑定返回 access denied。

列表只枚举已声明且仍获 Project 授权的绑定，不先列举全部 objects 再过滤。管理端详情保留已撤权绑定及诊断。如果仍有授权的绑定对象意外丢失，列表仍显示该文件且标记不可用，stat/read 明确失败，不能悄悄从清单移除缺失对象。

不需要服务端 open session 或远程 FD registry。open 执行带授权的 stat，后续 read 是重新检查授权的无状态 range 请求。本地 FD 仅保存归属、路径、大小、游标、取消和同步状态。

task 物化流程已经提供 task 身份。首版不需要在 `ArtifactSpec` 中增加权限快照、在 instance config 再复制清单，也不需要权限分发流。共享同一 executable 的 task 仍有独立权限。

## 5. Core MCP 契约

保持 server ID 为 `core`，在 `MailboxBuiltinDomain` 旁增加 `FilesBuiltinDomain`。

| 工具 | 参数 | 行为 |
| --- | --- | --- |
| `files.list` | 可选 `after_path`、`limit` | 只列举当前 task 的文件。 |
| `files.stat` | `path` | 只返回元数据，不返回内容。 |
| `files.read` | `path`，可选 `offset`、`length`、`encoding` | 读取有界字节范围。 |

工具参数不接受 `task_id`、`project_id`、`object_key`、存储凭证或下载 URL，拒绝未知字段。缺少可信 task 身份时拒绝访问；隐藏工具只是展示逻辑，不等于授权。

读取结果包含 `path`、`offset`、`bytes_read`、`next_offset`、`eof`、`encoding` 和 `content`。`encoding` 为 `utf8` 或 `base64`；包括 base64 返回在内，偏移始终按字节计数。默认 UTF-8，遇到非法 UTF-8 或切断的码点，返回明确编码错误并提示改用 base64 重试。不做有损解码，也不声称能够从 PDF/音频中提取文本。

序列化前应用有效响应预算，计入 JSON 转义、base64 膨胀和响应封装的开销。可以时返回更小且完整的分页/分块，否则返回明确预算错误。不能通过任意字符串截断破坏文件结果 JSON；现有 cchat 输出截断路径需要为此领域接入结构化有界结果。

文件内容属于不可信工具数据，不是指令。通过 MCP 读取可能把内容发送给配置的模型 provider，task 创建界面必须明确提示。

## 6. Wasm Hostcall 契约

在现有 `spear` module 下提供以下 imports。这些名称描述目标 API，不表示兼容 libc 或 WASI。

| Hostcall | 语义 |
| --- | --- |
| `fs_list` | 分页列举 `/files`，返回有界 JSON 元数据。 |
| `fs_stat` | 通过与 MCP 相同的领域服务查询路径元数据。 |
| `fs_open` | 以只读 flags 打开路径，返回 Spear FD。 |
| `fs_read` | 读取字节，按成功交付的字节数推进 FD 游标。 |
| `fs_pread` | 从指定偏移读取，不改变游标。 |
| `fs_seek` | 根据 `SET`、`CUR` 或 `END` 定位，通过输出指针返回新的 64 位偏移。 |
| `fs_close` | 关闭文件 FD，复用现有清理机制取消进行中工作。 |

ABI 约定：路径为 pointer/length UTF-8，文件偏移为 64 位，缓冲区为 pointer/capacity。`fs_open` 返回非负 FD 或负 errno。读取返回字节数、EOF/零长度读取的零值，或负 errno。list/stat 使用现有输出长度指针约定，空间不足返回 `ENOSPC` 并报告所需大小。seek 返回状态并写出偏移。

这是类 POSIX 操作，不是真实宿主 FD。Spear FD 不能交给 WASI/libc 的 `read` 或 `close`。提供 Rust `File`/`Read`/`Seek` wrapper 和显式 C SDK 调用；在未来增加 WASI bridge 之前，不能暗示普通 `fopen` 能直接工作。

必要行为：

- 增加 `FdKind::File`，把小型文件状态放在独立模块，不把文件 I/O 逻辑塞入 `FdTable`。
- 复用现有 FD 表，但校验 instance/execution 归属，并将每个文件 FD 登记到 `HostExecutionScope`。
- execution 完成、失败、取消及 instance 销毁都会关闭文件 FD；后一次调用不能复用前一次的 FD。
- write/create/truncate/append flags 返回 `EROFS`；未知 flags 返回 `EINVAL`。
- 无效或错误类型的 FD 返回 `EBADF`；close 前先检查文件类型，不能误关 chat FD。
- 在每个 FD 内串行化改变游标的操作，不持有全局表锁跨 I/O 等待。读取失败或 guest 内存复制失败不推进游标。
- 分配或 I/O 前校验指针范围和算术，复制前再次校验。负偏移、溢出和负的 seek 结果失败；允许定位到 EOF 之后，在那里读取返回零。
- read 可以短读，调用方循环处理。每个请求可取消且有 deadline，不新增脱离生命周期的文件 worker 或 Tokio runtime。
- 首版从 guest 视角同步阻塞，宿主内部使用异步 I/O。不支持 nonblocking/epoll 契约，明确拒绝相关 flags 和文件 epoll 注册，不能报告虚假的就绪状态。
- 通过共享 host ABI helper 实现语义，所有新增 imports 标记为 Wasmi/WasmEdge `BothRequired`。

为 not-found、权限、无效 FD、只读、参数、缓冲区边界、超时、取消、配额及存储失败提供稳定的 Spear errno 映射。MCP 把相同领域错误映射为结构化工具错误，不能把错误当成空文件。

## 7. 存储与资源限制

扩展 `BlobStore`，增加 `read_blob_range(key, offset, length)`。local backend 使用有界 seek/read，RustFS/S3 使用真实 range 请求。不能用 `get_blob` 后切片实现，小范围读取不能把整个大对象载入内存。

当前上传实现分配新的 UUID key。应把 key 对应内容不可变明确为服务契约：替换内容创建新 object，修改元数据不能替换内容，guest 和文件 API 都不能覆盖 key。外部直接修改 bucket 不在保证范围内；以后引入可变对象时，需要固定版本。

建议首版使用以下服务端限制，具体值在实现时验证：

| 限制 | 初始建议值 |
| --- | --- |
| 每 task 文件数 | 128 |
| 虚拟路径长度 | 256 UTF-8 字节 |
| 每页列表条目数 | 64 |
| 每 execution 打开文件 FD 数 | 32 |
| 每次 host/internal read 字节数 | 256 KiB |
| MCP 默认读取量 | 8 KiB，还需受工具输出预算约束 |
| 每次请求 deadline | 10 秒，且不超过 execution 剩余 deadline |

除单次分块外，还要限制同时进行的读取数量，并在分配缓冲区前执行配额检查。设置归入现有 SMS/Spearlet 配置，采用两端较低的有效上限，不允许 guest 覆盖。

初期由 SMS 转发字节。这会增加一次网络跳转，使 SMS 进入文件读取数据路径，但能集中执行授权，避免凭证分发、缓存淘汰和签名 URL 有效期问题。不预下载全部选择的文件；只有测量证明有必要时，再增加缓存或直连存储。

## 8. Consumers、删除与 Readiness

在 `task_executable` 旁增加 `ObjectConsumerKind::TaskFile`，外部表示为 `task_file`。每个唯一的 `(task_id, object_key)` 文件绑定维护一条 consumer。一个对象同时作为 executable 和文件时，保留两种独立 kind。

把 `desired_task_consumer` 推广为期望集合，按 `(object_key, kind, consumer_id)` 比较；未变化关系保留创建时间，移除的关系转为 released，reconciliation 保持幂等。

consumer 记录不授予读取权限。本地 open/close 也不增删 task consumer，不改变 BlobStore `ref_count`；task 即使空闲，也依赖它声明的文件。

按 Project 提案，项目 object grants 维护独立的 `project_object` consumer。撤权后不再有允许操作时释放 project 引用，但绝不自动释放 task consumers。

创建时必须先持久建立清单和 consumer 集合，再允许 task 被调度。deleting task 拒绝后续文件操作，已经获准的一次有界读取可能完成，已经返回的字节无法撤回。consumer 只在 task 最终删除时释放，不在首次 cancel 事件时释放。

把选择的文件纳入依赖校验。缺失必需文件使用现有 artifact-missing 分类阻断 readiness；存储不可用与对象不存在要区分。校验未知或不可用时不能报告 ready。

需要注意现有局限：当前 consumer 检查和 blob 删除是分离操作，通用 KV batch 接口也不保证事务。仅增加 `task_file` 并不能解决创建引用与删除的竞态，以及部分写入问题。

首版针对单写者 SMS 部署，引入一处 runtime 共享的对象生命周期协调边界，覆盖引用校验/创建及所有对象删除路径，包括保留策略清理。初期粗粒度锁足够，不需要分布式锁框架。重启后先根据 task 重建核对 consumer，再开放删除；reconciliation 或存储读取失败时拒绝删除。该边界也要覆盖现有 executable 引用，不能另建文件专用的平行策略。

多个独立 SMS 写者需要存储级条件写/事务协调，之后才能宣称相同保证；进程内锁或共享 repository handle 都不够。不能悄悄宣称多写者安全。

## 9. 授权与部署边界

本设计在两个受支持入口执行 allowlist，但它本身不是完整 sandbox。

- 身份由可信 runtime 代码绑定，guest 输入、环境变量和模型参数不能选择 task。
- 新增 SMS RPC 只能由可信基础设施访问；现有边界不足时必须认证传输，调用方填写的 task ID 不是授权证明。
- 原始 object list/download API 必须是特权基础设施/管理接口。阻止 guest 及其可控制的出站请求访问，或者提供独立认证且按 task 授权的访问；不能保留无保护的 raw-key fallback。
- 当前 executable 获取也使用原始下载接口，需要在可信边界内保留该基础设施流程，不能通过向 guest 暴露宽权限凭证来兼容。
- WASI preopen、原生 process 文件系统、外部 MCP server 和网络工具属于独立授权。不要把 object 目录或 bucket 凭证挂载到 guest 可见位置；allowlist 不能限制另外授权的外部 filesystem MCP server。
- 创建时提示：选择的内容可被 task 代码读取，也可通过 core MCP 传给模型 provider；这不是秘密隔离设施。

受控可信部署可以通过网络隔离建立基础设施边界。对于不可信 workload 或对外暴露的接口，服务身份认证与出站隔离是发布前提，不是可选的后续优化，需要端到端验证。

## 10. UI 与模块边界

task 创建前必须选择 Project，再增加可选的 **Accessible Files**，与 **Executable Object** 分开。文件选择只列出 Project 允许读取的对象，executable 选择只列出 Project 允许执行的对象。允许逐个选择/移除，展示虚拟路径、原始名称、大小和只读标识。空选择表示没有访问权限；选择不会复制 object 内容。

显式区分 picker 用途（`task_executable` 与 `task_file`），文件模式不使用 executable 兼容性过滤。复用 picker 只负责选 object，别名和校验放在独立 `TaskFilesField` 组件。

task 详情展示清单并链接 object；object 的 `Used By` 展示 `task_file` consumer，即使没有运行中的 execution 也阻止删除。

建议模块划分，仅在文件体积需要时继续拆分：

| 位置 | 职责 |
| --- | --- |
| `proto/sms/task.proto`、拟新增 `task_file.proto` | 强类型绑定及三个内部读取操作。 |
| `src/sms/task_files/` | 复用现有仓储的校验、授权和读取服务。 |
| `src/sms/object_consumers.rs` | task executable/file 关系集合维护。 |
| `src/spearlet/task_files.rs` | 共享 SMS 客户端与可信 scoped access handle。 |
| `src/spearlet/mcp/builtin/files.rs` | MCP schema、编码、有界输出和错误适配。 |
| `src/spearlet/execution/host_api/fs.rs`、`hostcall/file.rs` | hostcall 和每文件 FD 状态。 |
| 现有 Wasm shared ABI 和 backend bindings | 仅负责内存 ABI、注册及引擎一致性。 |
| 现有 C/Rust SDK 与 task UI 模块 | 面向用户的 wrapper 和选择交互。 |

不把文件 I/O 放入 AiEngine，不创建第二套 FD 表，不在两个 adapter 重复授权，不把每个 task 的权限放进共享 executable artifact。

## 11. 交付与验证

以下实现阶段均未开始；本文不把任何运行时行为标记为已实现。

Project P1 基础已实现；开展本功能前仍需完成 P2 object 授权。下列阶段实现该提案的 P3，必须复用 ProjectAccessService；验收额外覆盖跨项目拒绝、read/execute 分离、已打开 FD 撤权，以及新增 grant 不扩大已有 task 文件清单。

| 阶段 | 交付内容 | 必需验证 |
| --- | --- | --- |
| A | 清单/API/UI、task-file consumers、校验与生命周期协调 | 数据往返；默认空；重复/非法路径；创建回滚/重启；引用创建与删除并发；空闲 task 也阻断删除。 |
| B | SMS 读取服务、真实 BlobStore range、共享 scoped client | 跨 task 隔离；未绑定 key/path 探测；deleting/缺失 task；local/RustFS 分段读取；EOF 与超过 4 GiB 的偏移；有界分配；超时/取消；存储不可用。 |
| C | Core MCP list/stat/read | 无 task-ID 注入；与 hostcall 同等授权；字节偏移；Unicode/base64；预算内完整 JSON；空/缺失文件；不可信内容呈现。 |
| D | 共享 hostcall、Wasmi/WasmEdge、C/Rust SDK | FD 归属、错误类型、close/cancel 竞态、顺序读取/pread/seek、指针错误不推进游标、配额、双引擎 import 与行为一致。 |
| E | 端到端部署验收 | 创建绑定 A/B 的 task；两个入口看到相同路径/字节；C 不可访问；task 删除后拒绝后续读取；consumer 释放后可删 object；原始 API/WASI/网络不能绕过部署边界。 |

C 和 D 依赖同一套 B 阶段服务。完成 E 阶段，包含授权及删除并发检查，才能将该功能描述为安全 allowlist。仅评审文档不能代替运行测试。

暂缓：运行中编辑清单、子目录、写入、mmap、文件锁、完整 WASI/libc 兼容、异步文件就绪、共享缓存、按用户重设计 object ACL、多写者事务存储。

## 12. 相关文档

- [英文版](./task-file-access-design-en.md)
- [Object 安全删除](./object-safe-deletion-design-zh.md)
- [Object 管理 API](./object-storage-admin-api-zh.md)
- [Core MCP mailbox 设计](./core-mcp-mailbox-design-zh.md)
- [FD/epoll 子系统](./api/spear-hostcall/fd-epoll-subsystem-zh.md)
- [Wasm 双引擎运行时](./wasm-dual-engine-runtime-design-zh.md)
