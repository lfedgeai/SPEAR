# ProjectFS 分布式写入改造方案：RocksDB

状态：持久控制、Web Admin 直传与共享 Spearlet runtime 已接线。旧 SMS 字节写传输及缓冲已删除。配置/布局清理、职责分层及 B7 本地验收已完成。第 15—24 节保留各阶段结果；最终布局细节见第 25 节，当前验证边界见第 46 节。

[English](project-filesystem-distributed-write-en.md) | [当前设计](project-filesystem-design-zh.md) | [当前接口](project-filesystem-api-zh.md)

## 1. 决策摘要

- **Spearlet 持有受限写 buffer，并直接上传到共享 S3/RustFS；SMS 只授权、协调元数据和确认提交。**
- **RocksDB 仍由单个 SMS 进程独占。** 使用当前同步 `WriteBatch`，本阶段不引入 TransactionDB、新数据库、分布式锁或 Raft。
- 正确性来自：所有 ProjectFS 元数据写者共用细粒度协调器，在同一组守卫保护下完成重新校验和原子发布。进程内守卫不是跨 SMS 的 CAS。
- 同一文件按内容版本冲突；同名创建按目录项冲突；目录结构变化按相关祖先和子树协调。不以 Project 互斥锁串行化正常读写。
- 不兼容旧写 RPC、旧元数据布局和旧配置。统一切换客户端和 SMS，不维持双写、旧写 buffer 通道或在线迁移。
- 内容直传使用一个生产协议；多机部署要求共享对象存储。LocalFS 仅保留在存储单元测试中，不作为分布式部署的透明回退。

**不承诺：** 多 SMS 元数据高可用、同一文件自动合并、POSIX append、无限文件大小、磁盘 spill、崩溃恢复未上传的 buffer。SMS 不可用时不能新开会话或提交；已获授权的上传可能完成，但不能被当作文件保存成功。

## 2. 改造前边界

| 当前实现 | 本次调整 |
| --- | --- |
| [task_files.rs](../src/spearlet/task_files.rs) 每次 write 将字节交给 SMS | RPC 客户端只承担控制协议；字节留在 Spearlet |
| [io.rs](../src/sms/project_fs/reads.rs) 在 open/read/write 中获取 Project 互斥锁，部分内容读取期间仍持锁 | 网络和内容 I/O 移出元数据临界区 |
| [commit.rs](../src/sms/project_fs/reads.rs) 以整个节点 revision 判定冲突 | 内容提交只比较 content_revision，并保留最新名称与父目录 |
| [publication.rs](../src/sms/project_fs/repository/publication.rs) 的 save 通用重写节点、目录项、引用和计数 | 按领域操作生成最小 WriteBatch；覆盖文件不更新目录项或节点计数 |
| [repository.rs](../src/sms/project_fs/repository.rs) 的 uncertain 互斥量跨越批写 | 健康状态使用可并行准入；只有恢复未知结果时设置排他屏障 |
| [handles.rs](../src/sms/project_fs/handles.rs) 与 [lifecycle.rs](../src/sms/project_fs/maintenance.rs) 依赖 SMS 内存句柄保护上传 | 写会话持久化；读句柄继续驻留 SMS；GC 使用持久化上传保护 |
| [MCP files](../src/spearlet/mcp/builtin/files.rs) 每次工具调用新建客户端 | buffer 属于 Spearlet 共享服务，不能属于临时客户端 |
| [Task 删除](../src/sms/tasks/lifecycle/request.rs) 与 ProjectFS 都可能持 membership 读锁 | membership 只能防 Project 删除；另加 Task 级授权守卫，协调 Task 删除与提交 |

[RocksDB 实现](../src/storage/kv/rocksdb.rs) 已使用 `WriteOptions::set_sync(true)` 原子批写，适合作为持久化基础；但无条件 WriteBatch 本身不保护“先读后写”的业务前提。

## 3. 目标架构

```text
MCP / Wasm                         Web Admin
    |                                  |
Spearlet ProjectFilesRuntime       browser upload coordinator
    | local buffer                     | File / Blob
    +------------ direct PUT ----------+------> S3 / RustFS
    |                                  |
    +------------ control API ---------+
                       |
                SMS ProjectFsService
         authorization / sessions / publication / GC
                       |
          MetadataRepository + MutationCoordinator
                       |
              shared business RocksDB
```

读路径本阶段继续使用 SMS 范围读取与固定版本读句柄，不同时建设分布式直读协议。append 初始化通过受保护的基准版本读取，之后在 Spearlet 本地追加完整逻辑文件。

对象存储的管理凭据只留在 SMS。Spearlet 和浏览器仅拿到单对象、短期、受限的上传能力；guest 和模型不能选择存储键、Task 身份或上传地址。

## 4. 数据模型与并发语义

保留稳定节点 ID、父目录 ID 和逐名称目录索引，不存储整棵树或完整路径。示意 key：

```text
project:fs:v2:node:<project>:<node>
project:fs:v2:child:<project>:<parent>:<name>
project:fs:v2:content_ref:<project>:<content>
project:fs:v2:stats:<project>
project:fs:v2:policy:<project>
project:fs:v2:write:<project>:<write_id>
project:fs:v2:write_expiry:<expiry>:<project>:<write_id>
project:fs:v2:write_owner:<project>:<owner>:<write_id>
project:fs:v2:content_state:<project>:<content>
project:fs:v2:content_pin:<project>:<content>:<write_id>
```

索引与权威记录同批更新；owner 索引支持 AbortOwner，expiry 索引支持有界清理，不扫描全部会话。content_pin 反向索引支持按内容查询上传与 append 保护，不在 GC 中扫描全部写会话；续期/终结与相关 Content 守卫协调。新增索引仅服务上述实际查询。

| 记录 | 主要字段与约束 |
| --- | --- |
| Node | id、parent_id、name、kind、revision；文件另有 content_revision、content_id、size、content_type |
| Policy | agent_writable、write_epoch；策略变化递增 epoch，重新授权不恢复旧 Task 会话；管理员不受 Agent 只读策略限制 |
| WriteSession | write_id、project、可信 principal/owner、模式、目标身份、base_content_revision、基准内容引用、write_epoch、状态、期限、冻结后的 size/checksum、提交结果 |
| ContentState | 内容身份及 ACTIVE/DELETING；上传会话保护、append 基准保护由持久化会话表达，当前引用由 content_ref 表达 |

`write_id` 同时是幂等提交 ID，不额外创建另一套 commit ID。内容 ID 从该会话唯一派生，不跨会话复用。create 预分配新节点 ID，绑定稳定的 parent_id 和 name，直到 commit 才占用名称。

`revision` 保留为节点修改序号；`content_revision` 仅随内容发布递增。内容提交重新读取最新 Node，只修改内容字段和节点修改序号，不把 open 时保存的旧 Node 整体写回。

| 竞争 | 结果 |
| --- | --- |
| 两个节点替换不同文件 | 上传与发布独立；不因 Project 相同互斥 |
| 同一内容版本的两次 replace/append | 恰好一个成功，另一个 `ABORTED`；不自动合并或重放 append |
| 写内容与文件改名 | 可先后成功；写会话绑定文件 ID，改名不改变内容版本 |
| 文件删除后原路径重建 | 旧会话失败；新节点身份不能被旧会话采用 |
| 同目录不同名创建 | 名称检查独立；严格节点配额仍共享一个短计数临界区 |
| 同名创建 | 只有一个占用目录项，其他返回 `ALREADY_EXISTS` |
| create 期间父目录移动 | 跟随稳定父目录 ID；commit 重新校验当前深度和路径限制 |
| create 期间父目录删除/重建 | 拒绝旧会话，不按同名路径寻找新父目录 |

write 成功仅表示本地接收字节；显式 close 才上传并发布。撤权后本地 write 可能仍成功，但最终 commit 必须失败。读句柄保持打开时的内容版本；文件删除后拒绝新的 read 调用，同路径重建不恢复旧句柄。

## 5. 控制协议与直传

保留应用侧 open/write/close 的概念，但重写 [ProjectFS RPC](../proto/sms/project_fs.proto) 的写协议：

| 操作 | 行为 |
| --- | --- |
| BeginWrite | 客户端生成唯一 write_id；SMS 绑定可信 owner、目标和基准版本，持久化 OPEN 会话后返回 |
| PrepareUpload | close 冻结 buffer 后提交长度和 SHA-256；SMS 持久化 PREPARED 会话及内容保护，再签发上传票据 |
| RenewWrite | 有界续期，重新校验权限、epoch 和会话状态；同一冻结内容可续签票据，不改变内容身份 |
| CommitWrite | 验证上传，再在短临界区重新授权、校验版本并发布 |
| GetWriteStatus | 查询 OPEN/PREPARED/COMMITTED/终态；未知或已清理结果不能当作失败或重新提交成功 |
| AbortWrite / AbortOwner | 取消未提交会话；已提交结果不撤销；Task 删除后仍允许原 owner 清理 |

同一 write_id 的 BeginWrite 重试必须匹配原始身份和参数；PrepareUpload 重试必须匹配原 size/checksum。客户端丢失响应时查询/重试原 ID，不能重新打开后重放 append。未知 ID 的 CommitWrite 不创建会话。

```text
OPEN --PrepareUpload--> PREPARED --CommitWrite--> COMMITTED
  |                         |
  +----> ABORTED / EXPIRED <-+
                            +----> CONFLICT
```

上传中和“结果未知”是客户端状态，不是“已提交”的替代品。PREPARED 仅表示内容规格已冻结，不证明对象存在。COMMITTED 保存该次发布结果，不依赖 Node.last_commit_id；即使文件之后被覆盖或删除，保留期内仍可核对原提交。

### 5.1 上传不可变性

生产协议选用 **带签名 `If-None-Match: *` 的单对象 PUT**，并绑定后端实际校验的 SHA-256、内容类型及有效期。支持时一并签名 Content-Length；不支持对长度做上传前约束时，也必须在发布前通过 HEAD 精确验证，不能宣称严格的未提交存储配额。

- 对象已存在时 PUT 不覆盖。上传回包丢失后，通过 SMS 校验现存对象；同内容视为上传已完成，异内容拒绝。
- checksum 必须是存储后端验证字节后返回的结果，不能拿用户自填 metadata 或 ETag 冒充 SHA-256。
- 元数据只引用会话预定的内容 ID，CommitWrite 不接受任意对象键。
- OpenDAL 0.55 的预签名写选项不能注入冻结内容的 SHA-256，因此新增窄的 [S3UploadStore](../src/storage/content/upload.rs)，复用已有 AWS SDK，仅负责签名和 HEAD 验证；读/删仍由 OpenDAL 处理。库与 RustFS 的实际能力必须在 P0 实测。不满足条件写/checksum 时明确报不支持，不能回退到普通可覆盖 PUT。
- 直传 URL 只送可信宿主或管理员浏览器，按 bearer credential 处理；日志隐藏签名，禁止任意重定向。允许的 endpoint 来自部署配置。

不增加 multipart、内容去重或版本化 bucket 的第二套生产协议。当前单文件上限适合单 PUT；以后确有大文件需求再单独设计。

### 5.2 提交顺序

1. 查询会话；已 COMMITTED 时按 owner 返回保存结果，不再上传或校验当前文件版本。
2. 在元数据临界区之外验证对象存在、长度、真实 checksum 和条件写能力。
3. 获取第 6 节规定的守卫，重新读取会话、授权、节点/父目录、内容保护状态及配额。前一步网络等待期间发生的 abort/撤权/GC 必须在这里被发现。
4. 使用同一同步 WriteBatch 更新 Node、必要的目录项/计数、内容引用、会话 COMMITTED 和提交结果，并移除失效的保护/索引。
5. 确认同步完成后返回成功；失败或回包丢失查询同一 write_id。对象上传与 RocksDB 不是跨存储事务，允许留下孤立对象，不允许发布不完整对象。

## 6. 细粒度协调

新增 ProjectFS 私有 `MutationCoordinator`，只存有界存活期的 keyed 守卫。禁止原始 KV 写入口绕过它。不用一把 Project Mutex，也不为每个目录创建独占“写目录锁”来处理所有子文件。

| 资源 | 协调范围 |
| --- | --- |
| Project membership | 沿用现有共享读守卫保护短元数据操作；Project 删除持写守卫。上传不持有 |
| Task access | Task 领域提供按 task_id 的读租约；标记 Deleting、物理删除等失效操作持同一写守卫 |
| Policy(project) | 正常提交持共享守卫；策略变更独占并持久化递增 epoch |
| Session(write_id) | commit、abort、续期、过期互斥；HEAD/PUT 不持有 |
| Directory(node_id) | 命名空间操作对祖先链持共享守卫；移动/删除目录对该目录持独占守卫 |
| Name(parent_id, name) | 创建、改名、删除相同目录项互斥；不同名称独立 |
| Node(node_id) | 短期保护读改写；同文件改名与内容提交顺序执行但不制造内容版本冲突 |
| NodeQuota(project) | 仅实际创建/删除更新计数；覆盖、append、rename 不获取 |
| Content(content_id) | 保护当前引用、会话 pin、读 pin 与 GC claim；不跨远端 I/O |

**文件系统目标锁顺序：** membership -> Task access -> publication admission -> policy -> session -> directory IDs -> name tuples -> node IDs -> quota -> content IDs。同类资源排序、去重，独占需求覆盖共享需求；不在持锁状态升级读锁。Task 生命周期保留 membership -> registry -> Task access；文件系统授权直接读取权威 TaskRepository，不获取 registry，因此不形成反向依赖。Task 模块不能依赖 ProjectFS。

路径操作先乐观收集锁集合，再按序获取并重新解析、验证。若祖先或目标变化导致锁集合不足，释放后有界重试，不在原集合上追加可能逆序的锁。所有正确性检查以持锁后的读取为准。

### 6.1 目录移动与空目录删除

- create/remove/rename 等命名空间变更对全部祖先持共享 Directory 守卫。同一父目录下不同文件不会互斥。
- rmdir 对目标目录持独占守卫，之后重新检查子项为空；因此不能与对子目录树的新建交错产生悬空父节点。
- 移动目录对源目录持独占守卫，对旧、新祖先链持共享守卫，保护源/目标名称，重新验证无环。
- 在源子树稳定期间，只分页遍历该子树检查新深度和路径长度。不再扫描整个 Project，也不维护需要频繁更新的 subtree_height。
- 两个交叉移动必须使用相同的全序加锁并重新校验；不能仅靠各自 open 时的祖先快照。
- 已打开文件的纯内容 commit 不依赖路径，不获取整条 Directory 祖先链。目录移动不会阻塞它；响应以稳定节点 ID 和内容版本为权威，不保证返回路径永远最新。

stat/open/list 也走受保护的解析。list 保持“有界分页、非跨页快照”语义：对候选项获取名称/节点守卫后复核；并发移除的候选可以跳过，不能把未加锁读到的中间组合误报为数据损坏。读 pin 在受保护的打开步骤内登记，之后释放元数据锁再读对象。

### 6.2 必要协调而非隐式全局串行

严格 `max_nodes` 会使创建/删除竞争 Project 计数，这是明确的配额成本；本阶段不引入分片配额或租约配额。策略撤销、Project 删除、故障恢复也有排他边界，但它们不能扩散到正常上传和不同文件覆盖。

沿用全局 membership 读锁不会使正常文件操作互斥，但项目管理的写锁仍可能短暂影响其他项目。这是既有生命周期边界，本次不重构整个 Project 管理系统，也不宣称所有元数据路径均可横向扩展。

## 7. 持久化与结果未知

拆除 repo.uncertain 在健康批写上的全局互斥，替换为 ProjectFS publication barrier：

1. 正常访问持共享 admission guard，按资源锁并行执行；同步 WAL 保证成功批次的持久化。
2. 原生批写由受跟踪的后台任务拥有资源守卫和 admission guard。RPC 取消不能让尚未结束的 spawn_blocking 写入失去保护。
3. 未知写入错误或意外任务失败标记 recovery-required；后续访问停止或等待，不从可能未确认的元数据释放内容保护。无关在途成功写入不能清除此标记。
4. 恢复先排空在途 publication，独占 admission barrier 执行 sync，再核对会话记录；只有成功后恢复服务。等待恢复不得持有领域资源锁，禁止读锁升级死锁。
5. 故障持续时返回 UNAVAILABLE，停止 GC。关闭 SMS 时有界排空提交；无法排空时依赖 RocksDB 恢复和下次启动核对，不能报告未确认提交成功。

未知结果后的核对读取 WriteSession 的持久化结果，不以对象存在或“当前版本似乎一致”猜测成功。保留期限外返回结果未知，不重放。此屏障仅封装 ProjectFS 发布，不借机重写其他领域的 KV 架构。

## 8. GC、权限与重启

### 8.1 内容回收协议

- 准备上传前先持久化会话和内容 ACTIVE 状态；上传中的内容从一开始就受保护。
- begin append 同批登记基准内容 pin；读句柄的内存 pin 保留到进行中的读取结束。
- 内容回收先在 Content 守卫下确认：无当前引用、无上传/append 持久化 pin、无读 pin，再同步标记 DELETING。过期会话必须先原子终结并移除 pin，不能仅按时间忽略现存 pin。
- 标记完成后释放锁，执行远端 DELETE，最后确认清理。DELETING 内容禁止新增 pin 或发布引用；commit 与 GC claim 必须使用同一 Content 守卫。
- crash 后继续处理 DELETING；metadata 读取或 sync 失败时停止相应 GC，不能按“查不到引用”删除。
- 不仅按对象年龄回收。定期对独立 prefix 做有界 inventory，处理无记录的孤立对象；每个候选仍做权威保护检查。

票据过期不证明已经开始的 PUT 结束。abort/过期后的晚到上传永远不能发布；通过后续 inventory 再次删除。内容 ID 不复用，已终结会话不能复活。不要仅因一次 DELETE 成功就假设晚到对象不可能出现。

### 8.2 授权与生命周期

- Task 身份由服务间认证及可信执行上下文绑定；guest 提供 task_id 不构成授权。
- Task access 守卫在提交前读取真实 Task 状态并保持至发布结束。当前 membership 共享锁不能替代这个守卫。
- 策略撤销独占 Policy 守卫，持久化 epoch。Task 提交与撤销的先后由此线性化；重新允许写入不会恢复旧 epoch 会话。管理员仍通过管理员认证，不因 Agent 只读设置失去写权限。
- Project 删除在既有 membership 写锁下拒绝非空 FS、活动读句柄或活动写会话。过期会话通过正常终结流程处理，不能在删除检查中静默忽略保护。
- 清理/历史提交查询使用已保存 owner 校验，不能因 Task 已删除就迫使客户端把已成功提交当作失败；不重新授予文件访问能力。

### 8.3 重启语义

SMS 启动先恢复 RocksDB 并验证布局、节点/索引和会话/内容保护，再启动 GC。PREPARED 会话在期限内可由仍存活的原 Spearlet 查询并继续 commit；SMS 不自动发布上传对象。读句柄不恢复，客户端重新打开。

Spearlet 崩溃会丢失本地 buffer；上传已完成也不由后台自动 commit。会话到期回收。持久化期限使用 SMS 时间与明确上限，进程内 idle 计时使用单调时钟；需要正常时钟同步，但时间判断不替代状态和引用校验。

## 9. 模块组织与接口接线

建议延续现有目录，不建立第二套业务框架；下列新文件名仅表示职责拆分。

| 模块 | 改造 |
| --- | --- |
| `src/spearlet/task_files/` | 将现有单文件转为 facade、runtime、write_session、buffer、upload；facade 克隆共享运行时 Arc |
| Spearlet composition root | 注入唯一 ProjectFilesRuntime，统一进程总 buffer 配额；按 execution owner 管理句柄和清理 |
| `src/sms/project_fs/service.rs` | 领域用例编排；不嵌入 S3 签名细节或客户端 buffer |
| `src/sms/project_fs/sessions.rs` | 持久化会话状态转换、续期、幂等结果 |
| `src/sms/project_fs/coordination.rs` | 资源守卫及锁集合；不负责内容上传 |
| `src/sms/project_fs/repository/` | create_entry、commit_content、move_entry、remove_entry、session_transition；内部 apply 不向传输层开放 |
| `src/sms/project_fs/publication.rs` | 同步发布、取消保护与未知结果恢复 |
| `src/sms/project_fs/content.rs` | 领域内容引用、上传票据与 GC claim；复用共享 OpenDAL 能力 |
| `src/sms/task_repository/` | 暴露窄的 Task access lease，隔离生命周期使用的快照修改，不引用文件系统实现 |
| `proto/sms/project_fs.proto` | 新写控制协议；读协议独立，去掉 byte Write RPC 和 SMS 写句柄 Close |
| `web-admin/src/api/project-fs-transfer.ts` | 直接上传、状态查询、取消及同 ID 重试；UI 只在 commit 成功后显示保存成功 |

MCP 与 Wasm 共用 runtime 中的写会话，不各自保留完整 buffer。现有 MCP 每次新建客户端的代码必须改为注入共享服务，否则会丢句柄、重复创建预算。Wasm FD 只保存本地句柄引用和游标，不重复保存内容。

浏览器使用同一 Begin/Prepare/Commit 协议和受限上传票据，配置精确的 CORS origins/headers。只签名浏览器确实能够发送的头；后端校验长度。管理 HTTP 不再保留字节代理写接口。浏览器 append 同样下载固定基准并计入完整文件限额。

SDK 更新 expected_revision 为明确的 expected_content_revision 语义；不为旧参数保留隐式兼容。执行正常结束、trap、FD 自动回收只触发本地释放和尽力 AbortOwner，不调用有发布副作用的 close。

## 10. 配置与运维

| 范围 | 建议默认与约束 |
| --- | --- |
| 单个完整文件 buffer | 16 MiB；append 原内容计入；超限整次 write 失败 |
| 每个 Spearlet 总 buffer | 128 MiB，统一 runtime 原子预留；不是集群总配额，也不是精确 RSS |
| 每个 Spearlet 活动句柄 | 256；独立于 SMS 的活动会话及保留结果上限 |
| SMS 写会话配额 | 明确全局及 per-owner 上限；begin 时预留终态记录容量，保留记录单独计数，有界拒绝不能驱逐未过期幂等结果 |
| 会话 idle / 最大寿命 | 建议 300 秒 / 3600 秒；host 续期，不能无限占用 |
| 上传票据有效期 / 客户端上传超时 | 建议 120 秒 / 120 秒；票据到期不超过会话期限 |
| 结果保留 | 建议 3600 秒；返回明确截止时间，文档化超过期限后的未知结果 |
| 元数据限制 | 保留 4096 节点、16 层、4096 路径字节及现有合法名称规则 |
| 对象存储 | 独立 bucket/prefix、条件 PUT 与真实 checksum、SMS 和 Spearlet/浏览器均可达的 endpoint |

不新增静默磁盘 spill 或每节点完整 metadata 缓存。对未知结果、版本冲突、quota 拒绝、锁等待、上传耗时、commit 耗时、GC backlog、会话过期分别记录指标；不得把 write_id 等高基数字段直接作为指标标签。

RocksDB 路径与对象前缀需要匹配的备份/恢复策略；不允许从旧 metadata 备份直接对更新的对象前缀启动破坏性 GC。恢复后先核对，内容回收延迟覆盖备份窗口或配套保存对象版本/备份。单 SMS 故障恢复属于运维恢复，不宣称自动高可用。

## 11. 分阶段实施

| 阶段 | 交付 | 退出条件 |
| --- | --- | --- |
| P0：存储能力与契约 | 冻结语义和错误码，真实 RustFS 条件上传/checksum/CORS 验证，定义新布局 | 覆盖式 PUT 被拒绝，上传回包丢失可核对；不满足能力就停止直传上线 |
| P1：元数据协调 | 专用领域 publication、锁顺序、Task access lease、健康并行 admission | 不同文件独立提交；同版本只能一个成功；目录竞态与故障屏障测试通过 |
| P2：会话与 GC | 新协议、持久化结果、epoch、expiry/owner 索引、GC claim 与重启恢复 | abort/commit/GC/撤权交错不误发布或误删；SMS 重启能查询原结果 |
| P3：Spearlet 本地写 | runtime 注入、预算、冻结、直传、续期，MCP/Wasm 共用 | 两个真实 Spearlet 能直传；SMS 不接收写文件字节；执行清理不提交 |
| P4：所有入口切换 | 管理 UI 直传、新 SDK 参数、部署及配置，移除旧写 RPC | UI/MCP/双 Wasm 引擎/SDK 覆盖同一语义，无回退旧写路径 |
| P5：验收与发布 | 故障注入、压力与恢复验证、双语最终 API/运维文档 | 下节全部必测项有证据，确认停机切换与旧数据保存方案 |

依赖顺序 P0 -> P1 -> P2 -> P3 -> P4 -> P5。每阶段随代码增加测试和双语注释，不等最后补测；中间阶段可以在开发分支验证，但不能把不完整协议作为生产能力发布。已有测试按新契约更新且保留原验证目标，不能通过禁用测试或削弱断言推进改造。

## 12. 验收矩阵

| 类别 | 必测场景 |
| --- | --- |
| 并行性 | 暂停 A 上传，B 同 Project 文件完成 close；暂停 A 元数据提交，B 不同文件也能进入并完成独立 publication |
| 冲突 | 同版本 replace/append 只有一个成功；不重复追加；同名 create 只有一个成功 |
| 身份 | 改名不导致内容冲突；delete + recreate 不接收旧写；父目录移动/删除后的 create 行为 |
| 目录 | rmdir/create、交叉移动、移动子树时创建后代、深度/路径长度、同目录不同名、无死锁 |
| 上传 | 错误 checksum/size、覆盖 PUT、URL 过期、回包丢失、跨 owner、任意 key、endpoint/CORS |
| 权限 | 撤权后重授不恢复旧会话；Task Deleting 与 commit 竞争；Project 删除与 begin 竞争 |
| 资源 | 单文件及总预算边界、并发预留、append 基准、冻结不复制、MCP 跨调用共享、Wasm FD 不重复 buffer |
| 幂等 | Begin/Prepare 参数变化被拒绝；commit 回包丢失；后续覆盖/删除仍可查询历史提交；过期结果不重放 |
| GC | 上传中保护、读旧版本 pin、abort/expiry/late PUT、GC claim 与 commit、DELETING 重启、metadata 错误停清理 |
| 持久化 | 真 RocksDB 未析构退出，KV ACK 丢失，sync 失败，请求取消时 native IO 持锁，SMS 重启恢复会话结果 |
| 接线 | 两个独立 Spearlet 进程、真实 RustFS、浏览器上传、MCP、Wasmi/WasmEdge、C/Rust SDK、执行退出只 abort |

并发测试使用 barrier/通知点控制交错，不用 sleep 碰运气。Memory fake 测规则，真实 RocksDB 测持久化，真实 RustFS 测存储能力；不相互替代。记录不同文件与同文件负载下的吞吐、p95 commit、锁等待及内存，不在测量前承诺某个 QPS。

第 12 节是完整验收目标，不代表当前全部执行；实施进度与实际测试范围另行记录。

## 13. 非兼容切换

1. 停止旧写入口，排空或明确 abort 旧句柄；备份共享 RocksDB 和旧 ProjectFS 对象前缀。
2. 使用新的 ProjectFS layout 标记及独立新对象前缀初始化；不自动清空共享 RocksDB，也不改动 Task/Objects 等其他领域数据。
3. SMS、Spearlet、管理端、SDK 一起升级；旧配置和协议明确拒绝，不隐式降级。
4. 旧数据需要保留时，另做离线导出/导入并校验，不在运行时兼容；不需要时也由管理员显式确认清理，不自动删除。
5. 回退使用对应版本和配套备份；不能让旧二进制打开新 layout。新写入数据不会因代码回退自动转换。

## 14. 实施前的边界

RocksDB 路线已确定；默认采用共享 RustFS/S3、保留严格节点配额、保留全文件 buffer 上限。这些是本方案的设计选择，不代表已完成配置变更。

唯一必须先用实际环境证明的技术前提是：目标存储、签名库和浏览器能共同满足条件 PUT、真实 checksum 和 CORS。其余优化，例如直读、大文件分块、分片配额、多 SMS，只在出现明确需求后另行设计，不预埋第二套框架。

## 15. P0 实施记录

- 已增加 [S3UploadStore 与票据类型](../src/storage/content/upload.rs)，复用 `sms-rustfs` 的既有 AWS SDK，不新增依赖或修改锁文件。
- 票据绑定 Project/content UUID、`If-None-Match: *`、SHA-256、类型及 1-120 秒有效期。浏览器不设置 Content-Length，HEAD 精确验证冻结长度；Debug 不输出 bearer URL。
- [单元测试](../src/storage/content/upload_tests.rs)覆盖参数边界、真实 SDK 签名、长度/类型/校验值不匹配、缺少 checksum、元数据容量不随文件大小变化。
- [真实 RustFS 验收](../tests/project_fs_upload_integration.rs)使用独立容器与测试 bucket，不使用生产凭证；验证重复 PUT 412、错误 checksum 400、并发创建单一胜者、完整二进制内容、HEAD 重试核对与 CORS 预检。
- 验收镜像为 `rustfs/rustfs:latest`，本次本地指纹 `sha256:76e467ade73b068c8ff814d870c37e6e4d704c95f9b40e7edca4d0ef06d458c1`；部署采用其他镜像时必须重复能力测试。HTTP 预检不等同于最终管理 UI 的浏览器验收。
- 已通过 6 项单元测试和 1 项真实存储集成测试；未测全仓覆盖率。这是 P0 的存储能力证据，不是分布式文件系统上线证明。

可复现命令：

```bash
bash scripts/cargo.sh test --locked --features sms-rustfs --lib storage::content::upload:: -- --nocapture
bash scripts/cargo.sh test --locked --features sms-rustfs --test project_fs_upload_integration -- --include-ignored --nocapture
```

运行入口尚未使用该适配器，也尚未改动 RocksDB layout、旧 RPC 或清理旧数据。必须先落地持久化会话、细粒度发布和 GC 保护，再启用票据签发。

## 16. P1 发布基础记录

- [PublicationBarrier](../src/sms/project_fs/repository/barrier.rs)取代健康读写上的全局 `uncertain` 互斥。健康调用持共享准入，Unknown 或未确认 attempt 标记恢复；恢复等待在途准入退出，再排他 sync。
- 无关提交成功只确认自己的 attempt，不清除全局未知状态。同步失败继续阻断读写；现有后台 publication 仍携带 membership 与 Project 守卫，取消 RPC 不提前释放。
- [最小元数据批写](../src/sms/project_fs/repository/publication.rs)：创建才更新节点计数；替换只写 Node 与变化的内容引用；改名只写 Node 与变化的名称索引。
- [新增确定性测试](../src/sms/project_fs/repository/tests/publication_tests.rs)验证跨 Project 并行、等待在途提交的恢复、成功不能覆盖失败标记、明确拒绝不污染准入、未确认 attempt 恢复、覆盖/改名的精确批次。
- 62 项 ProjectFS 回归已通过，包含 5 项新增用例，以及原有请求取消、GC、RocksDB 重开/进程退出和真实 RustFS 用例；既有测试未禁用或削弱。

复现：

```bash
bash scripts/cargo.sh test --locked --features sms-rustfs --lib sms::project_fs:: -- --include-ignored --nocapture
```

该阶段仅完成发布基础，当时仍保留原互斥锁与通用 save。第 19 节记录了后续替换。这些结果本身并不代表多 Spearlet 分布式写已经上线。

## 17. 内容身份实施记录

- 写句柄现在保存独立于节点 revision 的 `base_content_revision`。close 按稳定文件 ID 重新读取，只比较内容版本，并保留最新名称及父目录。
- 文件改名和祖先移动不再与 replace/append 冲突。同一内容基准的竞争写仍只允许一个成功，失败者包括重试均返回 `ABORTED`。
- 删除重建不会使旧写者重新绑定。丢失 ACK 后再改名，重试仍识别原提交，不重放 append。
- [内容身份测试](../src/sms/project_fs/content_version_tests.rs)、更新后的[快照及删除测试](../src/sms/project_fs/service_tests.rs)与[丢失 ACK 测试](../src/sms/project_fs/durability_tests.rs)保留已有隔离验证目标。
- 验证结果：67 项 ProjectFS 测试、6 项上传单测和 1 项真实 RustFS 上传测试通过。未测量全仓覆盖率百分比。

当前 Open RPC 的 `expected_revision` 仍表示打开时的节点版本前置条件。本批改变的是句柄发布基准，不是该公开参数；P4 将随新协议统一替换为明确的 `expected_content_revision`。buffer 仍在 SMS；后续锁替换见第 19 节。

## 18. Task Access Lease 实施记录

- [TaskAccess](../src/sms/task_repository/access.rs)按 Task ID 提供共享访问与排他快照修改。不同 Task 独立；守卫与等待者持有同一键控锁，释放时回收无人使用的条目，不替换活动锁。
- [TaskRepository](../src/sms/task_repository.rs)在快照更新及两种删除路径中获取排他访问。后台 worker 跨 KV IO 持有租约，持久删除还跨 sync 持有，即使调用者取消也不提前释放。
- ProjectFS 在 Task 授权前获取共享访问，持有至读取或元数据发布结束。发布将租约与 membership、Project 守卫一起转交现有后台批写。内容上传在获取租约前完成。
- 锁顺序为 membership、Task access、文件系统守卫、授权检查、发布。Task 生命周期保留原 registry 串行化；新增隔离按 Task 执行，不是全局 registry 读锁。
- [租约测试](../src/sms/task_repository/access_tests.rs)验证共享读取、同 Task 互斥、不同 Task 独立推进、取消等待者、条目回收及快照修改/删除阻塞。[发布测试](../src/sms/project_fs/repository/tests/publication_tests.rs)验证 close 取消后租约保留至提交、删除先行时拒绝发布，以及 mkdir/move/remove 与 Task 删除隔离。
- 验证结果：70 项 ProjectFS 测试、7 项 TaskRepository 测试、44 项 Task 生命周期/注册/查询测试、6 项上传单测及 1 项真实 RustFS 上传测试通过，共 128 项。未禁用测试，也未宣称测量了全仓覆盖率。

该阶段的下一步是领域提交与细粒度守卫，第 19 节记录其实施。持久化会话、策略 epoch、GC 状态及 Spearlet runtime 接线仍待完成。

## 19. P1 领域协调记录

- 当时的 MutationCoordinator（现为 [DomainLocks](../src/sms/project_fs/domain_locks.rs)）以按键的 Policy、Directory、Name、NodeQuota、Node 和 Content 资源替换原 Project Mutex。普通操作共享策略/祖先守卫；仅创建/删除竞争严格节点计数。持有者和等待者退出后自动回收锁条目，也覆盖部分加锁后的取消。
- [路径协调](../src/sms/project_fs/coordination.rs) 乐观发现资源集合，按统一全序加锁，再持锁重新解析。集合变化时释放全部守卫重试，最多八次，持续竞争时返回 `ABORTED`。乐观读取错误也在持锁后确认，不进行锁升级。
- 内容替换与文件改名共用节点守卫；同目录不同文件可以并行发布。目录移动/删除排他保护自身子树，目标祖先共享。移动校验仅分页遍历固定子树，不扫描 Project 内无关节点。
- `create_node`、`replace_content`、`move_node` 和 `remove` 替换通用 save。内容替换仅发布 Node 与新旧内容索引；移动仅发布 Node 与名称索引。后台批写在请求取消后仍持有 membership、Task 及全部领域守卫。
- 目录列表读取一个有界页时短暂固定所列目录子树，因此列出 `/` 会短暂保护整棵树；普通子节点写入不获取父目录排他守卫。
- GC 按内容 ID 排他协调发布与读句柄准入，不再在删除期间锁 Project。这仍是基于内存句柄的旧 GC 协议，并非持久化 `ACTIVE/DELETING` 状态。旧 read/append 网络 I/O 仍可能持有相关节点/内容守卫，该边界随持久化 pin 和 runtime 切换移除。
- 验证：80 项 ProjectFS 用例通过，其中十项为新增协调器/并发用例；另有三项继承 Task 租约用例、六项上传单测、一项真实 RustFS 上传用例通过，共 90 项。首轮发现 create 深度错误优先级变化，已恢复且未削弱原断言；新测试也修正为同时驱动两个排队 future。请求三个资源时，持有 16/128 个无关锁的两组守卫 Vec 容量均为四。

P1 完成时仍保留 SMS buffer、旧写 RPC 和 `indexed-v1`。第 20 节记录后续 P2 基础；生产上传票据仍未开放。

## 20. P2 会话与 GC 基础

- [内部控制入口](../src/sms/project_fs/writes/mod.rs)实现 begin、prepare、renew、status 和 abort，按可信 owner 匹配。`OPEN/PREPARED/ABORTED/EXPIRED` 记录跨重启保存。Begin 重试绑定原路径/模式/前置条件与稳定节点；Prepare 重试不能改变长度、SHA-256 或类型。这些入口尚未通过 RPC/HTTP 开放。
- [会话发布](../src/sms/project_fs/repository/sessions.rs)原子更新记录、活动 owner 索引、过期索引及上传/append pin。Begin 固定预分配内容 ID，append 同时固定打开时的内容。Prepare 只保存冻结规格，不保存文件字节或凭证，也不发布 Node。
- 策略变更将 `write_epoch` 与既有可写标志同批持久化。Task 在撤权再授权后不能用旧 epoch 续租或 prepare；管理员不受 Agent 只读策略限制。Task 删除后原 owner 仍可查询或取消。
- `WriteQuota` 仅串行化有界会话准入/遗忘，`Session(write_id)` 串行化该会话的状态转换。普通 prepare/renew/abort 共享 Policy，不持配额守卫。既有目录/名称/节点/内容协调保持不变。
- [维护](../src/sms/project_fs/writes/maintenance.rs)每轮最多处理 128 个过期候选。活动会话过期时原子写入 `EXPIRED` 并移除 pin，后续轮次遗忘已过保留期的终态记录。Owner 清理按活动索引有界分页。Project 删除拒绝活动持久化会话。
- [GC 认领](../src/sms/project_fs/repository/protections.rs)在 Content 守卫内检查当前引用、持久化 pin 及既有内存句柄，持久化 `DELETING` 后释放守卫，再执行远端 DELETE。新 pin 和发布拒绝 `DELETING`；重启或晚到 PUT 后由 inventory 再次删除。Tombstone 持久保存，ID 不复用；尚未实现 tombstone 压缩清理。
- [启动校验](../src/sms/project_fs/repository/session_validation.rs)检查权威记录和双向索引，包括 pin 目标必须 ACTIVE、DELETING 不得被引用。证据缺失或不一致时拒绝启动；KV 确认未知仍须经过已有 sync 屏障。
- 默认值：每 Project 活动加保留记录上限 `max_write_sessions=256`，`write_session_idle_secs=300`，`write_session_max_secs=3600`。终态保留暂用既有 `result_retention_secs=300`。保留结果占用容量，绝不提前淘汰。Begin 在准入守卫内分页计数，不预占名称或文件缓冲。

此阶段提交/结果及传输入口切换仍待完成，第 21 节记录后续提交实现。开发中的 `indexed-v1` 命名空间增加会话/epoch/保护键；未引入迁移、数据删除或兼容协议。

[测试](../src/sms/project_fs/repository/tests/session_tests.rs)覆盖冻结 prepare、改名后身份重试、撤权、Task 删除后的 owner 清理、append/上传 GC pin、晚到 PUT、过期/保留期、配额预留、拒绝/取消/未知提交、损坏索引及真实 RocksDB 重开后不自动发布。本轮 Docker daemon socket 不可用，RustFS 复验受阻，不使用前序 RustFS 结果证明当前版本。

## 21. 原子提交与历史结果

- [CommitWrite](../src/sms/project_fs/writes/commit.rs)执行 HEAD 时不持有 membership、Task 或领域守卫。之后重新获取完整发布资源集合，重读会话，检查授权、epoch、期限、稳定节点身份与基准内容版本。
- 节点/名称/计数/引用变更、`COMMITTED` 结果快照、保留期限及 pin/索引移除共用一个同步 WriteBatch。既有命名空间发布复用同一批次构造逻辑，不增加第二个元数据权威。
- 保存的 Node 与路径描述当次发布，不受后续覆盖、改名或删除影响。重试无需 HEAD 或当前文件检查即可返回历史结果。同基准竞争失败者及失效的创建目标进入持久 `CONFLICT`，释放 pin 且不会复活。
- [上传接线](../src/sms/project_fs/upload_backend.rs)根据 ProjectFS S3 命名空间与凭证 provider 构造 SDK 签名器。Prepare 先持久化冻结规格与保护，再签发条件 PUT；有效期最多 120 秒且不超过会话租期。本地存储或未启用 `sms-rustfs` 的构建直接拒绝，不中转字节。
- [测试](../src/sms/project_fs/repository/tests/session_commit_tests.rs)使用真实 HTTP SDK HEAD 请求、实际原子存储与确定性同步，覆盖删除后的历史结果、改名后的并发 append、父目录删除/文件重建、HEAD 期间取消/撤权、批次拒绝/丢 ACK/取消、对象不匹配及 RocksDB 重开。

此阶段新 RPC 与 Spearlet/浏览器切换仍待完成，第 22 节记录后续控制与浏览器工作。

## 22. 公开控制与浏览器直传

- [可信 RPC 控制](../src/sms/project_fs/rpc_writes.rs)开放 BeginWrite、PrepareUpload、RenewWrite、CommitWrite、GetWriteStatus、AbortWrite、AbortWriteOwner 和 ReadWriteBase。Task 删除后的查询/清理仍需匹配已保存的 Task/owner 身份，仅凭 project ID 不能授权访问。
- [HTTP 控制](../src/sms/web_admin/project_fs_writes.rs)在 `/fs/writes` 下只接收有界元数据。JSON 拒绝未知字段，SHA-256 必须恰好 32 字节，Prepare 响应使用 `Cache-Control: no-store`。未配置 S3 签名器时公开 Begin 拒绝执行。
- [浏览器传输](../web-admin/src/api/project-fs-transfer.ts)冻结一个有界 Blob，使用 WebCrypto 对准确字节计算摘要，再直接 PUT 到签名 URL，不携带管理凭证、cookies，也不跟随重定向。Append 分段读取会话原始内容，不读取当前路径；取消或过期可能中断基础内容读取，但不会选择新版本。
- 上传/提交结果未知时保留同一 write ID、Blob 和冻结规格。重试先查询状态，已提交历史结果避免再次 PUT；否则按相同规格 prepare，重试条件 PUT，再由 Commit HEAD 校验确认。终态冲突绝不作为新 append 重放。
- [控制测试](../src/sms/project_fs/repository/tests/control_tests.rs)覆盖能力校验、身份隔离、Task 删除后清理、移动/替换/GC 后的原始 append 内容、禁止缓存的票据及真实 HTTP 到 gRPC 路径。[传输测试](../web-admin/src/api/project-fs-transfer.test.ts)与[组件测试](../web-admin/src/features/projects/ProjectFsBrowser.test.tsx)保留二进制、取消与重试覆盖。FileReader 缓冲长度跟随 Blob 实际字节数，与配置上限无关。

本包当时尚未切换 Spearlet，第 23 节记录了后续工作。最终非兼容移除、owner 准入、tombstone 清理与最终元数据布局仍待完成。浏览器部署需要安全上下文 WebCrypto、浏览器可达的签名端点，以及对象存储允许 PUT 和签名请求头的 CORS。这些适配器测试不能替代真实 RustFS 上传验证。

## 23. Spearlet 本地写运行时

- [ProjectFilesRuntime](../src/spearlet/task_files/runtime.rs) 通过 RuntimeConfig 注入。FunctionService 为其各 runtime 实现创建同一共享实例；短生命周期 MCP 客户端与 Wasm 描述符引用同一注册表，不各自持有重复文件缓冲。
- [缓冲](../src/spearlet/task_files/buffer.rs) 按实际字节增长，限制共享总量 128 MiB、256 个准入写会话，单文件上限取 SMS 配置与 16 MiB 的较小值。相同偏移/字节重试幂等。`Bytes::from_owner` 使配额保留至最后一个独立 HTTP 请求体克隆释放。
- [写控制](../src/spearlet/task_files/write.rs) 创建持久会话，分段读取 append 原始基础版本，并在 close 首次网络调用前冻结。Close 查询状态、按相同 SHA-256 规格准备、禁止重定向地直传 PUT，再通过 SMS HEAD 校验提交。结果未知时保留同一 ID 与冻结字节。
- 执行取消先阻止在途打开，再清理注册表。已知打开会话保留准入名额并尽力 abort，未知 Begin 结果由远端过期回收。在调用方期限内，即使前一 RPC 失败，清理仍尝试所有已知 Project 及读句柄 owner，并保留失败 Project 身份供重试。取消不能撤销已经发布的提交。
- 注册表锁不跨网络 I/O。每个写会话的 close 锁避免重复本地上传，不串行化独立文件或 Project。准入/访问时惰性回收空闲 300 秒的本地条目；这不是后台远端 abort 服务。
- MCP 只允许读取使用 `expected_revision`、写入使用 `expected_content_revision`，不提供兼容别名。本地 write 不再向 SMS 发送文件字节，续租仅发送元数据。

验证结果：启用 `sms-rustfs` 的 117 项本地库用例通过；MCP 校验用例还在默认 feature 下通过，明确验证无上传后端时拒绝直传写。默认 feature 构建通过。[缓冲测试](../src/spearlet/task_files/buffer_tests.rs)、[注册表测试](../src/spearlet/task_files/tests.rs)与[运行时集成测试](../src/sms/project_fs/runtime_tests.rs)验证本地资源所有权及真实 RPC/HTTP 直传。未测量全仓覆盖率，本包未复跑十一项未修改的继承前端用例。受控对象服务检查字节/校验值和条件创建，但不校验 S3 签名，也不能替代仍受 Docker 不可用阻塞的真实 RustFS 验收。

此阶段结束时，旧服务端 Write、写模式 Open/Close、HTTP 字节代理和 SMS buffer 仍待删除；第 24 节记录该清理。显式 per-owner 准入、定时本地清理、最终 layout 与 tombstone 压缩尚未实现。Spearlet 进程丢失会丢失未提交本地字节，持久会话过期且不会自动发布。

## 24. 旧写传输移除

- SMS 的 Open/Read/CloseRead/Abort 仅用于读快照。发布使用持久 CommitWrite；不再提供 Write RPC、写模式 Open、发布型 Close、HTTP 句柄 PUT/close 或 SMS Buffer/Budget。
- MCP/Wasm 保留本地 write/close API，底层仅使用共享 Spearlet runtime 与直传上传。本地写确认不再依赖已删除的 protobuf 字节写响应。
- HTTP 测试使用公开持久控制与真实 HTTP PUT，保留二进制下载、固定读快照、大小限制、重试及身份隔离验证。显式验证旧路由被拒绝。
- 取消测试先 prepare/上传，再暂停真正的 CommitWrite 批次。测试执行 owner 跨短生命周期客户端保留；同进程 RocksDB 重开前优雅关闭传输连接。
- Begin 在解析父目录前校验创建路径深度。提交重试保留历史路径/版本；撤权后重新授权不能恢复旧 epoch。

受控对象夹具不等于真实 RustFS 验收。此阶段结束时，最终 layout、Project 元数据清理、owner 准入、本地定时过期和 tombstone 压缩仍为独立未完成工作。第 25 节记录配置/布局清理；不执行数据迁移或删除。

## 25. 最终配置与布局

- 权威布局标记为 `distributed-write-v1`。在解释记录或运行 GC 前拒绝 `indexed-v1` 等不支持的布局，旧元数据与内容保持原样。空命名空间激活和重启一致性校验保持不变。
- SMS 不再接受 `max_total_buffer_bytes`。`max_write_buffer_bytes` 保留为非零且不超过 `isize::MAX` 的单次上传限额；总内存准入由 Spearlet 管理。
- 删除无调用的 `replace_content` 发布包装。持久 CommitWrite 继续复用 `replace_mutations`，会话结果、索引和 pins 仍在同一原子批次发布。
- 删除旧 `Operation::Commit` 发现分支；持久发布通过 `Operation::Publish` 发现资源集合。
- 激活测试验证精确布局标记和无修改拒绝；配置测试覆盖零值、溢出、最大可表示值及废弃配置拒绝。

验证依据当前执行，不复用历史通过数量。Project 元数据保留/清理、显式 per-owner 准入、本地定时过期和 tombstone 压缩不属于这些已完成的配置改动。

当前清理验证：启用 `sms-rustfs` 时，121 项选定库测试和 1 项真实 RustFS 上传集成测试通过，无失败或跳过。隔离 RustFS 测试覆盖条件创建、checksum 拒绝、响应丢失重试、CORS、版本快照和命名空间隔离 GC。另有 11 项选定默认 feature 测试通过；均不代表全仓验证。分配检查有 1 项实测、5 项基于定义排除、1 项会话校验待完成，不宣称检查全部完成。

## 26. 本地与 Project 生命周期

- 共享 runtime 对每个 execution owner 最多准入 32 个本地写会话，同时受 runtime 全局句柄上限约束。尚未完成的打开、存活写对象和尽力取消清理持有两级名额。分离的 `Bytes` clone 独立持有内存配额，不持有句柄名额。
- 第一个可信客户端启动唯一的弱引用维护任务。每 30 秒回收一次，空闲达到 300 秒或从准入起达到 3600 秒时取消会话；持续访问不能延长绝对寿命。访问和注册执行相同期限检查。runtime 析构会取消任务，后台任务不持有 runtime 强引用，也不发布内容。
- 本地过期释放注册表和缓冲所有权，但分离的字节请求体在最后一个 clone 释放前仍持有内存配额。远端会话继续按 SMS 租约过期，本地回收不发起无界取消 RPC。
- Project 删除把已完成依赖检查的归属写锁转交原子存储任务。记录、旧 grants、writable 配置和 write epoch 在同一同步批次删除。调用方取消不会在原生存储仍运行时释放归属锁。
- 不随 Project 批量删除终态会话和内容状态。历史结果保留各自截止时间，由过期维护随后清理；GC 仍能回收 Project 删除后才送达的上传。

当前生命周期验证：启用 `sms-rustfs` 时，141 项关联库测试和 1 项隔离真实 RustFS 集成测试通过；20 项选定默认 feature 测试和 19 项前端传输/组件测试通过，并绑定完整配置快照。本批 4 个分配检查项均在核对定义后排除，无待完成项。这些数量不代表全仓覆盖或全部验收完成。

本阶段结束时，tombstone 压缩、覆盖完整 IO 的独立 append 读 pin，以及两个 Spearlet 进程的并发/取消/重启验收仍未实现或验证。第 27 节补充读取保护。

## 27. 在途 Append 读取保护

- `ReadWriteBase` 获取已有 membership、Task 和会话/内容守卫，然后重读并校验 owner、授权、write epoch、状态及期限。在释放这些守卫前登记[有界读取 pin](../src/sms/project_fs/read_pins.rs)。
- IO future 在完整原始内容读取期间持有 pin。Abort 或过期可以移除持久会话 pin，不必等待远端读取；GC 看到独立读取 pin 后不能认领该内容。进入终态后拒绝新读取；进行中的读取成功不代表获得发布授权。
- 注册表使用弱引用，仅随实际活动读取增长，并受 `max_handles` 上限约束。读取完成或取消会立即释放保护；注册表不会持有读取、缓冲或 SMS 实例。进程退出也会结束这些读取，因此无需修改元数据布局或逐次持久化读取记录。
- [测试](../src/sms/project_fs/read_pin_tests.rs)暂停实际存储 future，验证取消、过期、future 取消后的释放、精确二进制内容、替换版本不变、准入复用、身份隔离和与配置上限无关的容量。

验证：4 项新增测试全部通过，随后 145 项关联库测试、1 项真实 RustFS 集成测试和 19 项前端用例通过。前端 TypeScript 和改动文件 ESLint 检查通过。当活动读取数为 1、上限分别为 4 和 4096 时，读取注册表容量均为 4；这是资源实测，不是全仓覆盖率百分比。

tombstone 压缩和多进程 Spearlet 验收仍是独立工作。不能在 DELETE 后直接删除 tombstone：晚到 PUT 和内容 ID 永不复用仍需要保护。

## 28. 跨进程文件 Runtime 验收

- [验收](../src/sms/project_fs/process_tests.rs)启动独立 OS 进程，各自构造生产 `TaskFilesClient` 和 `ProjectFilesRuntime`。它们共享一个以真实临时 RocksDB 目录为后端的 SMS gRPC 权威，并直传隔离 RustFS 容器。
- 测试专用 TCP 通道只编排操作，不实现写入、上传、冲突判断或发布。两个 append 会话先固定版本 1，再改名并同时 close。必须恰有一个成功提交版本 2，保留原 node ID 和新路径；另一个持久化为 `CONFLICT`。
- 一个进程耗尽 16 字节缓冲和四个句柄名额时，另一个进程仍能发布独立文件。owner 取消必须终止未发布会话，不改变已提交内容。
- 突然退出绕过 runtime 析构。使用相同可信身份的替代进程无法关闭丢失的本地句柄，但可以发布新文件。遗留会话保持未发布，直到 SMS 过期维护。
- 所有客户端与 gRPC listener 退出后，测试重开 RocksDB，验证精确二进制内容、两个并发终态、取消和过期，确认不会自动发布。

验证：隔离进程专项通过，随后启用 `sms-rustfs` 的 146 项关联库测试和 1 项真实 RustFS 上传集成测试通过；另有 19 项前端测试通过。首轮测试辅助协议将取消成功编码为有歧义的 JSON null，改为明确布尔值后通过，未修改生产行为或弱化断言。未测量全仓覆盖率。

此处验证生产文件 runtime 跨进程行为，不等同于完整 Spearlet daemon 部署或 OS 断电恢复。此阶段 pending open 整段绝对超时、弱 owner 注册表清理重试身份的生命周期，以及 tombstone 压缩仍待完成。第 29 节完成本地生命周期改动，不修改依赖、锁文件、用户数据或元数据布局。

## 29. Pending Open 与 Owner 保留

- [打开流程](../src/spearlet/task_files/write.rs)在获取设置前取得准入，以准入时间加 3600 秒作为整个 pending open 的统一截止时间，覆盖设置、Begin、全部 append 分段读取和续租。续租不重置期限，既有单 RPC 10 秒期限和更短的 host 期限仍然有效。
- 取消优先于超时。丢弃 pending open 会释放本地缓冲；已知会话执行尽力 AbortWrite，清理期间继续持有两级准入名额。未知 Begin 结果由 SMS 过期兜底。该清理和定期维护都不自动发布内容。
- [owner 注册表](../src/spearlet/task_files/runtime.rs)强引用保留最多 4096 个 endpoint/Task/execution 身份，该容量独立于写句柄限额。注册表按实际身份增长，不按上限预分配；达到容量后拒绝新身份，不驱逐保留中的屏障，既有身份仍可找回并重试。
- 外部 owner 引用存在时始终不能回收。无外部引用时，没有取消或 Project 历史的未使用记录可立即回收。已取消或有 Project 历史的记录保留至最近一次查找、成功 Begin 或 owner 清理尝试之后 3600 秒，而非最后一个客户端释放后额外保留一小时。
- 失败 Project 清理身份跨短生命周期客户端保留，可显式重试。成功 Project 清理移除对应身份，但取消 token 继续保留。写清理失败后，在调用方期限内仍尝试读 owner 清理。这是有界本地保留，不是自动重试服务或跨进程永久执行屏障；进程退出或保留期结束后，可信调度不得复用已结束 execution。
- 五项 [owner 测试](../src/spearlet/task_files/owner_tests.rs)覆盖容量、身份隔离、短客户端存续、过期、存活引用及未使用记录回收。四项[真实 RPC 生命周期测试](../src/sms/project_fs/repository/tests/runtime_lifecycle.rs)覆盖阻塞设置、阻塞 append 读取、取消/重建、失败清理重试以及独立成功的读清理，断言资源释放、持久 abort 和精确二进制内容不变。

验证：启用 `sms-rustfs` 的 155 项关联 Rust 库测试和 1 项隔离真实 RustFS 上传集成测试通过；默认 feature 下 14 项本地 runtime 测试通过，19 项前端传输/组件测试通过。两个旧夹具首轮复用了已取消 execution，现已显式断言取消，并为独立后续场景使用另一 execution，保留配额、保留期和不发布验证。实际身份为 1、句柄限额分别为 4 和 4096 时，owner 注册表容量均为 3；匹配写会话为 1、总写会话分别为 1 和 8 时，owner 收集容量均为 4。本批三个分配检查项包含两项实测、一项基于定义排除，无待完成项。

此阶段 tombstone 压缩、完整 Spearlet daemon 验收、浏览器术语清理、allocation-61、全仓测试和覆盖率仍待完成。第 30 节完成浏览器术语及重试生命周期清理。

## 30. 浏览器写会话与重试取消

- [传输适配器](../web-admin/src/api/project-fs-transfer.ts)现在暴露 `PendingWriteError.writeId`，不再使用发布型 close 句柄命名。重试保留相同持久 ID、冻结 Blob 和规格，先查询状态，并使用新的调用方 AbortSignal，不重新读取或计算 append 内容摘要。
- [浏览器](../web-admin/src/features/projects/ProjectFsBrowser.tsx)将重试登记到既有卸载取消路径。适配器在状态、prepare 和 PUT 返回后再次检查取消，再进入下一阶段。已发送的控制请求可能在远端完成；abort 幂等且从不撤销已提交内容。
- 中英文按钮改为**重试保存 / 取消写入（Retry save / Cancel write）**，展示 write ID，区分浏览器提交校验与 MCP/Wasm 显式 close。未确认错误已本地化。显式取消失败时保留同一 pending write，在清理或保存确认前阻止独立修改。
- 新增七项用例覆盖状态/prepare/PUT 期间取消、重试卸载、失败取消重试，以及精确中英文提示。既有冻结对象同一性、单次哈希/读取、精确二进制内容和已提交状态重试断言保持启用。

验证：26 项前端用例通过，TypeScript 和改动文件 ESLint 检查通过；继承的 155 项 Rust 库测试及 1 项隔离真实 RustFS 集成测试再次通过。限定范围的 Vitest V8 语句覆盖率分别为传输 91.20%、浏览器 74.34%、弹窗 85.71%（仅这三个文件合计 80.93%），不代表全仓覆盖率。首轮夹具失败原因是在设置加载前点击，以及暂停状态 GET 时也拦住了清理 DELETE；修正夹具时序后保持原断言通过。

五个分配检查项包含一组实测和四项基于定义排除，无待完成项。4 字节 Blob 在限额 4 和 4096 下均产生 4 字节 FileReader 结果。新增 controller/options 封装为固定结构，共享冻结字节；本地化未增加按文件大小分配容量的公式。

仍待完成：tombstone 压缩、完整 Spearlet daemon 验收、allocation-61、全仓测试和覆盖率。未修改依赖、锁文件、用户数据或元数据布局。

## 31. 真实 Daemon 验收

- [daemon 验收测试](../tests/project_fs_daemon_integration.rs)启动 Cargo 构建的实际 `sms` 与两个 `spearlet` 可执行文件，隔离配置、HOME、日志和 RocksDB。仅 SMS 获得隔离 Docker RustFS bucket 的凭证；Spearlet 通过签名 URL 上传 Project 字节。
- Wasm guest 经公开 SMS 对象目录上传，再通过 TaskService 注册。两个分散副本和公开分配对账 RPC 在调用 InvocationService 前建立可执行实例。不使用私有 execution manager 或另一条 Project 写入路径。
- 两个 guest 先针对同一原始内容打开 append，再创建就绪标记。测试随后改名并放行两个 guest。必须恰有一个 close 成功，另一个返回 `ESTALE`；验证结果文件、精确二进制内容、稳定 node ID 和内容版本 2。
- 携带未关闭写描述符返回不能发布 `/never`。仅终止测试 SMS 子进程并使用同一 RocksDB 目录重启后，提交的 entry 和字节必须保留，遗留写入不能发布。最后要求每个 daemon 收到 SIGTERM 后成功退出。
- 测试因依赖 Docker 而显式按需运行：`bash scripts/cargo.sh test --locked -p spear-next --features sms-rustfs --test project_fs_daemon_integration -- --include-ignored --nocapture`。

验证：daemon 验收通过，继承的 155 项 Rust 库测试、1 项真实 RustFS 上传集成测试和 26 项前端用例也通过。夹具修正补齐 storage 配置、在 Invoke 前建立分配副本、使用受支持的对象引用，并遵循 stat 字节数 ABI；未弱化生产行为或断言。限定范围的四个分配项包含两组实测和两项基于定义排除，无待完成项。本批未测量覆盖率。

此处覆盖本机原生 debug 可执行文件与真实 daemon 组装，不等于 Linux 发布容器镜像或 OS 断电恢复。tombstone 压缩、历史 allocation-61、全仓测试和覆盖率仍是独立工作。

## 32. 启动分配与永久栅栏

- 三项[仓储回归](../src/sms/project_fs/repository/tests/layout_tests.rs)验证既有启动、会话维护和 GC 路径，不增加生产写入路径，也不修改元数据布局。
- 固定包含 prepared upload 的七条元数据，将 `max_write_buffer_bytes` 从 16 增至 4096 后，实测启动分配均为 42,124 字节。输入准备、预热和日志位于测量调用之外。这里统计当前线程的 Rust 分配，不是峰值 RSS 或 RocksDB 原生分配；补齐历史 allocation-61 的实测缺口，不回写旧报告。
- 启动校验遍历超过一页的墓碑，每次最多请求 128 条，且不调用全前缀扫描。完整页之后的非法键仍返回 `DataLoss`；成功和拒绝校验都保持完整元数据快照不变。
- Abort、内容删除和会话结果过期后，重新打开真实 RocksDB：已遗忘会话返回 `NotFound`，但复用旧 ID 仍返回 `AlreadyExists`。连续两次晚到上传被回收，不发布路径，也不删除其 `DELETING` 栅栏；新 ID 仍可在该路径 Begin。

三项新增测试全部通过。限定范围的分配检查包含一组实测，无待完成项。逻辑墓碑是永久精确的 ID 栅栏，不是已过期会话结果：保留期结束或远端 DELETE 成功都不允许删除它。本批没有实现墓碑压缩；RocksDB 物理压缩是独立存储操作，不能替代该栅栏。

## 33. 上传错误边界

Package 全量验证发现共享上传存储直接依赖 `tonic::Status`，被既有[架构边界测试](../tests/architecture_boundaries.rs)拒绝。[存储层](../src/storage/content/upload.rs)现返回传输无关的 `UploadError`，仅由 [SMS 适配层](../src/sms/project_fs/upload_backend.rs)映射为 RPC 状态。

非法输入、大小限制、后端不可用、对象缺失、已验证校验值缺失和元数据不匹配，均保留原公开状态码和完整消息。[映射测试](../src/sms/project_fs/uploads_tests.rs)断言全部六类错误，包括签名与验证失败。存储测试和真实 RustFS 测试改为断言类型化存储错误；架构测试保持不变。无需修改依赖或锁文件。

## 34. 收尾验证范围

前端传输与浏览器测试全部 26 项通过。本次 Vitest V8 语句覆盖率仅包含下列四个文件，不代表整个前端或仓库：

| 源文件 | 语句覆盖率 |
| --- | --- |
| `project-fs-transfer.ts` | 91.20% |
| `project-fs.ts` | 95.65% |
| `ProjectFsBrowser.tsx` | 74.34% |
| `ProjectFsDialog.tsx` | 85.71% |
| 合计 | 82.14%（230/280） |

合计行覆盖率为 88.42%、分支覆盖率为 83.17%、函数覆盖率为 77.92%。不新增或推定覆盖率门槛。未显式启用时提前返回的 live AI 测试，不代表远端供应商验收。

原生 macOS 上执行 `bash scripts/cargo.sh test --locked -p spear-next --features sms-rustfs --lib --bins --tests --no-fail-fast -- --nocapture --test-threads=4` 成功完成：52 个 Cargo 测试 target，1,375 项通过、零失败、六项保留原有 ignored。库测试包含 1,216 项通过和两项 ignored。统计排除嵌套子测试汇总，避免重复计数。这里验证当前 package 的默认 feature 加 `sms-rustfs`，不代表所有 workspace package、后端、平台或发布镜像。

另一次显式 `--include-ignored` 执行通过 159 项关联库测试、未修改的架构门禁、真实不可变 RustFS 上传测试，以及真实 SMS/双 Spearlet daemon 测试，无 ignored；其中包含 S3 隔离和跨进程写入两项按需启用的 ProjectFS 库测试。原生 daemon 验收不能替代独立容器连通性测试所需的 Linux 二进制和 WasmEdge 前提。

独立的 RustFS BlobStore 生命周期测试也在显式启用后通过，覆盖隔离 bucket 内的字节往返、引用保留、pin 和删除。因此，全量命令忽略的六项中，五项随后得到实际执行；这里只剩 Linux 容器连通性测试尚未验证。

`cargo-llvm-cov 0.8.5` 使用默认 feature 加 `sms-rustfs`，成功执行同样的 159 项选定库测试。部分生产文件行覆盖率如下；这不是全仓覆盖率，也不包含 daemon 集成二进制的覆盖数据。

| 源文件 | 已覆盖行数 | 行覆盖率 |
| --- | --- | --- |
| `sms/project_fs/repository/layout.rs` | 83/85 | 97.65% |
| `sms/project_fs/repository/sessions.rs` | 205/213 | 96.24% |
| `sms/project_fs/sessions.rs` | 207/223 | 92.83% |
| `sms/project_fs/session_commit.rs` | 113/121 | 93.39% |
| `sms/project_fs/uploads.rs` | 109/115 | 94.78% |
| `storage/content/upload.rs` | 134/135 | 99.26% |
| `spearlet/task_files/runtime.rs` | 190/193 | 98.45% |
| `spearlet/task_files/write.rs` | 192/213 | 90.14% |

首次覆盖率构建在错误边界修正前停止；上述测量仅来自完成的修正后源码执行。逻辑墓碑压缩、Linux 发布镜像验收和其他 feature/平台矩阵仍不属于已完成工作。依赖、锁文件及用户数据保持不变。

## 35. 统一镜像配置

[统一镜像](../deploy/docker/spear/Dockerfile)此前在 WasmEdge 分支依赖 Cargo 默认 feature，而 Wasmi 分支未启用 RocksDB/S3。两个分支现均显式使用 `--no-default-features`，启用指定后端和 `rocksdb,sms-rustfs`，满足 SMS 持久化元数据与直接上传要求。非 root 运行时新增可写的数据、模型和日志目录，并以 `/var/lib/spear` 为工作目录；不移动或删除已有数据卷。

三项[构建契约回归](../tests/docker_image_contracts.rs)通过，直接执行 Dockerfile 中两个合法后端及非法输入的真实 shell 分支，校验完整参数和错误输出。Docker BuildKit 的 `--check` 也已完成，无警告。本批仅调整部署配置，不改变写入协议、内容身份或墓碑保留规则。

首次 Linux ARM64 Wasmi 构建成功编译 Web Admin 和 Web Console，随后在从 crates.io 获取 `aead 0.5.2` 时停止：TLS 校验返回 `unable to get local issuer certificate`。该次尝试未产出运行时镜像，也未绕过 TLS 或切换依赖源；后续进展见下节。[部署指南](./docker-local-guide-zh.md#统一镜像存储)已记录修正后的镜像契约及持久化卷位置。

## 36. 可信构建证书

下载失败的原因是企业网关证书链：宿主机信任其根 CA，但 Rust 构建镜像尚未信任。从宿主机信任库导出并验证已受信任的公开根证书后，同一个构建镜像访问原 crates.io 地址时成功通过 TLS 校验。

统一 Dockerfile 现接受可选 `cargo_ca` BuildKit secret，在 tmpfs 挂载内合并该 CA 和镜像正常信任包，仅在 Cargo 编译期间设置 `CARGO_HTTP_CAINFO`。CA 不提交、不存储到镜像层，也不安装到运行时。不传 secret 时保持正常信任行为。不修改依赖源、依赖版本或锁文件，也不关闭证书校验。

为适配内存有限的本地构建机，Cargo 默认并行两个任务，可通过 `CARGO_BUILD_JOBS` 调整。既有三项构建契约测试再次通过，BuildKit 校验无警告。[安全构建说明](./docker-local-guide-zh.md#企业-cargo-ca)记录了 secret 的作用范围和限制。

使用可信证书的 Linux ARM64 Wasmi `runtime` 构建已成功完成，产出本地镜像 `spear-projectfs:closeout-20261231`（`sha256:aa0dd22ed68382b67b34e9cb900d7592b88ec1896a0b90819c144979e5e5e996`）。其运行身份为 `10001:10001`，工作目录为 `/var/lib/spear`。

## 37. Linux 运行时验收

使用构建出的镜像运行一个 SMS 和两个 Spearlet 容器，并创建隔离的 RustFS bucket 与网络。原样复用[既有 Wasm guest](../tests/common/project_fs_guest.rs)，通过公开对象和 Task API 注册，在两个分配副本就绪后经各 worker 的公开 HTTP API 调用。

- 种子字节 `00 ff 0d 0a` 精确保留；`/never` 未 close 就返回时不发布。
- 两个并发 append 打开相同基础版本后，将 `/shared` 改名为 `/renamed`。Close 结果为 `[-116, 0]`：一个返回 Linux `ESTALE`，一个成功。实测最终字节为 `00 ff 0d 0a 42`；改名后稳定节点 ID 保持不变，`content_revision` 精确为 2。
- 对同一 SMS 容器执行 SIGKILL 并重启后，完整条目和文件字节均保持不变，`/never` 仍不存在。
- 三个应用容器均以 UID 10001 运行，`/var/lib/spear` 可写。运行时没有构建 CA 挂载或 `CARGO_HTTP_CAINFO` 设置；正常停止的退出码均为 0。

首次验收在 Docker 重启并重新分配动态端口后仍使用旧宿主机地址；夹具已修正为重新查询映射。服务代码、数据断言和超时均未修改，修正后的执行全部通过。仅移除本次运行的容器与网络，不触碰已有用户容器或数据卷。

本轮补齐已发现的 TLS 构建阻塞和 Linux ARM64/Wasmi 运行时验收缺口。Linux x86_64、WasmEdge 及 Node/llama 镜像变体未在此验证。永久墓碑语义保持不变，未实现逻辑墓碑压缩。

## 38. 可重复的 E2E 组织

临时镜像验收现已落为仓库内的 [Rust 测试入口](../tests/project_fs_image_e2e.rs)，与原生 daemon 测试共享[公开客户端](../tests/common/project_fs_client.rs)、[Wasm guest](../tests/common/project_fs_guest.rs)和[业务场景](../tests/common/project_fs_scenario.rs)，仅启动、重启及清理不同。没有增加第二份写入行为实现或生产 API。

[E2E 指南](./e2e-testing-zh.md)明确了存储、原生进程、发布镜像套件以及显式选择的既有部署套件。`make e2e` 默认运行隔离存储和原生进程验证；`make e2e-image E2E_IMAGE=...` 验收本地 Linux 运行时镜像。分发回归检查 feature 选择、非法输入、Docker 可用性以及日志捕获中的错误传播。

[CI 工作流](../.github/workflows/e2e.yaml)构建 Wasmi ARM64 运行时并执行这些套件，不推送或部署镜像。镜像失败时保留各容器诊断并在展开时清理；正常清理检查所拥有资源的删除结果。新增工作流不等于配置分支保护，也不代表远端 CI 已实际运行成功。

## 39. 旧 E2E 隔离整理

挂载二进制连通性现已共享镜像资源持有者，使用唯一网络、随机端口、只读二进制挂载和有界结构化健康/注册断言。缺少 Linux 二进制或 Docker 时会失败，不再静默跳过；包装脚本不再删除固定名称的容器或网络。

Compose 验收在现有拓扑上叠加测试专用覆盖层，以生成的项目运行预构建统一镜像，保留对象生命周期和凭证重启/删除检查。清理记录诊断，处理 EXIT/INT/TERM，并只删除该项目资源；清理错误不能让成功测试被误报为通过。开发 Compose 配置和用户数据保持不变。两个入口均使用统一分发器，并显式纳入 ARM64/Wasmi CI job。

本地挂载 ARM64 二进制及隔离 Compose 验收通过。脚本契约覆盖继承其他项目设置、刷新重启端口、部分启动失败、终止、清理失败和原始错误保留。其他架构/后端以及远端 CI 执行仍不属于本次本地验证范围。

## 40. 单句柄取消重试

单句柄取消现在区分本地 I/O 停止与远端清理确认。[runtime](../src/spearlet/task_files/runtime.rs) 立即阻止写入/close 并释放其缓冲所有权，但 AbortWrite 失败或 future 被丢弃时保留现有可信 Write 记录。本地 `Aborted` 不代表 SMS 持久状态已经是 `ABORTED`。

[客户端](../src/spearlet/task_files.rs) 仅在 AbortWrite 确认终态后移除记录，失败仍返回错误。同 endpoint、Task、execution 的重建客户端重试同一写控制，不再转入读 Abort。owner 清理可利用现有 Project 身份接管，已提交文件不会被撤销。

保留记录继续占用原有全局/per-owner 名额，遵守 300 秒 idle 与 3600 秒绝对寿命。回收扫描不再仅因取消 token 已设置就立即删除记录。分离的字节克隆在释放前仍独立持有内存配额。这是有界进程内重试身份，不是持久重试投递或自动后台 RPC；本地过期/进程退出后，未完成会话仍由远端租约及 owner 清理负责。

验证：24 项限定 runtime/RPC 测试及未修改的深度、架构回归通过。[生命周期测试](../src/sms/project_fs/repository/tests/runtime_lifecycle.rs)覆盖取消被拒绝、future 丢弃、客户端重建、owner 接管 prepared append。[维护测试](../src/spearlet/task_files/maintenance_tests.rs)覆盖 I/O 阻断、身份检查、回收、名额上限及分离字节。最初失败的回归证据仍保留。本次修复未重新测量覆盖率、运行真实 RustFS 或完整 feature 矩阵。

## 41. 浏览器写会话不可查询

[传输协调器](../web-admin/src/api/project-fs-transfer.ts)将控制 API 原始错误保留在 pending 写入的 `cause` 中。HTTP 404 仅表示会话不可查询，不代表发布成功、失败或已回滚。认证、授权、网络及其他服务端错误不会开放会话缺失退出操作。

[浏览器](../web-admin/src/features/projects/ProjectFsBrowser.tsx)在 Status 或 Abort 返回 404 后仍保留同一 pending 写入，并提供语义等价的中英文结果未知提示。只有明确点击确认按钮，才清除本地 pending 引用及重试闭包、刷新目录并恢复浏览。此操作不发送 Begin、PUT、Commit 或 Abort，不重放 append，也不撤销已发布内容。确认后仍保留结果未知警告；再次上传或追加前应检查当前文件。仅刷新元数据无法证明某次历史写入的结果。

确认退出前仍可重试或取消同一 write ID。会话重新可查询时，已提交的历史结果可直接解除 pending，无需再次上传。卸载仍取消未完成操作，但不再取消已经在本地确认退出的写入。

验证：真实传输适配器与渲染浏览器共 37 项测试通过，涵盖 Status/Abort 缺失、明确确认、目录刷新、追加调用次数不变、权限/服务端错误区分、恢复查询及双语文案。本批重新执行的 26 项限定 Rust 回归通过。前端类型检查、修改文件的 lint 及空白检查通过。未新增覆盖率测量、真实 RustFS 验收或完整 feature 矩阵结论。

## 42. 锁规划与守卫分层

[LockPlanner](../src/sms/project_fs/lock_plan.rs) 仅依赖共享仓储及 `max_depth`，从元数据发现完整资源集合；它允许元数据 IO，不负责授权、上传、写入或加锁，也不持有整个 `ProjectFileSystem`。[coordination](../src/sms/project_fs/coordination.rs) 保留门面的短协调入口，负责乐观发现、全序获取、持锁重算和集合变化后的整体释放重试，仍最多八次。

[DomainLocks](../src/sms/project_fs/domain_locks.rs) 只负责按资源全序获取和 RAII 释放、回收锁条目，替代旧 `MutationCoordinator` 命名；没有兼容别名、第二锁注册器或 Project 大锁。`Session` 与 `MaintainSession` 显式区分是否需要 WriteQuota，资源集合不变。

[PublicationGuards](../src/sms/project_fs/repository.rs) 使用 `_membership`、`_domains`、`_task_access` 具名字段；下划线表示仅持有而不读取。字段顺序保留旧元组的释放顺序，整体移交既有 publication worker，不提前解构。请求取消后，membership、领域锁和 Task lease 仍持有到原生提交结束。

[命名空间规划测试](../src/sms/project_fs/lock_plan_tests.rs)与[会话规划测试](../src/sms/project_fs/lock_plan_session_tests.rs)精确验证资源及模式，包括部分失败集合、Append 双内容保护、同 ID 重试、移动后父目录、维护 quota 和终态会话。[发布测试](../src/sms/project_fs/repository/tests/publication_tests.rs)加强取消后的三类守卫保留检查；[架构检查](../tests/architecture_boundaries.rs)阻止规划器依赖门面及锁机制依赖仓储。阶段结果与未验证范围见 [B3 实施记录](project-filesystem-refactor-plan-zh.md#b3提取锁规划明确-guard-所有权)。

## 43. WriteSession 纯状态规则

[WriteSession](../src/sms/project_fs/write_session.rs) 的 `prepare`、`renew`、`abort` 显式接收时间、epoch 和必要限额，返回新的会话值；不读取时钟、不访问仓储、不修改原值。Prepare 保持“有效期/epoch、上传规格、Append 总长度、冻结一致性、期限计算”的校验顺序。Renew 使用 `max(原期限, min(now + idle, max期限))`，不会缩短租约、越过最大期限或复活过期会话。deadline 的溢出仍在截断到 max 之前报错。

Abort 不要求有效租约或当前 epoch，活动会话转为 ABORTED 并设置结果保留期；所有终态完整保留，包括 COMMITTED 的历史 node/path，重复调用不刷新保留期。[change_write](../src/sms/project_fs/writes/mod.rs) 继续负责 membership/Task/领域守卫、加载与 owner 检查、Prepare/Renew 授权和 epoch 读取，以及原子保存与守卫移交。终态 Abort 在用例层直接返回，不重复写库；Status/Abort 在 Task 删除后仍可由原 owner 查询或清理。

[types.rs](../src/sms/project_fs/types.rs) 集中存放 `FsAccessContext`、`FileInfo` 和 `DirectoryPage`，模型与读句柄不再从门面取得数据类型。字段、serde 属性、返回 JSON 和持久记录格式不变，没有旧路径 re-export。Begin 目标解析、Commit HEAD/复验及 GC 声明仍归 IO 用例。本批保留现有 `tonic::Status` 错误，不扩展成全仓错误类型迁移。

[纯规则测试](../src/sms/project_fs/write_session_tests.rs)覆盖六种状态、冻结规格、期限与失败不改原值；[格式测试](../src/sms/project_fs/write_session_format_tests.rs)核对完整 JSON、转义和未知字段拒绝；[仓储边界测试](../src/sms/project_fs/repository/tests/session_transitions.rs)核对授权优先级、拒绝提交后的完整会话/pins 与删除 Task 后幂等清理。[架构检查](../tests/architecture_boundaries.rs)禁止纯规则直接依赖门面、仓储、时钟或 IO。阶段结果见 [B4 实施记录](project-filesystem-refactor-plan-zh.md#b4提取状态规则保留用例中的-io-顺序)。

## 44. 用例归属与读生命周期

B5 集中既有用例，不增加转发 Service 或第二条执行路径：

| 模块 | 职责 |
| --- | --- |
| [service.rs](../src/sms/project_fs/service.rs) | 共享依赖装配、可信身份、授权及设置 |
| [reads.rs](../src/sms/project_fs/reads.rs) | 打开/读取、按 owner 取消、幂等关闭与句柄过期 |
| [directories.rs](../src/sms/project_fs/directories.rs) | Stat/List 与目录变更 |
| [writes/mod.rs](../src/sms/project_fs/writes/mod.rs) | Begin、Prepare/Renew/Abort 编排、Status 与 append 基础内容读取 |
| [writes/commit.rs](../src/sms/project_fs/writes/commit.rs) | 锁外 HEAD、持锁复验及原子发布 |
| [writes/uploads.rs](../src/sms/project_fs/writes/uploads.rs) | 先持久化 Prepare 再签发有界票据，以及上传对象验证 |
| [writes/maintenance.rs](../src/sms/project_fs/writes/maintenance.rs) | 会话过期、保留结果清理和 owner 清理 |
| [upload_backend.rs](../src/sms/project_fs/upload_backend.rs) | 装配既有 S3UploadStore、映射上传错误；不依赖门面 |
| [maintenance.rs](../src/sms/project_fs/maintenance.rs) | 恢复/过期、持锁保护判断与 DELETING 声明、锁外远端 DELETE |
| [types.rs](../src/sms/project_fs/types.rs) | 身份与返回记录，包括 OpenFile，以及 Node 到 FileInfo 的转换 |

读操作的三种生命周期保持独立。打开快照固定 node 身份、内容和 FileInfo，rename 不重写该快照。活动句柄保护原内容不被 GC 回收，但每次读取仍检查当前节点存在性和 Task 权限。关闭立即释放保护，仅保留原始结果供重试；重复关闭不延长保留期、不发布元数据、不重新授权已删除 Task，但仍检查 owner 与期限。保留结果不代表仍能读取。过期扫描使用 try_lock，不阻塞持有 state 的在途读取。

仓储仍是一个 ProjectFsRepository、一个 KV 和一个共享恢复屏障。[queries.rs](../src/sms/project_fs/repository/queries.rs) 与 [paths.rs](../src/sms/project_fs/repository/paths.rs) 通过带准入的 value/page 读取；[mutations.rs](../src/sms/project_fs/repository/mutations.rs)、[sessions.rs](../src/sms/project_fs/repository/sessions.rs) 和 [protections.rs](../src/sms/project_fs/repository/protections.rs) 构造领域批次；只有 [publication.rs](../src/sms/project_fs/repository/publication.rs) 直接访问原生 KV，负责 sync、读取和分离请求后的原子发布。查询不能绕过未知结果恢复，node/index/reference/session/pin 保持跨记录批次边界和守卫移交。

五项[生命周期回归](../src/sms/project_fs/repository/tests/read_lifecycle.rs)覆盖改名快照、节点与 Task 删除、在途读取过期、保护释放及未知发布恢复。两项[架构检查](../tests/common/project_fs_layers.rs)约束方法归属与原生 KV 访问。既有 append pins、冲突、历史 COMMITTED、配额、late PUT 和守卫保留测试继续启用。

前面各节和覆盖率表保留原执行时点及物理路径；链接已指向当前模块，历史百分比不代表新布局的测量结果。B5 不实现墓碑压缩，不改变保留期/配额/schema，也不合并读句柄与持久写会话协议。

## 45. Spearlet 所有权与浏览器传输生命周期

B6 将 [runtime](../src/spearlet/task_files/runtime.rs) 类型明确命名为 ExecutionFileOwner、WriteAdmission、LocalWriteSession 和 LocalWriteState。这些是本地资源类型，不是文件权限 owner 或 SMS 持久 WriteState；不保留兼容别名。

| 资源 | 所有权与释放 |
| --- | --- |
| ExecutionFileOwner | 同一 endpoint/Task/execution 的短生命周期客户端共享；取消屏障与待清理 Project 身份在既有保留窗口内跨客户端重建存活。 |
| WriteAdmission | owner 和全局两级名额随打开、本地会话及异步 OpenCleanup 持有；默认每 owner 32、全局 256，同时受配置的 runtime 容量约束。 |
| LocalWriteSession | 注册表和在途操作共享同一 Arc；移除停止本地 IO，但另一个会话引用存活时不释放名额。COMMITTED 继续占准入，直到移除/过期且最后一个引用释放。 |
| Buffer / Frozen bytes | 冻结时实际字节配额移入 Bytes；HTTP body 克隆仍持有字节时，注册表移除或 COMMITTED 状态都不释放预算，最后一个字节所有者释放预算。不新增第二份全量复制。 |
| OpenCleanup | 仍在 write.rs，持有已知句柄的尽力 AbortWrite 以及清理期间的准入；未知 Begin 结果由远端过期回收。 |
| Append 拼接 | [load_append_base](../src/spearlet/task_files/append.rs) 校验 size/chunk、读取受保护的原始范围并续远端租期；仍处于调用方固定打开期限内，续租不能延长期限。 |

[useProjectFsTransfer](../web-admin/src/features/projects/useProjectFsTransfer.ts) 持有 AbortController、同 ID pending 重试闭包、销毁与迟到响应隔离。phase 为 idle/transferring/committing/resolving，进度是字节数，通知是结构化值，不依赖翻译或目录查询。同步准入阻止 React 重渲染前启动两个操作。项目切换或卸载会取消旧生命周期；迟到的 pending 结果使用原 Project/write ID 清理，不更新新生命周期。

[ProjectFsBrowser](../web-admin/src/features/projects/ProjectFsBrowser.tsx) 保留目录查询、元数据变更、弹窗、翻译与下载 URL 所有权。挂载中的重试从 transferring phase 就显示“取消传输”，不等待首次 PUT 进度回调；开始确认发布后隐藏该按钮。Abort 失败保留 pending 身份；只有明确确认会话缺失，才不发远端操作地释放本地跟踪。

hook 调用既有 [API 协调器](../web-admin/src/api/project-fs-transfer.ts)，不重新实现 Begin/PUT/Commit。重试保留同一冻结 Blob、规格和 write ID，使用新的调用方 signal。签名 PUT 仍直接使用票据 URL，不携带管理认证并拒绝重定向；取消不能回滚已发布内容。

[本地生命周期测试](../src/spearlet/task_files/tests.rs)区分 committed 准入和最后字节配额，验证空 append 无分配/RPC。[Hook 测试](../web-admin/src/features/projects/useProjectFsTransfer.test.ts)覆盖数值 phase、同步重复调用、挂载中取消、销毁、项目切换、迟到下载与缺失会话确认。[页面测试](../web-admin/src/features/projects/ProjectFsBrowser.test.tsx)继续使用真实协调器，并验证中英文重试取消。既有每 owner 32/全局准入、pending-open 期限、owner 清理和字节预算回归保持启用。

## 46. B7 验证边界

[B7 总账](project-filesystem-acceptance-2027-01-02-zh.md)区分默认能力拒绝、直传成功、完整 package 回归、原生 SDK、前端 V8，以及隔离的 native/image/Compose 验收。两条 Wasm 特性通道保留 return/trap 清理测试；上传不可用时沿既有 ABI 映射为 EIO，不恢复第二条写入路径。

[覆盖率入口](../scripts/coverage.sh)固定 cargo-llvm-cov 0.8.5。各通道顺序执行，先清理工作区插桩产物和 profiles，保留依赖缓存与历史报告，再采集一次。feature 选择只用于采集，report-only 调用读取同一产物并导出 JSON、LCOV 和 HTML。早期混合 profiles 和 profile-only 导出均不能作为独立基线，因为旧二进制映射可能污染分母。测试专用路径只在导出时排除，测试仍执行。ProjectFS 筛选覆盖率不等于全仓覆盖率，region 不是 branch，harness 结果也不能证明 daemon 或 guest 源码覆盖率。

当前源码构建的 Linux ARM64 runtime 通过同基础版本追加冲突、重命名后身份稳定及 SMS 重启恢复。Compose 独立通过对象生命周期和加密凭证恢复，并完成所属资源清理。活动 coverage CI 和百分比门禁尚未部署；WasmEdge 及 guest/daemon 插桩明确列为未测。
