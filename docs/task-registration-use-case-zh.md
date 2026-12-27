# Task 注册用例

[English](task-registration-use-case-en.md) · [实施路线](architecture-modularity-roadmap-zh.md)

## 模块边界

Task 试点将注册操作提取到 [sms/tasks](../src/sms/tasks/mod.rs)。`NewTask` 只携带调用方可控字段；创建规则生成身份与生命周期值、规范化 endpoint，并物化 MCP 默认值。`RegisterTask` 接收共享的 Project 仓储、Task 登记表、快照仓储、Object consumer 仓储及 `TaskPlacement`。必要写入保留为私有组件。字段私有，不创建第二套存储或万能依赖容器。

[Task RPC](../src/sms/task_rpc.rs) 负责输入转换、调用应用用例及映射结果。`RegisterTask` 通过 [TaskPlacement](../src/sms/tasks/placement.rs) 执行提交后对账，周期对账也使用同一实现。[PlacementPlanner](../src/sms/placement/planner.rs) 显式持有节点、资源、惩罚状态及实例索引依赖，不接收 `SmsServiceImpl`。[装配模块](../src/sms/service/task_application.rs) 仅克隆现有句柄。P1.1 的注册适配边界已实现；删除现在由独立[生命周期用例](task-lifecycle-use-case-zh.md)负责，P1.3 访问边界见查询契约。

注册用例不依赖 tonic，测试无需启动 SMS 服务器或后台循环。具体分配协作者保留已有的带超时 gRPC 通知实现。仍复用 protobuf Task 数据和现有 `SmsError`，并非完整的领域模型或存储错误迁移。

**当前名称：** `TaskRegistry` 保存 Task 记录和 endpoint 占用关系，不是事件 projector。P1.3 已删除旧称 `TaskProjection`、旧 `TaskService` 别名及模块入口。[查询边界](task-query-boundaries-zh.md)说明私有字段和具体用例；写入顺序与持久化格式不变。

## 顺序与所有权

1. 构造并校验创建输入。
2. 获取共享 Project membership 读锁，确认 Project 存在。
3. 获取共享 Task registry 写锁。
4. 注册暂存登记表，检查 endpoint 归属。
5. 先写 Object consumer 保护，再写 Task 快照。
6. 使用现有仓储写 Task 快照和 endpoint 索引。
7. 失败时移除暂存登记表，保留已写入的 Object 保护。
8. 写入或补偿完成后才释放两把锁。
9. 刷新一次运行态，使用该结果规划分配，提交分配后发送尽力提示。派生持久化或分配失败不撤销注册。

Project 删除独占同一 membership 锁并检查持久快照。注册先完成时，删除看到 Task 后拒绝；删除先完成时，注册查不到 Project。Object 同步在 registry 锁内使用已有 lifecycle 锁，保持现有锁顺序，不新增全局协调器。

独立 Tokio worker 在写入和补偿期间持有两把 owned guard。请求被丢弃或超时，不会取消已开始的提交。取消不等于回滚，重试也不保证 exactly-once：每次尝试生成新的 Task ID。worker 尚未由进程 shutdown owner 统一等待，进程终止不属于此保证范围。

提交后的刷新在必要写入 worker 和锁之外等待。请求取消可能打断刷新，周期对账负责补齐。依赖阻塞的 Task 仍注册成功，但没有分配。派生运行态持久化失败时，分配仍使用刚校验的内存结果。直接调用分配对账时，零副本或 Deleting 任务会刷新运行态但没有目标分配；生命周期删除分支直接移除分配，不重复验证依赖。

## 失败契约

| 失败位置 | 登记表 | 持久状态 |
| --- | --- | --- |
| 非法输入、Project 缺失、endpoint 重复 | 原状态不变 | 无新的注册写入 |
| consumer 写入失败 | 移除新登记表 | 保留部分保护，不尝试快照写入 |
| 快照写入失败 | 移除新登记表 | 保留保护，快照可能已存在 |
| 快照后 endpoint 索引写入失败 | 移除新登记表 | 保留快照及保护，endpoint 索引可能缺失 |
| 登记表补偿或 worker 失败 | 返回协议 Internal 错误 | 不承诺全部成功或全部回滚 |
| 成功后的派生刷新失败 | 已注册 | 不撤销必要注册，周期对账补齐派生状态 |

快照与 endpoint 写入**不是跨键原子事务**。此次抽取保留对不确定或部分落盘的保守保护，不负责修复缺失的 endpoint 索引，也不静默删除持久快照。RocksDB 重启测试验证显式同步后的写入与重开，不证明每个注册确认都具备掉电持久性。Memory 仍为易失存储。不删除存储布局、用户数据、游标或卷。

单条 Object consumer 关系的两个键已使用原子批次：任一键被拒绝则两个键都不写入。但确认丢失仍可能留下已提交的保护。这与顺序写入的 Task 快照/endpoint 不同，测试故障夹具也保留此契约。

## 对外细节

- 成功响应使用与快照、登记表一致的去空白、小写 endpoint。
- 未指定 MCP 策略时默认启用 `core`；显式 false、空列表及指定选择原样保留。
- 零副本转换为一，unknown 调度策略转换为 spread；不新增调度枚举校验。
- Project 查询现在返回 `SmsError`。gRPC 状态码仍为 InvalidArgument、NotFound 或 Internal；错误文案使用既有领域前缀，包括 `Invalid request:`、`Not found:` 和 `Serialization error:`。
- consumer/快照拒绝仍使用注册响应的 `success=false`；Project 查询失败仍为协议错误。

## 验证范围

[独立测试](../src/sms/tasks/registration/tests.rs) 覆盖字段映射、规范化默认值、显式策略、非法输入、endpoint 归属及无分配的集合所有权移动。[持久化测试](../src/sms/tasks/registration/tests/persistence.rs) 在两个 consumer 键、快照和 endpoint 写入处注入故障，验证请求取消时锁保持、两种 Project 删除顺序及真实 RocksDB 重开。既有 Project RPC 测试验证实际删除适配器。资源测量仅统计请求映射中的 Rust 分配，不代表进程 RSS 或原生存储分配。

[应用测试](../src/sms/tasks/registration/tests/application.rs) 验证真实提交后协作者、运行态持久化失败、依赖阻塞、分配失败后对账恢复、必要写入失败不触发派生刷新，以及刷新暂停期间权威写锁已释放。[规划测试](../src/sms/placement/planner/tests.rs) 在实例数量跨越分页边界时保持一个不同节点，并在单个可用节点上改变副本数，验证 map 容量不随实例或副本总量增长。

[构造器测试](../src/sms/service/shared_state_tests.rs) 还验证注入 registry 的身份、内容及容量在装配后保留，包括未使用的预留容量。这是共享容器契约，不代表构造器总分配量的上限。

[RPC 资源测试](../src/sms/tasks/registration/tests/rpc_resources.rs) 对状态与结果更新使用长度固定、底层容量不同的缺失 Task 标识符，此类分支测量不代表成功更新路径的资源上限。删除重试夹具在显式 RPC 测试前结束启动运行时，并断言持久 Deleting 前提；独立周期对账测试保留后台循环。RocksDB 负载在有超时上限的刷盘/压缩队列完成后比较空闲 RSS，仍记录等待前 RSS、峰值及活跃压缩数。缓存、memtable 和 56 MiB 增长上限均不变。这修正了采样前提，但不能据此解释所有历史 RSS 波动。

收尾批次通过 282 项定向 Rust 用例及 130 项继承前端用例。完整 `make test` 也成功完成 WasmEdge、Wasmi、Admin（242 项）与 Console（52 项）；外部 live 测试保留原有环境开关。混合命令证据包装器因缺少 `test/build/vet_result` 标记拒绝这次成功的 make 执行，因此正式报告仅使用有效的分语言执行。未测量行覆盖率百分比。积累资源账本共 45 个位置：已测量 8 项，无排除项，生成预算结束后仍有 37 个历史位置待补测，不能视为工作区资源验证全部完成。
