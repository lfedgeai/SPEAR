# Project 文件系统传输接口

[English](./project-filesystem-api-en.md) | [设计与实施状态](./project-filesystem-design-zh.md)

独立文件系统已提供 SMS 类型化 RPC 服务、管理 HTTP 适配器、Project 文件浏览器和基于文件句柄的 MCP/Wasm 适配器。这些接口不导入 Objects，也不暴露内容存储键。旧 Object 授权创建和运行时读取接口已移除。

文件句柄代表一次成功的 `open`，不代表文件本身。HTTP、RPC 和 MCP 用 `handle_id` 引用它；Wasm guest 使用本地 `fd`。读句柄固定打开时的版本，写句柄暂存改动，仅在显式 `close` 时发布。

## 信任与归属

[RPC 协议](../proto/sms/project_fs.proto) 定义 `ProjectFileSystemService`。每个请求必须携带恰好一种可信主体：管理端的 `project_id` 或运行端的 `task_id`，以及 owner。SMS 从权威状态解析 Task 的 Project。不得向不可信调用方暴露此可信 RPC 传输。

HTTP 沿用既有管理服务安全模型。生产环境应配置 `SMS_WEB_ADMIN_TOKEN` 和网络访问控制。HTTP 始终从路由取得 Project，并设置 owner 为 `web-admin`；JSON 请求体不能覆盖身份或 owner。这是统一可信管理域，不是逐用户鉴权。运行时适配器必须从 execution 上下文派生 owner，不接受模型或 guest 参数。

read/write/close 要求当前授权有效。abort 和 abort-owner 则匹配句柄保存的主体与 owner，因此 Task 删除或撤权后仍能清理。清理幂等且绝不发布；它既不泄露也不影响其他身份的句柄。abort 返回成功不表示撤销已经完成的 close。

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
| POST | `/handles` | JSON `path`、`mode`，可选 `expected_revision` | 句柄、节点与起始偏移 |
| GET | `/handles/{handle_id}/data` | Query `offset`、`length` | 原始字节，`application/octet-stream`，`Cache-Control: no-store` |
| PUT | `/handles/{handle_id}/data` | Query `offset`，原始字节请求体 | `next_offset` |
| POST | `/handles/{handle_id}/close` | 无请求体 | 最终节点元数据 |
| DELETE | `/handles/{handle_id}` | 无请求体 | 取消且不发布 |

模式为 `read`、`create`、`replace`、`append`。拒绝未知字段及模式。节点 `kind` 使用 proto 枚举的数值 JSON 表示：`1` 为目录，`2` 为文件。根节点 ID 为空，路径为 `/`。目录默认每页 64 项，最多 128 项；将 `next_name` 作为下一页的 `after_name`。

## 传输流程

1. 以显式模式打开句柄。replace/append 可提供预期节点版本，以检测过时选择。
2. 每次传输最多 65,536 字节。写入使用返回的顺序偏移；在原偏移重传完全相同字节是安全的。append 从原文件大小开始，原内容计入 buffer 限额。
3. 显式 close 才上传并发布。close 前旧文件保持可见，新建路径仍不存在。
4. close 响应丢失时，在结果保留期内重试同一句柄的 close。不要重新打开并重放 append。普通 RPC 截止时间为 10 秒；HTTP close 使用配置的上传超时加 10 秒。超时表示结果未知，不能证明操作失败或已取消。
5. 主动取消时调用 abort。读句柄也应 close 或 abort，以释放固定版本。遗弃句柄过期后清理，不提交。

settings 返回文件 buffer 限额、传输限额与 close 上传超时。HTTP 在转发 RPC 前以 413 拒绝超过 65,536 字节的传输请求体。这是一套传输协议，不引入额外 multipart 上传 buffer。

## Project 文件浏览器

Project 页面先检查旧 Object 授权。检查失败会阻止展示浏览器；授权非空时显示只允许撤销的面板。SMS 对管理和 Task 身份执行相同迁移保护：撤销前全部普通 FS 操作返回 `FailedPrecondition`（HTTP 409）。保存的句柄 owner 仍可执行 abort。撤销不会复制或删除 Objects。

旧管理仅保留 `ListProjectFiles`、`RemoveProjectFile`，对应 HTTP GET `/admin/api/projects/{project_id}/files` 和 DELETE `/admin/api/projects/{project_id}/files/{binding_id}`。POST 现在返回 405。`AddProjectFile`、`ListTaskFiles`、`StatTaskFile`、`ReadTaskFile` 已从 RPC 协议移除，不转接到 ProjectFS。撤权记录完成 sync 后才释放 `project_file` 删除保护；重试和启动 reconciliation 修复中断的清理。任务执行文件 consumer 继续受到保护。需要在新 FS 中使用 Object 内容时，必须通过新 FS API 显式上传。

浏览器支持根 `/`、面包屑、目录分页、新建目录、上传、二进制下载、替换、append、移动/重命名、删除确认和 Agent 写策略。校验名称但不静默改写本地文件名。替换、append 和下载会传递选中节点的版本。目录删除不递归。

上传使用最多 64 KiB 的顺序分段，并检查完整写 buffer 限额，包含 append 原内容。仅成功 close 才确认保存。close 未确认时保留原句柄，并阻止后续修改，直到 **Retry close** 成功或选择 **Release handle**。释放不能撤销已经发布的 close；再次 append 前应检查刷新后的节点。

取消或切换 Project/页面时取消未完成传输，绝不自动 close。清理失败由 SMS 句柄过期兜底。close 期间离开不能撤销发布，并会失去本地重试控件，因此应尽量等待确认。下载完成或失败后都会释放读句柄。下载读取固定版本的分段，但最终会在浏览器组装完整 Blob，因此浏览器内存随文件大小增长。

Agent 写策略控制 MCP 和 Wasm 写句柄。浏览器明确说明共享文件系统和显式 close 行为。删除满足空项目条件的 Project 时，同时删除其文件系统写策略键。

## 运行时 API

MCP 要求可信 Task 和 execution ID，提供 `files.list`、`stat`、`mkdir`、`move`、`remove`、`open`、`read`、`write`、`close` 和 `abort`。所有参数拒绝未知字段；模型不能选择 Project、Task、owner 或内容键。

- `list`：必填 `path`，可选 `after_name` 和 `limit`（默认及最大值均为 64）。
- `stat`、`mkdir`、`remove`：`path`；`move`：`path` 和 `destination`。
- `open`：`path`、`mode`（`read/create/replace/append`）、可选 `expected_revision`；返回 `handle_id`、固定版本 entry、起始 offset 和 close 超时。
- `read`：`handle_id`，可选 `offset`（默认 0）和 `length`（默认 4096，最大 8192）。返回 `encoding`、`content`、`bytes_read` 和 `next_offset`。使用 open 返回的 entry size 判断 EOF。
- `write`：`handle_id`、顺序 `offset`、`encoding`（`utf8/base64`）及 `content`，解码后最多 8192 字节。仅写入缓冲；同一 offset 的相同字节重试不重复追加。
- `close`：`handle_id`；唯一发布操作。RPC 失败返回 `status: close_unconfirmed` 和原 handle ID。重试该句柄，禁止重新打开并重放 append。获取 settings 失败发生在发送 close 之前。
- `abort`：`handle_id`；释放但不保存。JSON 参数含转义最多 65536 字节。

Wasm imports 由 Wasmi 和 WasmEdge 共用。`fs_list(path_ptr, path_len, after_ptr, after_len, limit, out_ptr, out_len_ptr)` 现在必须显式指定目录。`fs_open(path_ptr, path_len, mode)` 使用 **0 read、1 create、2 replace、3 append**，不是 POSIX 位标志。路径最多 4096 字节；单次传输最多 65536 字节。

`fs_read`、`fs_pread`、`fs_seek` 和 `fs_stat` 保留参数形状。Seek 仅适用于读句柄，基于固定版本大小；pread 不改变游标。新增 `fs_write(fd, ptr, length)`、`fs_abort(fd)`、`fs_mkdir(ptr, len)`、`fs_remove(ptr, len)` 和 `fs_move(ptr, len, destination_ptr, destination_len)`。目录修改返回 0 或负 errno。guest 复制失败和被拒绝的 write 不推进游标。`fs_close(fd)` 失败保留 FD 供重试，但禁止继续 write。不提供随机写或 flush。

运行时作用域关闭先取消并排空本地任务，再使用保存的 Task/execution 身份等待 AbortOwner，最多两秒，Task 删除后仍可清理。正常返回和 trap 都不发布未关闭写入。同步 Drop 只发送本地取消信号；网络故障、进程丢失或 open 响应丢失时，可能需要 SMS 过期机制释放远端句柄。Abort 不能撤销已发布的 close。

[C 头文件](../sdk/c/include/spear.h)和 [Rust sys imports](../sdk/rust/crates/spear-wasm-sys/src/lib.rs)已对齐 ABI。仅 wasm32 可用的 [Rust fs 模块](../sdk/rust/crates/spear-wasm/src/fs.rs)提供不可克隆的 `File` 所有权、有界读写、显式 close 重试及仅 abort 的 Drop。List/stat 使用调用方输出缓冲，ENOSPC 返回所需长度。这不会把 ProjectFS 挂载到 WASI 或 `std::fs`。

## 错误

HTTP JSON `{"error":...,"message":...}` 保留 RPC 错误码和消息。参数非法映射为 400，节点或句柄不存在为 404，授权拒绝为 403，状态或版本冲突为 409，总配额耗尽为 422，存储不可用为 503，截止时间到期为 504。`EFBIG`、`EROFS`、`ENOTEMPTY` 等文件系统前置条件错误使用 409，并保留准确的符号消息。Axum 解析和请求体限额错误使用框架响应。

传输层不增加 `flush`、`commit`、随机写、权限继承或请求失败时自动 close。
