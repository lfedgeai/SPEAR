# Project 文件访问

状态：**已退出的历史契约**。下列章节描述原实现，不代表当前可用的运行时 API。[English version](./project-file-access-en.md)。

请使用已实现的独立文件系统：根为 `/`，支持写入、append 和显式 close 发布，参见[当前 API](./project-filesystem-api-zh.md)及[设计](./project-filesystem-design-zh.md)。旧管理仅保留查询与撤销。旧授权非空时阻止访问新 FS，必须显式撤销；Objects 和无关 consumer 保留。不提供旧路径别名或自动内容迁移。

## 契约

在 **Projects > File access > Add file** 选择已上传的 Object，分配 `/files/<name>`。该 Project 当前与未来的全部直属 Task 立即可以列举和读取，不需要 Task 再次选择文件。父项目、子项目、兄弟项目之间不继承权限。

绑定为 `{binding_id, path, object_key}`，以 `ProjectFiles` protobuf 保存于既有 metadata KV 的 `project:files:{project_id}`。空目录不授予读取权限。持久性取决于 KV 后端，`memory` 不持久化。文件继续使用不可变 Objects，不为每个 Project 复制内容。只接受 `user_uploaded` Objects；execution 产物由归档保留策略清理，因此不接受为项目文件。

文件名区分大小写，采用扁平 ASCII：1-128 个字母、数字、点、下划线或连字符，拒绝 `.`、`..`。不支持路径穿越、嵌套目录、URL 解码、宿主路径、glob 或符号链接。每个 Project 最多 128 个绑定。同一 Object 可以有多个别名；同路径同 Object 幂等，同路径不同 Object 冲突。替换必须显式撤权后重新授权。

## 管理 API

以下路由沿用现有可信管理员认证边界：

| HTTP | 返回 |
| --- | --- |
| `GET /admin/api/projects/{id}/files` | `{files: [...]}` |
| `POST /admin/api/projects/{id}/files`，请求 `{path, object_key}` | 包含服务端生成 ID 的绑定 |
| `DELETE /admin/api/projects/{id}/files/{binding_id}` | `{success: true}`，重复撤权幂等 |

创建请求拒绝未知字段。校验错误、记录不存在、路径/依赖冲突、配额超限分别使用 HTTP 400、404、409、422。即使 Project 没有 Task，只要还有文件绑定就不能删除。

[Project 协议](../proto/sms/project.proto) 在现有 `ProjectService` 上增加列举/授权/撤权管理 RPC 及三个内部读取 RPC，不创建第二个服务实例：

| RPC | 输入 | 输出 |
| --- | --- | --- |
| `ListTaskFiles` | 可信 `task_id`、可选 `after_path`、`limit` | `files`、`next_path` |
| `StatTaskFile` | 可信 `task_id`、`path`、可选 `binding_id` | `path`、`binding_id`、`size`、`content_type`、`available` |
| `ReadTaskFile` | 文件请求、字节 `offset`、`length` | `data`、`next_offset`、`eof`、`size` |

列表按路径排序，默认 32 项、最多 64 项。空 `next_path` 表示结束。分页为实时视图，不保证并发配置变更期间的跨页快照。内容丢失时仍显示目录项并标记 `available=false`，读取明确失败。

## 授权与生命周期

[SMS 文件逻辑](../src/sms/project_files.rs) 从权威快照解析 Task，拒绝不存在或 deleting 的 Task，只解析其所属 Project 当前绑定。未知路径或过期绑定 ID 在查询 Object 前拒绝。guest 和模型不能提供 Project ID 或 Object key。

打开文件保存绑定 ID，不保存永久权限。read、seek 重新检查当前授权。撤权后拒绝后续读取，包括已有 FD；同路径重新授权生成新 ID，不能恢复旧 FD。已获准的范围读取可以完成，已经返回的字节无法收回。

每个绑定维护带显式 `project_id` 的 `project_file` Object consumer，即使还没有 Task 也保护对象删除。consumer 是反向依赖索引，不是授权来源：

1. 授权：先建立 consumer 保护，再发布绑定。
2. 撤权：先移除绑定，再释放过期保护。
3. 启动：提供服务前核对全部 Project 文件 consumers，失败则停止启动。

部分失败可能保守地多保护 Object，直到重试或启动核对恢复。runtime 共享生命周期读写锁协调文件读取、授权变更与 HTTP Object 删除；Project 归属锁同时协调项目删除。读取持有生命周期锁直到范围 I/O 完成。这是单 SMS 写者协调，不是跨进程事务；不宣称修复所有历史 executable 引用竞态，也不保护外部 bucket 内容修改。

## MCP

既有 `core` server 通过 [FilesBuiltinDomain](../src/spearlet/mcp/builtin/files.rs) 暴露 `files.list`、`files.stat`、`files.read`。工具要求 runtime 可信 Task 身份，拒绝包括 `task_id`、`object_key` 在内的未知参数。

`files.read` 接受 `path`、可选 `offset`（默认 0）、`length`（默认 4096，最大 8192）。返回 `path`、`encoding`、`content`、`bytes_read`、`next_offset`、`eof`、`size`。有效 UTF-8 原样返回；二进制或切断 UTF-8 字符的范围自动使用 base64。偏移始终按原始字节计数，不提供 PDF/音频文本提取或有损解码。

通用工具输出限制器不会静默截断文件 JSON。响应超限时明确报错，提示缩小分页或读取长度。文件内容是不可信数据；MCP 读取可能将其发送给 Task 配置的模型服务商。

## Wasm ABI

MCP 与[文件 hostcall](../src/spearlet/execution/host_api/files.rs) 共用 [TaskFilesClient](../src/spearlet/task_files.rs)。`spear` imports 在 Wasmi、WasmEdge 中标为 `BothRequired`，使用同一[共享 ABI](../src/spearlet/execution/runtime/wasm/shared_file_abi.rs)。

```text
fs_list(after_ptr:i32, after_len:i32, limit:i32, out:i32, out_len_ptr:i32) -> i32
fs_stat(path_ptr:i32, path_len:i32, out:i32, out_len_ptr:i32) -> i32
fs_open(path_ptr:i32, path_len:i32, flags:i32) -> i32
fs_read(fd:i32, out:i32, length:i32) -> i32
fs_pread(fd:i32, out:i32, length:i32, offset:i64) -> i32
fs_seek(fd:i32, offset:i64, whence:i32) -> i64
fs_close(fd:i32) -> i32
```

list/stat 返回不带 NUL 的 JSON 字节。长度指针输入为小端 u32 容量，输出为所需/实际长度；容量不足返回 `-ENOSPC`，不截断 JSON。路径使用 UTF-8 指针/长度。open 仅接受 flags=0，非零返回 `-EROFS`。read 返回字节数、EOF=0 或负 errno。seek 接受 SET=0、CUR=1、END=2，返回非负偏移或负 errno，允许定位到 EOF 之后。

read 仅在 guest 复制成功后推进游标，pread 永不推进。每个 FD 串行操作，I/O 期间不持全局 FD 表锁。FD 复用既有 execution 归属、清理与取消机制。每个 host execution scope 最多 128 个文件 FD，每次读取最多 65536 字节。远程调用具有 10 秒超时并响应 execution 取消。这是阻塞式只读 Spear I/O，不是 libc/WASI FD 互通或非阻塞 epoll 就绪接口。

底层绑定位于 [C 头文件](../sdk/c/include/spear.h) 与 [Rust sys crate](../sdk/rust/crates/spear-wasm-sys/src/lib.rs)。首版不包含安全的 `std::io::Read/Seek` Rust wrapper。

## 存储与部署

`BlobStore::get_blob_range` 使用本地 seek/read 或原生 RustFS/S3 Range 请求。范围响应有界，小范围读取不会下载整个 Object。不引入 guest 存储凭据、签名 URL、预下载缓存或远程 FD registry。

本功能不是完整租户隔离。SMS RPC 与原始 Object API 仍为可信基础设施/管理员接口，`task_id` 不是身份认证。部署不可信工作负载时必须限制网络可达性并认证这些服务。WASI preopen、原生 process 文件、外部 MCP、网络工具是独立访问路径，不受该目录限制，不能通过它们暴露 Object 存储目录或 bucket 凭据。

## 范围与验证

已实现：Project 配置/UI、直属 Task 共享读取、实时授权、删除 consumers、MCP、双引擎 ABI 适配、C/Rust 底层绑定、存储原生范围读取。测试位于 [SMS 测试](../src/sms/project_files_test.rs)、[RustFS 范围测试](../src/sms/blob_store_rustfs/range_tests.rs)、[Wasm 契约](../src/spearlet/execution/runtime/wasm/backends/tests_hostcall_contracts/project_files.rs)、[UI 测试](../web-admin/src/features/projects/ProjectFilesPanel.test.tsx)。

验证必须区分默认 Wasmi 执行、可选 WasmEdge 执行、RustFS 适配器测试与真实存储/部署验收。单测不认证网络隔离、多进程写入安全、负载下分配上限或每一个部分写入故障点。

本轮实现验证了 22 项 Project/存储/Wasmi 单测、5 项管理 HTTP 契约、2 项 WasmEdge/注册一致性测试、36 项前端测试。前端构建/类型检查、定向 lint、Rust 测试编译和 Rust sys crate 的 `wasm32-wasip1` 检查通过。隔离浏览器验证了上传文件选择、授权、撤权及明暗主题显示。真实 Wasmi 测试发现可信 Task 身份未传入，其 Host 初始化现已与 WasmEdge 使用同一 Task-policy 绑定方式。

RustFS 测试使用已有内存存储 client，不是真实 S3 服务。未采集覆盖率百分比或 allocator 测量。独立 C 头文件验证受本地 WASI 编译器/sysroot 环境阻塞；底层 import 签名已通过真实 VM 测试。

暂缓：写入、创建、append、Workspace、嵌套目录、安全 Rust 文件 wrapper、execute grants、AI/backend/MCP grants、权限继承、多写者事务、完整 sandbox/IAM。完整 Project P2/P4 未标为完成。
