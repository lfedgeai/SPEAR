# ProjectFS 索引元数据

[English](project-filesystem-indexes-en.md)

## 布局

ProjectFS 使用现有共享业务 KV，不新增数据库或应用层 metadata 缓存。
`project:fs:layout = distributed-write-v1` 激活独立命名空间。节点、目录项、节点计数和
当前内容引用通过同一个有界原子批次发布。访问设置使用相同提交机制。

- `project:fs:node:<project>:<id>`：权威 JSON 节点，最大 8 KiB。
- `project:fs:child:<project>:<parent>:<name>`：节点 ID，按校验后的名称排序。
- `project:fs:stats:<project>`：JSON 节点计数；空项目不保留此记录。
- `project:fs:content_ref:<project>:<content>`：当前节点 ID。

旧 `indexed-v1` 标记会被拒绝，元数据与内容保持不变，不自动迁移或兼容。
保留默认 4096 节点配额。不自动接管旧节点、设置或索引命名空间。缺少标记时，
ProjectFS 元数据与内容命名空间必须同时为空才允许初始化。内容预检使用惰性枚举，
遇到首个非目录条目立即拒绝，不写入标记也不删除文件。已激活布局允许带已有内容
重启，包括留给正常 GC 处理的无引用版本。未知布局和不一致索引导致服务
启动失败，因此维护任务不会在部分初始化数据上运行。不修改其他仓储或 Objects
内容。已有部署需要明确授权的离线迁移或新命名空间；本次既不提供在线兼容分支，
也不执行数据清空。

## 查询与内存

路径解析每一级读取一个目录索引和一个节点。文件读取按 ID 检查当前节点，
内容仍使用句柄固定的原版本。列目录最多读取 `limit + 1` 个子项，保留默认 64、
最多 128 项和排他名称游标。
领域协调现会先发现路径、加锁复验，再执行最终查询；
这些仍是点读取，不随 Project 内无关节点数量增长。

启动以每页 128 项校验命名空间，检查双向索引、祖先、计数与内容引用。
目录移动仅通过有界子项页校验受守卫保护的子树，是 O(子树节点数 × depth)
冷操作，不是常数时间操作。它不会重写后代节点。

GC 流式枚举 OpenDAL 条目，不收集全部项目 ID、内容键或存活节点。
逐项获取 membership 及内容 ID 守卫，再检查内容引用索引、持久化会话 pin 和有界活动句柄。
持久化 `DELETING` 后释放守卫，再执行远端 DELETE；晚到上传由后续 inventory 回收，
已认领 ID 不允许新 pin 或发布。会话过期只能通过原子终态转换移除 pin。
写缓冲仅由 Spearlet 持有，SMS 不再保留，且不作为缓存条目淘汰。会话索引、重启校验、配额及未完成协议见
[P2 基础](project-filesystem-distributed-write-zh.md#20-p2-会话与-gc-基础)。

## 提交与恢复

只支持单 SMS 写者。领域锁覆盖校验和提交；owned guard 移入提交任务，
即使等待的请求取消，任务仍完成原生原子操作。这不提供跨存储事务或 CAS。
Project Mutex 已替换为按资源的守卫与领域专用批次，
参见 [P1 协调记录](project-filesystem-distributed-write-zh.md#19-p1-领域协调记录)。

提交确认未知时，后续元数据访问或提交之前必须成功执行 KV 持久化屏障。
屏障失败则保持仓储不可用并停止 GC。CommitWrite 重试返回会话保存的历史提交结果，
不会重复追加。内容先上传再发布 metadata；上传失败不会发布。
确认 metadata 后才允许回收未引用内容。

RocksDB 使用同步 WAL 的原子 WriteBatch。Memory 在单锁内发布原子批次，但保持易失。Sled/evmap 已移除。

> 当前存储实现已收敛为 RocksDB（持久化）和 Memory（易失）。本文涉及 Sled/evmap、旧工厂和旧环境变量的内容仅作历史记录，不再是可执行配置。当前命令、数据保护和验收边界见[后端清理说明](storage-backend-cleanup-zh.md)。

## 历史验证说明

Rust 定向回归通过 93 项测试。正式功能报告包含 184 项去重的历史及当前用例，
其中本轮新增或修改 22 项，全部通过。测试保留原有路径、类型、循环、深度、
二进制追加、重启、权限、句柄和 GC 契约，并新增取消安全提交、取消 close 重试、
旧布局拒绝、原子拒绝及反向索引损坏检查。
随后追加的启动安全回归暴露了空元数据配已有内容仍可激活的问题。
初测 62 项通过、一项失败；补上内容预检后，63 项筛选后的 Rust 测试全部通过。
后续正式功能报告含 186 项去重通过用例，其中新增两项激活测试。
这轮筛选复测不替代前述较大的受影响测试集数量。
修正启动后的隔离真实后端验收也保留了早期提到 Sled 和 evmap 的记录。
这些名称现在仅代表迁移历史，不描述当前后端集合。
完整 `make test` 已以退出码 0 完成：WasmEdge 通过 965 项库测试，Wasmi 通过
977 项，两套引擎均完成集成测试，Web Admin 通过 235 项、Console 通过 52 项。
没有出现编译器 warning/error 诊断。既有外部 AI 测试报告缺少配置/凭证，
普通 testcontainers E2E 仍为 ignored，不能将它们算作真实服务验收通过。
本次没有禁用测试。修正前的完整测试在编译阶段主动中止，不计为通过。

请求四项目录页时，16/512 个节点的数据集返回容量均为 8；列目录读取五个节点，
stat 读取一个节点，不扫描全部元数据。Memory KV 在 64/4096 项数据集下的 range
容量均为 4。这些测量返回容量，不代表临时分配峰值。

更早阶段还记录过独立的 Sled 启动分配测量。该测量现在只作为迁移历史保留，
不再描述当前 RocksDB + Memory 后端集合。

最终分配审计共 13 项候选：实测两项，仅标量处理而不适用一项，记录的预算结束时
仍有十项待验证。功能报告发布不代表该审计完整通过。ProjectFS 未跟踪源码并未
全部出现在工具自动候选列表中。

参见[仓储](../src/sms/project_fs/repository.rs)、
[布局校验](../src/sms/project_fs/repository/layout.rs)、
[提交](../src/sms/project_fs/repository/publication.rs)和
[整体迁移设计](metadata-storage-cache-design-zh.md)。

## 当前职责与验证

前述测量保持迁移历史性质。B5-B7 不改变 RocksDB 键 schema，也不引入第二个元数据权威。仓储查询、命名空间修改、会话和保护共享 [publication](../src/sms/project_fs/repository/publication.rs)及其恢复屏障，原生 KV 访问集中于该模块。原子 WriteBatch 不是 compare-and-swap，发布前置条件仍依赖领域 guards 和持锁重读。

[架构检查](../tests/common/project_fs_layers.rs)约束这一职责归属。当前 [B7 总账](project-filesystem-acceptance-2027-01-02-zh.md)分别记录完整回归、真实重启验收和覆盖率；这些结果不抹去上方历史分配审计，也不代表尚未实现的墓碑压缩已获验证。
