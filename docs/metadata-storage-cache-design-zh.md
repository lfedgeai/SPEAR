# 统一 Metadata 存储与有界缓存设计

状态：已确认的核心存储实现及功能回归完成，负载测量单独记录。用户确认范围为 Moka 之前的内容，不要求保留旧代码兼容层。
已完成 KV 原子批次、有界分页和后端缓存参数接线；ProjectFS 内容访问已接入 OpenDAL。
Objects 已由运行时创建一份存储，供 gRPC、HTTP Gateway 和 Web Admin 共享；listener 侧的重复构造已移除。
SMS 数据库读缓存总预算已接线，见[缓存分配](sms-cache-budget-zh.md)。
ProjectFS 查询索引、原子发布、结果未知后的持久化屏障、流式 GC 及首次激活保护已实现；此前完整 `make test` 和隔离后端验收通过，见[索引实现及剩余验证边界](project-filesystem-indexes-zh.md)。
Objects 的 OpenDAL 内容访问、KV metadata、领域恢复和有界列表已实现，完整 `make test` 与隔离 RustFS 验收通过，见[Objects 实现](objects-storage-zh.md)。RocksDB 原生缓存/RSS 受控并发负载实测已通过，数据与限制见[清理说明](storage-backend-cleanup-zh.md)。
本文中的目标条目不表示全部已经实现；内容层当前边界见[共享内容存储](content-storage-zh.md)。

[English version](./metadata-storage-cache-design-en.md)

## 1. 决策摘要

1. Objects 与 ProjectFS 的业务 metadata 收敛到 SMS 注入的同一个持久化 KV 实例，使用不同 namespace 和 Repository；不合并业务模型或内容 bucket。
2. 保留 KV 路线，不引入 SQLite、Redis 或新的独立 metadata 服务。后续已授权的[后端清理](storage-backend-cleanup-zh.md)移除 Sled/evmap 并统一 RocksDB，但不自动迁移或删除旧数据。
3. KV 增加明确的“混合 put/delete 原子批次 + 持久化确认”能力，以及有界、有序的前缀分页。现有循环 batch 不能用于此协议。
4. ProjectFS 改为节点点查、目录项索引和目录分页；前台请求不再加载整棵 Project 树。
5. 第一阶段使用数据库页/块缓存。应用层 Moka 缓存是独立的、由测量结果触发的优化，不是正确性或持久化的前提。
6. 文件内容继续独立存储。OpenDAL 替换内容客户端单独实施，不能与 metadata 格式迁移捆绑成一次不可分割切换。
7. 一期只支持单 SMS 写者，保留现有领域锁。数据库不可用时不退回内存成功，不开放多 SMS 对本地数据库并发写。
8. 长期只保留两种持久化职责：metadata KV 和文件内容访问。活动连接、写句柄和调度状态不伪装成第三套数据库，也不能作为普通 LRU 条目淘汰。
9. 访问路径和权威来源收敛后再移除冗余后端。RocksDB 现为持久化默认后端，Memory 保持显式、易失。

## 2. 当前实现与目标

| 项目 | 当前实现 | 目标 |
| --- | --- | --- |
| Objects 基础 metadata | KV 中唯一权威记录，附更新时间和 pending 索引；无 sidecar 回退 | 保持版本化布局和可靠提交 |
| Object consumers | 关系及 task 索引原子更新，共享生命周期锁与恢复屏障 | 保留独立模型和保守引用保护 |
| Objects 实例 | 运行时创建一份存储，注入三个传输入口 | 组合 KV metadata 和 OpenDAL 内容时保留该归属方式 |
| ProjectFS metadata | 节点、child、stats、content_ref 原子更新、独立布局标记及空内容激活检查；故障注入及 RocksDB 专项异常退出测试通过 | 物理断电检查未验证 |
| ProjectFS 查找/列目录 | 路径逐级点查；直接子项有界分页；启动与冷移动分页校验 | 验证容量边界，不取消节点配额 |
| 持久化后端内存管理 | RocksDB 缓存参数及 SMS admin/event 共享读缓存预算已接线 | 受控负载已测量原生缓存、写缓冲和 RSS；不是全服务 RSS 硬上限 |
| 内容存储 | Objects 与 ProjectFS 共用 OpenDAL 适配器；AWS 仅负责 Objects 建桶 | 数据和生命周期仍独立 |

现有 ProjectFS 默认每项目 4096 节点的限制继续保留。按需查询上线不等于自动解除产品配额。

依据：[KV 实现](../src/storage/kv.rs)、[Object 本地实现](../src/sms/blob_store.rs)、[Object RustFS 实现](../src/sms/blob_store_rustfs.rs)、[消费者关系](../src/sms/object_consumers.rs)、[ProjectFS Repository](../src/sms/project_fs/repository.rs)、[ProjectFS 服务](../src/sms/project_fs/service.rs)。

## 3. 架构与代码边界

```text
HTTP / RPC / MCP / Wasm
          |
现有 Objects 服务 / ProjectFileSystem
          |
ObjectMetadataRepository / ObjectConsumerRepository / ProjectFsRepository
          |
同一 Arc<dyn KvStore>：原子更新、可靠提交、有界查询
          |
RocksDB：持久化数据 + 自动管理的块缓存

文件字节：内容适配 -> LocalFS / RustFS
          由 OpenDAL 统一访问实现，保持独立命名空间
```

- 复用现有依赖注入，不按 handler、Project 或 Repository 重复打开数据库。
- 保留现有 `BlobStore` 对外业务契约，由其实现组合 metadata repository 与内容适配。`retain/release`、pin 和分类不放进 OpenDAL。
- 保留 `ProjectFileSystem` 的路径、权限、FD、buffer、close 和版本职责，Repository 仅处理记录与索引。
- 在 `src/storage/` 内按既有模块规范拆分过长的 KV 实现；不创建包含所有领域逻辑的 `UnifiedMetadataManager`。
- 不将文件字节、未关闭写 buffer 或运行时会话放入 metadata 缓存。

### 3.1 收敛什么、保留什么

目标是“两种持久化访问接口 + 独立的有界运行状态”，不是再增加一个统一调度所有读写的服务层。

| 边界 | 收敛动作 | 保留的职责 |
| --- | --- | --- |
| Metadata | KV 是业务 metadata 唯一权威；删除在线 sidecar 读写分支 | 分领域 Repository、索引、校验和授权 |
| 文件内容 | Objects / ProjectFS 共用一个精简内容适配实现和 OpenDAL 配置构建逻辑 | 独立 bucket、key、生命周期及必要的本地持久化保证 |
| 内存 | 第一版只有数据库缓存；不新增 Moka、Redis、缓存持久化或通用缓存管理器 | 活动连接、FD、写 buffer 和必要的调度状态，分别设置总量/字节预算 |
| 初始化 | 在现有 runtime 组合入口创建实例并注入，复用客户端 | 现有组件责任划分，不加 Service -> Manager -> Engine 多层转发 |
| 后端 | 每个实例使用一个已验证的生产 metadata 引擎配置；不同时维护多条权威路径 | 现有部署兼容，后续移除不再需要的实现须单独评估和迁移 |

保留一个薄的内容适配边界，集中错误转换、Range 和可靠写入语义；不把 OpenDAL `Operator` 暴露给 handler，也不重写 OpenDAL 已提供的通用功能。只有现有调用者全部迁移且初始化/持久化契约验证后，才删除旧客户端代码和依赖；bucket 创建等管理操作不能假定与对象 CRUD 一并被替代。

当前 runtime 已区分共享 `metadata_kv` 与独立 `index_kv`，后者包含权威执行索引。本文“同一 KV”指 Objects 与 ProjectFS 加入现有业务 metadata 域，不表示本轮强行合并这两个物理数据库。两个实例必须计入同一进程内存预算，不能各自无条件获得整份预算；也不能声称跨实例原子提交。是否合并索引库应由写入干扰、保留策略和恢复要求决定，不以实例数量少作为唯一目标。

参考：[现有 runtime 组合入口](../src/sms/runtime.rs)。

## 4. 数据模型与索引

以下 key 是逻辑布局；新索引需带布局版本标识。保留已有节点 key 和稳定 ID，索引可重建但在线读写时必须一致。

| Key / 记录 | Value / 用途 |
| --- | --- |
| `object:meta:<object_id>` | Object metadata，含格式版本、内容定位、大小、类型、分类、时间、retention ref_count、pinned、revision、内部生命周期状态 |
| `object:by_updated:<sort_time>:<object_id>` | Object ID；时间使用固定宽度、可排序编码，ID 作为同时间稳定排序键 |
| 既有 `object_consumer:*` | 保留消费者身份及历史；必要的 active 索引与关系记录原子更新 |
| `project:fs:node:<project_id>:<node_id>` | 现有 Node，保留 parent/name、revision、content_key、content_revision 和 last_commit_id |
| `project:fs:child:<project_id>:<parent_id>:<name>` | Node ID；同时服务名称查找、唯一性检查和按名称分页 |
| `project:fs:content_ref:<project_id>:<content_id>` | 当前引用的 Node ID；用于回收点查，不包含活动读 FD 的旧版本 |
| `project:fs:stats:<project_id>` | node_count；用于配额和快速空项目检查，随创建/删除原子更新 |
| `project:fs:layout` / `object:layout` | 独立布局标记 `distributed-write-v1` / `kv-v1`，首次激活均检查空 metadata 与空内容 |

- 文件节点名称继续使用现有 ASCII 校验规则；key 编码集中实现，根 parent 使用现有空值的固定编码。不提前扩展 Unicode、链接或完整 POSIX。
- Object retention ref_count 与 active consumer 数量不是同一概念，不互相替代。删除必须检查两者及 pinned。
- ProjectFS 内容不是 Spear Object，不新增 Object consumer，也不共享 Object 引用计数。
- Object 初期只增加实际需要的更新时间索引。不提前构建每个筛选组合或全文搜索索引。
- 未被索引覆盖的筛选/子串搜索可以有界流式扫描 metadata，但可能仍需 O(N) 工作。现有 offset 和精确 total_count 保持语义；不能把本页数量当总数，也不能谎称任意筛选均为 O(page)。
- 若列表延迟超过目标，再独立设计对应索引或外部游标契约。数据库层的有界扫描不要求本轮改变 HTTP API。

## 5. KV 最小能力与可靠提交

只补两个必要能力，不设计通用查询语言或事务框架：

1. `scan_prefix_page(prefix, after_key, limit, direction)`：稳定字典序、排他游标、前缀边界、后端执行 limit，并返回是否还有下一页。必须在取全量前截断，不允许读出全部再 slice。
2. `apply_atomic(mutations)`：有界 put/delete 混合批次；一次原子可见且成功响应前完成持久化屏障。RocksDB 使用原生 WriteBatch 和同步 WAL。具体 API 以锁定版本验证为准。

现有 `batch_put/batch_delete` 保持原语义，不静默升级承诺；新能力默认明确返回 unsupported。工厂在服务启动时验证后端能力，不能在运行中降级成循环写入。Memory 可在一个写锁内模拟原子批次供测试/开发，但明确易失。

原子批次本身不是 CAS。名称唯一性、版本检查和 read-modify-write 依靠单 SMS 内统一领域锁；同一领域所有调用入口和后台维护必须遵守。数据库持久化和数据库间/对象存储间事务不是一回事。

数据库写入失败、I/O 超时或确认丢失均可能是未知结果。不得直接重放 append、retain 或 release。该 metadata 实例进入恢复保护：暂停正常 metadata 请求和 GC，清空可选应用缓存，执行持久化屏障和权威重读后才恢复；无法确认时保持不可用，不用缓存伪造正常状态。

## 6. ProjectFS 按需操作

| 操作 | 数据访问与更新 |
| --- | --- |
| `stat/open` | 从虚拟根逐级查 child，再查 node；约 O(depth) 点查 |
| `list` | 解析父目录后扫描 child 索引，最多 page+1 条，再读取该页节点 |
| `mkdir/create close` | 检查父目录/名称/配额；原子写 node、child、stats，文件同时写 content_ref |
| replace/append close | 保留先上传完整新版本；锁内重新授权和比较版本，原子切换 node 与 content_ref |
| rename/move | 检查目标名称与祖先链，原子删除旧 child、写新 child 和更新 node；不改写后代路径 |
| delete file/empty directory | 目录只需检查一个直接 child；原子删除节点、child、内容引用并更新 stats |

移动目录还必须验证整个后代的最终深度和路径长度，不可只检查被移动节点。当前实现在 Project 锁内分页遍历项目节点，使用拟替换节点校验有界祖先链；内存只保留一页，不加载整棵树，也不维护 subtree-height 缓存。此冷操作成本为 O(N × depth)，工作量受配置的节点/深度配额约束，并非只扫描受影响子树的索引操作。提交前取消不会修改元数据；更严格的单次操作超时/工作预算仍是后续工作。

保留现有 root、只允许删空目录、不覆盖移动、版本冲突、权限即时校验、close 重试和异常退出不提交语义。所有 `repo.load()` 热路径必须迁移，包括读取 FD 后续检查；只优化 list 不算完成。

## 7. 内存与缓存策略

### 7.1 第一阶段：数据库缓存

数据库是权威来源；热点页/块自动留在内存，冷数据按需加载，进程启动不主动预热全量记录。重启只需正常恢复数据库，不需要恢复应用缓存。

建议在现有 database 配置中接入以下预算概念，不新增另一套 metadata backend 选择器：

| 设置 | 示例起点 | 说明 |
| --- | --- | --- |
| 数据库读缓存 | 64 MiB | RocksDB block cache，需实际接线 |
| 数据库写缓冲 | 32 MiB | RocksDB 的单独预算；不支持相同调节能力的后端明确说明，不假装通用硬限制 |
| 查询页上限 | 128 条 | 与现有目录 API 上限对齐；单值另设最大解码尺寸 |
| 并发冷查询上限 | 16 | 限制临时页和后台工作；复用现有执行机制，不引入连接池模拟缓存 |
| 应用缓存 | 0 MiB | 初期关闭；有证据需要时再启用，例如 16 MiB |

读缓存预算已实现为 `database.max_cache_size_mb`，默认 64 MiB，由 admin/event 共享，见[分配规则与边界](sms-cache-budget-zh.md)。Objects 已实现固定页 128、单记录 8 KiB、内容/列表查询并发 16，不是新增 TOML 字段。其他条目仍是待压测起点，不是性能承诺。避免两项配置控制同一预算；配置错误/不支持不能静默忽略。

总内存需计算读缓存、memtable/写缓冲、索引/filter、后台 compaction、查询页、序列化、应用缓存、ProjectFS 写 buffer、运行时其他状态和 OS page cache。64 MiB 缓存不等于 64 MiB RSS。保留系统余量，结合容器限制、背压和实测设定预算。

### 7.2 第二阶段：可选应用缓存

仅当数据库缓存命中后，反序列化/重复路径解析仍明显占用 CPU 时增加 Moka：

- 按单 Node、Object record、child lookup 缓存不可变值，使用 `Arc` 避免大对象复制；第一版不缓存目录页、完整路径、权限结果或整棵树。
- 设置统一的总字节预算或明确相加的子预算；weigher 计入 key、字符串、集合和对象开销。估重与 Moka 淘汰都是近似，不承诺严格进程上限。
- 启动为空；容量自动淘汰；不缓存错误或权限拒绝，第一版不做负缓存。TTL/TTI 仅用于回收，不作为一致性机制。
- 缓存读、miss 加载/回填、写操作使用相同领域锁。写者先在锁内完成所有相关 cache key 失效，再尝试数据库批次；不主动回填写结果。读者不能在失效与提交之间读取或回填旧值。
- 缓存失效被取消时，数据库写还未开始；原生数据库写一旦开始，执行任务拥有锁直至结果处理完成，不能因客户端取消提前放锁。未知结果走上一节恢复保护。
- ProjectFS 使用既有每 Project 协调；Objects 复用并完善既有生命周期锁。所有 retain/release、pin、consumer 更新和删除入口均需覆盖，不能只保护 HTTP DELETE。
- 并发 miss 在这些锁内合并，或由缓存库的按 key 初始化合并；不再另造无限增长的 singleflight/锁 map。锁记录沿用安全清理机制。

权限、pin、引用关系和版本冲突的修改决策读取权威数据库，不依赖可过期缓存。多 SMS 缓存失效和分布式写协调不在一期内。

### 7.3 SMS 整体可扩展性的内存边界

限制 metadata 缓存不代表整个 SMS 已经有界。进一步治理应区分持久化数据、可重建读模型与不可任意丢弃的活动状态：

| 当前路径 | 已核对的行为 | 目标及约束 |
| --- | --- | --- |
| TaskRegistry | 启动加载全部 task 快照，并保存 Task HashMap 和 endpoint 索引 | 后续将静态详情按需读 KV，热路由只保留必要的活动状态；未命中必须正确回源，不能直接换成 LRU 造成任务“消失” |
| Event replay | `scan_prefix` 获取整个 stream，再排序和截断 limit | 用可排序 seq 索引从 after_seq 开始读取有限页；旧 key 编码先核对/迁移，不假定字符串序等于数字序 |
| Projects / artifacts / Task 列表 | 存在返回完整 Vec 的扫描路径 | 逐一改为有界扫描；外部 API 无分页时需独立设计兼容分页/流式响应，不能仅分批查询后仍在内存拼成全量结果 |
| ProjectFS buffer / FD | 已有单文件、全局 buffer 和 handle 上限 | 保留原配额；不能因引入数据库缓存而重复计算或移除这些保护 |
| Session / Trigger 读模型 | 已有 per-task 和 global 数量限制 | 保留现有保留策略，补充单记录大小检查；数量限制不等于字节限制 |
| Gateway 输出 | 存在 unbounded channel | 后续增加帧大小、每客户端队列字节和总连接预算，明确慢客户端背压/断开语义；不能静默丢弃可靠协议帧 |

这些是后续整体 SMS 扩展工作清单，不是批准本轮 metadata 设计就一并修改协议或调度行为。

规划时可使用以下近似预算模型：

```text
内存需求 =
  全部数据库实例的缓存/写缓冲/索引开销
  + 可选应用缓存
  + 有界并发请求的解码/查询临时数据
  + 活动连接与队列
  + 活动 FD / 写 buffer / 调度状态
  + 后台维护及运行时余量
```

其中查询临时数据同时受“并发数 × 每页条数 × 单条上限”约束；队列同时限制数量和字节。期望历史 metadata 增加时，受控的应用内存不按历史记录数线性增长，但实际数据库索引、后台任务和 OS 内存仍需压测，不能承诺恒定 RSS。活动工作集超出单实例预算时，采用准入限制、排队或明确拒绝，而不是靠淘汰活动写句柄保住进程。

扩展分三步：更多历史记录靠磁盘索引和有界查询；更多并发靠背压、预算和实例容量；多个 SMS 写者才需要共享事务存储或明确分区所有权。OpenDAL 和 Repository 抽象本身不会让本地 KV 自动成为分布式数据库，第三步届时要重新设计条件更新和协调语义。

参考：[TaskRegistry](../src/sms/tasks/registry.rs)、[任务快照](../src/sms/task_repository.rs)、[事件退役](event-transport-retirement-zh.md)、[ProjectFS 句柄预算](../src/sms/project_fs/handles.rs)、[Session/Trigger 上限](../src/sms/session_trigger_store.rs)、[Gateway 输出](../src/sms/gateway.rs)。

## 8. 内容与 Metadata 的提交边界

### 8.1 Objects

Object 记录增加内部 `uploading -> ready -> deleting` 生命周期，不暴露成新用户功能。它用于处理数据库和内容存储不能原子提交的问题。

1. 上传前持久化 uploading 记录，保存稳定 ID、目标内容键和必要 metadata；普通列表和新引用不显示/接受该记录。
2. 写入并确认内容持久化，然后原子发布 ready 记录及更新时间索引。客户端只在 ready 的可靠提交后收到成功。
3. 删除在生命周期锁下检查 ready、pinned、retention 和 active consumers，先可靠提交 deleting，再删除内容，最后删除 metadata/索引。deleting 不接受新消费者、retain 或 pin。
4. 上传/删除中断保留可恢复状态；后台幂等重试删除。不得删除仍在进行的上传，只凭超时/年龄不足以证明失活；需结合当前操作所有权，重启后再核对持久化记录和实际内容。
5. 内容上传成功但 metadata 发布失败，不向用户报告成功；恢复任务根据权威状态处理，不通过旧 sidecar 推断为 ready。公开重试不自动保证创建去重，保留既有接口契约。
6. ref_count 是 retention 语义，消费者是业务依赖；同一生命周期协调下拒绝引用 uploading/deleting 对象。缺失依赖继续允许形成既有的 blocked Task，不把缺失伪装为 ready。Task 新引用先于快照持久化；已释放关系对应的快照仍引用对象时继续保护。回滚清理前先同步并确认快照已不存在。失败/取消可能多保留保护，不声称跨模块已有事务。

### 8.2 ProjectFS

保留现有句柄、上传后发布和 last_commit_id，不引入另一套上传状态机。node 与当前 content_ref 原子切换；活动读版本、上传中句柄和待确认提交仍受 HandleRegistry 保护。GC 不能仅根据 content_ref 缺失删除旧内容。

维护任务分页列举内容，每批查询当前 content_ref，并在同一 Project 协调下核对活动句柄后删除。注册上传保护、最终发布和 GC 的顺序必须覆盖上传与回收竞态；KV 不可读、状态未知或索引不完整时停止清理。不把所有内容 key 或 live set 收集成一个无限增长的 Vec/HashSet。

在线路径依靠原子索引保持不变量；启动检查和完整性巡检按页、按受限祖先链验证，发现损坏时使对应 Project/实例不可用并禁止 GC。可以遍历全部数据，但不能同时把全部数据放进内存；新布局未经验证不得开始服务。

## 9. 布局启用与数据保护

已确认的实现不保留旧代码兼容层，不增加在线双写、sidecar 回退、读请求惰性导入，也不强制实现旧格式导入器。

1. 仅在确认领域 namespace 为空时初始化带版本的 metadata 布局。共享 KV 中其他 Repository 的数据保持不变。
2. 检测到旧节点/sidecar、未知布局版本或索引不完整时，拒绝对应领域启动并禁用其 GC，明确报告原因。不能把不可读 metadata 解释成未 pin 或无引用。
3. 对支持的布局使用有界分页、节点/索引一致性检查及祖先链验证，然后才能提供服务。初始化成功后才能可靠写入激活标记；初始化中断不能暴露部分索引。
4. 不清空、覆盖或静默接管既有 KV 数据、内容对象和 bucket。新部署使用新的空 namespace。复用既有数据需要单独授权的离线迁移和校验流程，其工具实现不在本次交付范围内。
5. 部署切换前停止旧写者，排空或取消句柄与上传，暂停 GC，并保留配套的 metadata/内容备份。新旧版本不支持混跑。
6. 激活后 KV 是唯一 metadata 权威，新上传不创建 sidecar。新格式写入后重启旧程序不等于回滚；恢复配套快照需要明确的运维授权，并确认可能丢失的新写入。

HTTP/RPC/MCP/Wasm 行为及领域隔离保持。仅替换内容客户端时必须保留既有 bucket/key 含义，不意味着允许破坏性重置。ProjectFS 与 Objects 均要求元数据与内容命名空间同时为空才可首次激活，随后分页校验布局/索引；不自动导入旧 sidecar。

## 10. 实施顺序与边界

| 阶段 | 交付 | 完成条件 |
| --- | --- | --- |
| M1：KV 基础 | 原子混合批次、可靠提交、有界扫描、后端缓存配置与能力验证 | Memory/RocksDB 分别通过语义合同；不支持后端明确拒绝 |
| M2：ProjectFS | 持久化目录索引、按需查询、原子修改、有界启动校验与 GC | 所有热路径去除整树加载，原权限/版本/FD 语义保留 |
| M3：Objects | 独立 metadata repository、列表索引、上传/删除恢复和统一生命周期协调 | sidecar 退出权威路径，pin/ref_count/consumers 安全不退化 |
| M4：布局交付 | 空 namespace 初始化、校验、激活、旧布局拒绝与运行指标 | 不完整/不支持的布局不能提供服务或运行 GC，既有数据保持不变 |
| M5：按需优化 | 基于压测判断是否增加 Moka | 测得改善且通过缓存竞态与容量验收，否则不实施 |
| 独立工作：OpenDAL | 替换内容客户端，保留 bucket/key、Range 和持久化语义 | 单独验收、单独发布，不改变 metadata 协议 |
| 后续：SMS 内存治理 | Task 按需读取、事件/列表分页、输出队列背压 | 分领域保持 API/路由语义，证明历史数据增长不要求全量常驻 |

M1-M3 可以分批开发，但依赖新布局的生产入口必须等 M4 完成才能启用。只完成缓存配置不能声称 metadata 统一完成。

优先交付“一套内容适配、一个业务 metadata 权威、按需查询和总内存预算”。不把可选 Moka、全 SMS 改造或旧格式导入工具作为本轮前置条件。删除已替代的驱动，不让 sidecar/内存镜像继续成为并列权威。

不做：更换全部 SMS 数据模型、通用 ORM/查询框架、独立缓存服务器、分布式缓存协议、多 SMS 写者、自动切换 KV 引擎、内容去重、无限文件数或改变 close/append ABI。

## 11. 验收与观测

- 原子性：在 node/child/stats/content_ref 更新中途注入失败，重开只能看到完整旧状态或完整新状态；持久化屏障失败和未知结果不被当作已回滚。
- 持久化：kill 进程后恢复所有已确认提交，未 close 的 buffer 不恢复；区分进程退出验证与真实断电保证，不混称。
- 查询：路径深度固定时 stat 的读取量不随项目总节点数线性增加；list 最多读取一页索引与该页节点，不全量反序列化。大目录、游标边界、同名和反向排序均测试。
- 修改：同名竞争、目录循环、移动后代深度/路径超限、同版本 close、取消与提交、删除后旧 FD、Project 删除及权限撤销保持原意。
- Object 安全：上传确认丢失、deleting 与新 consumer/pin/retain 竞争、重复清理、引用保护，以及 KV metadata 损坏时拒绝继续操作。
- 缓存：读回填与写入竞争、写失败、任务取消、缓存关闭、容量淘汰、重启冷启动和大对象不被复制；淘汰不丢持久化数据。
- 内存：以远大于缓存的数据集压测；测试配置可提高 node 配额，不顺手提高生产默认值。分别测量稳态与并发峰值 RSS、临时页、活动 buffer、数据库缓存/写缓冲和应用缓存估重。
- 布局：拒绝旧 LocalFS/RustFS metadata 且不修改数据；测试缺失字段/内容、初始化中断、未激活启动拒绝、有界校验与明确的回滚边界。
- 指标：数据库读取/提交延迟、实际页/块缓存命中、扫描行数、原子批次错误和未知结果、恢复保护状态、GC 积压、布局校验状态；Moka 启用后增加命中/未命中/淘汰/估重。避免使用 Object/Project ID 作为无限基数标签。

验收报告区分内存 fake、真实 RocksDB、LocalFS 和真实 RustFS；没有运行的后端明确标为未验证。现有测试不禁用，因去除整树加载而变化的测试改为验证相同不变量，而不是删除校验。

## 12. 相关设计

- [ProjectFS 当前设计](./project-filesystem-design-zh.md)
- [ProjectFS 传输契约](./project-filesystem-api-zh.md)
- [Object 安全删除](./object-safe-deletion-design-zh.md)
- [KV 抽象](./kv-abstraction-zh.md)
- [RocksDB 支持](./rocksdb-support-zh.md)

各实现包完成时同步更新上述文档。实现状态与测试验收分别记录，不把功能通过等同于原生缓存/RSS 或断电验证。
