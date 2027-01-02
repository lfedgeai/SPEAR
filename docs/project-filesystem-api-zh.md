# Project 文件系统传输接口

[English](./project-filesystem-api-en.md) | [设计与实施状态](./project-filesystem-design-zh.md)

独立文件系统已提供 SMS 类型化 RPC 服务、管理 HTTP 适配器、Project 文件浏览器和基于文件句柄的 MCP/Wasm 适配器。这些接口不导入 Objects，也不暴露内容存储键。旧 Object 授权创建和运行时读取接口已移除。

文件句柄代表一次成功的 `open`，不代表文件本身。HTTP、RPC 和 MCP 用 `handle_id` 引用它；Wasm guest 使用本地 `fd`。读句柄固定打开时的版本，写句柄暂存改动，仅在显式 `close` 时发布。

## 信任与归属

[RPC 协议](../proto/sms/project_fs.proto) 定义 `ProjectFileSystemService`。每个请求必须携带恰好一种可信主体：管理端的 `project_id` 或运行端的 `task_id`，以及 owner。SMS 从权威状态解析 Task 的 Project。不得向不可信调用方暴露此可信 RPC 传输。

HTTP 沿用既有管理服务安全模型。生产环境应配置 `SMS_WEB_ADMIN_TOKEN` 和网络访问控制。HTTP 始终从路由取得 Project，并设置 owner 为 `web-admin`；JSON 请求体不能覆盖身份或 owner。这是统一可信管理域，不是逐用户鉴权。运行时适配器必须从 execution 上下文派生 owner，不接受模型或 guest 参数。

服务端读取和写控制要求当前授权有效。本地缓冲不代表获得发布授权：定期续租及 prepare/commit 会重新校验策略、Task 身份与 write epoch。abort 和 abort-owner 则匹配保存的主体与 owner，因此 Task 删除或撤权后仍能清理。清理幂等且绝不发布；它既不泄露也不影响其他身份的句柄。abort 返回成功不表示撤销已经完成的 close。

## 管理端接口

下列路径均相对于 `/admin/api/projects/{project_id}/fs`。

| 方法 | 路径 | 输入 | 结果 |
| --- | --- | --- | --- |
| GET | `/settings` | 无 | 写权限策略与限额 |
| PUT | `/settings` | JSON `{"agent_writable":true}` | 更新后的策略 |
| GET | `/list` | Query `path`，可选 `after_name`、`limit` | 节点及 `next_name` |
| GET | `/entry` | Query `path` | 节点元数据 |
| POST | `/entry` | JSON `{"path":"/reports"}` | 创建目录 |
| DELETE | `/entry` | Query `path` | 删除文件或空目录 |
| POST | `/move` | JSON `{"path":"/old","destination":"/new"}` | 移动后的节点 |
| POST | `/handles` | JSON `path`、`mode:"read"`，可选 `expected_revision` | 读快照、节点与起始偏移 |
| GET | `/handles/{handle_id}/data` | Query `offset`、`length` | 原始字节，`application/octet-stream`，`Cache-Control: no-store` |
| DELETE | `/handles/{handle_id}` | 无请求体 | 释放读快照 |

`/handles` 只接受 `read`；`/writes` 接受 `create`、`replace`、`append`。拒绝未知字段及模式。节点 `kind` 使用 proto 枚举的数值 JSON 表示：`1` 为目录，`2` 为文件。根节点 ID 为空，路径为 `/`。目录默认每页 64 项，最多 128 项；将 `next_name` 作为下一页的 `after_name`。

## 直传写控制

浏览器使用以下相对于 `/admin/api/projects/{project_id}/fs` 的路由。Spearlet 使用对应的持久 RPC 控制，从共享本地 runtime 直接上传。

| 方法 | 路由 | 用途 |
| --- | --- | --- |
| POST | `/writes` | 使用规范 `write_id`、`path`、`mode` 和可选 `expected_content_revision` 开始 |
| GET / DELETE | `/writes/{id}` | 查询保存结果 / 取消且不发布 |
| POST | `/writes/{id}/prepare` | 冻结 `size`、32 字节数字数组 `sha256` 与 `content_type`，获取签名票据 |
| POST | `/writes/{id}/renew` | 在最大生命周期内延长空闲租期 |
| POST | `/writes/{id}/commit` | 校验上传对象并原子发布；重试返回历史节点 |
| GET | `/writes/{id}/base` | 使用 `offset` 和 `length` 读取 append 固定的原始字节，单次最多 65536 |

会话状态使用数字：1 OPEN、2 PREPARED、3 COMMITTED、4 CONFLICT、5 ABORTED、6 EXPIRED。Begin 返回 project ID 和租期截止时间。Prepare 禁止缓存，签发最多 120 秒有效的条件 PUT。8 KiB 控制请求体限制与文件大小无关。这些控制要求 `sms-rustfs` 与 S3 后端；Local 模式不会静默中转字节。

在本地冻结完整文件，计算 SHA-256，prepare 后直接 PUT，再 commit。Append 包含原始固定基础内容，不重新查找当前路径。PUT 失败、响应丢失和条件冲突必须通过校验后的 commit/status 确认，不能重新打开另一次 append。Commit 结果未知时保留原 ID 和冻结数据。取消使用该 ID 执行 abort，终态会话不能复活。后续覆盖/删除后，已提交快照仍在结果保留期内可查询。

已准入的基础内容读取保护原内容直到该 IO 完成或取消，即使期间 Abort/Expiry 移除了会话 pin。进入终态后拒绝后续基础内容读取。活动基础内容读取受 `max_handles` 约束；此保护不授予 commit 权限，也不跨存储 IO 持有领域锁。

## 运行时传输

1. 以显式模式打开。读取使用 SMS 读句柄与可选预期节点版本；写入使用持久会话与可选预期内容版本。
2. 每次最多 65,536 字节写入共享 Spearlet 缓冲。写入使用返回的顺序偏移；在原偏移重传完全相同字节是安全的。append 从原文件大小开始，原内容计入 buffer 限额。写入字节不经过 SMS。
3. 显式 close 才上传并发布。close 前旧文件保持可见，新建路径仍不存在。发布比较打开时的 `content_revision` 而非节点版本：改名/移动可以成功且不使写者失效，其他内容发布则造成冲突。删除重建不会使句柄重新绑定。
4. close 响应丢失时，在结果保留期内重试同一句柄的 close。不要重新打开并重放 append。普通 RPC 截止时间为 10 秒；HTTP commit 使用配置的上传超时加 10 秒。超时表示结果未知，不能证明操作失败或已取消。
5. 主动取消时调用 abort。读句柄也应 close 或 abort，以释放固定版本。遗弃句柄过期后清理，不提交。

settings 返回文件 buffer 限额、传输限额与 close 上传超时。Spearlet 另限制单文件 16 MiB、本地写缓冲总量 128 MiB 和 256 个准入句柄。冻结 HTTP 请求体的克隆在释放前始终保留字节配额。SMS Open 仅支持读取，CloseRead 仅释放快照。Write 和发布型 Close RPC、HTTP 句柄 PUT 和 close 路由，以及 SMS 写缓冲均已移除。

每个 execution 最多准入 32 个本地写会话，同时受全局句柄上限限制。从准入起 3600 秒的统一绝对截止时间覆盖设置、Begin、全部 append 基础读取和续租；续租不能延长该期限。既有单 RPC 10 秒期限以及更短的 host 期限仍然有效。超时/取消会丢弃 pending open。已知会话执行尽力 AbortWrite，清理期间继续持有准入名额；未知 Begin 结果由远端过期处理。清理与本地维护都不发布内容。

runtime 最多保留 4096 条 owner 记录，以 SMS endpoint、Task 和 execution 为键。达到容量时仍可找回既有身份，新身份返回 ResourceExhausted，不驱逐存活的取消屏障。外部引用存在时不会回收；否则，没有取消或 Project 历史的未使用记录可立即回收，已取消或有 Project 历史的记录保留至最近一次查找、成功 Begin 或 owner 清理尝试之后 3600 秒。失败 Project 清理身份跨客户端重建保留，供显式重试；成功清理移除对应 Project 身份，但取消状态仍保留到期限。这里没有自动重试队列或跨进程永久 owner 撤销：进程退出或无外部引用的记录到期后，可信执行调度不得复用已结束 execution。远端终态会话仍不能复活。

SMS 保留 `max_write_buffer_bytes` 作为单次上传大小限制，必须非零且不超过 `isize::MAX`。废弃的 SMS `max_total_buffer_bytes` 配置会被拒绝；总字节准入仅由共享 Spearlet runtime 管理。元数据布局为 `distributed-write-v1`，旧布局启动失败且不修改已存储数据。

## Project 文件浏览器

Project 页面先检查旧 Object 授权。检查失败会阻止展示浏览器；授权非空时显示只允许撤销的面板。SMS 对管理和 Task 身份执行相同迁移保护：撤销前全部普通 FS 操作返回 `FailedPrecondition`（HTTP 409）。保存的句柄 owner 仍可执行 abort。撤销不会复制或删除 Objects。

旧管理仅保留 `ListProjectFiles`、`RemoveProjectFile`，对应 HTTP GET `/admin/api/projects/{project_id}/files` 和 DELETE `/admin/api/projects/{project_id}/files/{binding_id}`。POST 现在返回 405。`AddProjectFile`、`ListTaskFiles`、`StatTaskFile`、`ReadTaskFile` 已从 RPC 协议移除，不转接到 ProjectFS。撤权记录完成 sync 后才释放 `project_file` 删除保护；重试和启动 reconciliation 修复中断的清理。任务执行文件 consumer 继续受到保护。需要在新 FS 中使用 Object 内容时，必须通过新 FS API 显式上传。

浏览器支持根 `/`、面包屑、目录分页、新建目录、上传、二进制下载、替换、append、移动/重命名、删除确认和 Agent 写策略。校验名称但不静默改写本地文件名。替换和 append 传递选中的内容版本，下载传递节点版本。目录删除不递归。

上传使用上述直传控制，检查包含 append 原内容的完整缓冲限额，并将一个冻结 Blob 发往签名对象 URL。不携带管理凭证或 cookies，不跟随重定向。仅经校验的 commit 才确认保存。保存未确认时保留 write ID、Blob 和冻结规格，并阻止后续修改，直到**重试保存（Retry save）**成功或**取消写入（Cancel write）**得到确认。重试先查询状态，绝不重新构造或追加基础内容。取消失败时保留同一 pending write，允许重试清理。取消不能撤销发布，再次 append 前应检查刷新后的节点。

取消或切换 Project/页面时取消未完成传输，绝不自动 commit。每次重试使用新的调用方取消信号，并登记到首次上传共用的卸载清理路径。状态和 prepare 响应返回后，以及 PUT 后，都会先检查取消再进入下一阶段。已发送的控制请求可能在远端完成；commit 期间离开不能撤销发布，并会失去本地重试控件，因此应尽量等待确认。清理失败由会话过期兜底。下载完成或失败后都会释放读句柄。上传摘要与下载都在本地组装完整字节，浏览器内存随实际文件大小增长。部署需要安全上下文 WebCrypto、浏览器可达的签名端点，以及允许 PUT 和签名请求头的 CORS。

Agent 写策略控制 MCP 和 Wasm 写句柄。浏览器中英文提示区分浏览器提交校验与 MCP/Wasm 显式 close，展示持久 write ID，并且不承诺取消能回滚内容。删除满足空项目条件的 Project 时，同时删除其文件系统写策略键。

## 运行时 API

MCP 要求可信 Task 和 execution ID，提供 `files.list`、`stat`、`mkdir`、`move`、`remove`、`open`、`read`、`write`、`close` 和 `abort`。所有参数拒绝未知字段；模型不能选择 Project、Task、owner 或内容键。

- `list`：必填 `path`，可选 `after_name` 和 `limit`（默认及最大值均为 64）。
- `stat`、`mkdir`、`remove`：`path`；`move`：`path` 和 `destination`。
- `open`：`path`、`mode`（`read/create/replace/append`），读取可传 `expected_revision`，写入可传 `expected_content_revision`；错误版本字段直接拒绝，不作为别名。返回 `handle_id`、固定版本 entry、起始 offset 和 close 超时。
- `read`：`handle_id`，可选 `offset`（默认 0）和 `length`（默认 4096，最大 8192）。返回 `encoding`、`content`、`bytes_read` 和 `next_offset`。使用 open 返回的 entry size 判断 EOF。
- `write`：`handle_id`、顺序 `offset`、`encoding`（`utf8/base64`）及 `content`，解码后最多 8192 字节。仅写入缓冲；同一 offset 的相同字节重试不重复追加。
- `close`：`handle_id`；唯一发布操作。RPC 失败返回 `status: close_unconfirmed` 和原 handle ID。重试该句柄，禁止重新打开并重放 append。获取 settings 失败发生在发送 close 之前。
- `abort`：`handle_id`；释放但不保存。JSON 参数含转义最多 65536 字节。

Wasm imports 由 Wasmi 和 WasmEdge 共用。`fs_list(path_ptr, path_len, after_ptr, after_len, limit, out_ptr, out_len_ptr)` 现在必须显式指定目录。`fs_open(path_ptr, path_len, mode)` 使用 **0 read、1 create、2 replace、3 append**，不是 POSIX 位标志。路径最多 4096 字节；单次传输最多 65536 字节。

写入要求 SMS 启用 `sms-rustfs` 并配置 S3/RustFS 后端。默认 `wasmi,rocksdb` 通道没有字节写入回退路径：Begin 返回 FailedPrecondition，当前 host ABI 映射为 `-EIO`，不是 `-ENOSYS`。读取和元数据操作仍受授权控制并保持可用。[Wasm 契约](../src/spearlet/execution/runtime/wasm/backends/tests_hostcall_contracts/project_files.rs)在两条通道验证 return/trap 清理，并要求预期末尾 trap 之前存在完成标记。

`fs_read`、`fs_pread`、`fs_seek` 和 `fs_stat` 保留参数形状。Seek 仅适用于读句柄，基于固定版本大小；pread 不改变游标。新增 `fs_write(fd, ptr, length)`、`fs_abort(fd)`、`fs_mkdir(ptr, len)`、`fs_remove(ptr, len)` 和 `fs_move(ptr, len, destination_ptr, destination_len)`。目录修改返回 0 或负 errno。guest 复制失败和被拒绝的 write 不推进游标。`fs_close(fd)` 失败保留 FD 供重试，但禁止继续 write。不提供随机写或 flush。

运行时作用域关闭先取消并排空本地任务，再使用保存的 Task/execution 身份等待 AbortOwner，最多两秒，Task 删除后仍可清理。正常返回和 trap 都不发布未关闭写入。同步 Drop 只发送本地取消信号；网络故障、进程丢失或 open 响应丢失时，可能需要 SMS 过期机制释放远端句柄。Abort 不能撤销已发布的 close。

[C 头文件](../sdk/c/include/spear.h)和 [Rust sys imports](../sdk/rust/crates/spear-wasm-sys/src/lib.rs)已对齐 ABI。仅 wasm32 可用的 [Rust fs 模块](../sdk/rust/crates/spear-wasm/src/fs.rs)提供不可克隆的 `File` 所有权、有界读写、显式 close 重试及仅 abort 的 Drop。List/stat 使用调用方输出缓冲，ENOSPC 返回所需长度。这不会把 ProjectFS 挂载到 WASI 或 `std::fs`。

## 错误

HTTP JSON `{"error":...,"message":...}` 保留 RPC 错误码和消息。参数非法映射为 400，节点或句柄不存在为 404，授权拒绝为 403，状态或版本冲突为 409，上传大小或总配额耗尽为 422，存储不可用为 503，截止时间到期为 504。Prepare 以 `File exceeds upload limit` 拒绝超限文件，会话保持 OPEN。`EFBIG`、`EROFS`、`ENOTEMPTY` 等文件系统前置条件错误使用 409，并保留准确的符号消息。Axum 解析和请求体限额错误使用框架响应。

持久协议增加显式 CommitWrite，但不增加 `flush`、随机写、权限继承或请求失败时自动提交。不提供旧字节写 RPC/HTTP 兼容路径。Begin 在解析父目录前校验创建路径深度；撤权重授后旧 Task write epoch 返回 PermissionDenied。上传对象不存在时 Commit HEAD 校验返回 NotFound，仍可使用同一冻结会话重试。
