# Task 删除与观测更新

[English](task-lifecycle-use-case-en.md) · [路线图](architecture-modularity-roadmap-zh.md)

## 边界

[TaskLifecycle](../src/sms/tasks/lifecycle.rs) 负责删除请求、删除完成和观测状态/结果更新。它接收已有 Task 协作者、Project 成员关系、实例/执行索引、分配和 Mailbox 句柄，不依赖整个 `SmsServiceImpl`。请求、收尾和观测分别位于小模块中。RPC 转换输入并映射类型化结果；周期对账调用同一个完成入口。不保留兼容转发实现，也不引入通用生命周期框架。

## 顺序

**当前名称：** `TaskRegistry` 保存 Task 记录和 endpoint 占用关系，不是事件 projector。P1.3 已删除旧称 `TaskProjection`、旧 `TaskService` 别名及模块入口。[查询边界](task-query-boundaries-zh.md)说明私有字段和具体用例；写入顺序与持久化格式不变。

1. 删除请求持有 Project 成员锁和 Task registry 锁，读取当前持久快照，记录 `Deleting`、零期望副本、原因/时间及可选 force 元数据。
2. 移除期望分配并尝试主动收尾。force 不绕过活跃实例保护。
3. 完成操作在收口 running execution **之前**检查删除意图。正常 Task 返回 `NotDeleting`，不触碰 execution；执行收口后，仍新鲜的活跃实例使删除保持 pending。
4. 写入 `task:deletion_cleanup:{id}`，删除 endpoint/快照，调用 KV `sync`，随后才允许释放 Object consumer 保护。
5. 删除 registry 并释放 consumer。快照持久删除后只向前清理：consumer 释放失败不会恢复 Task。
6. 删除运行态、将 Task Mailbox 标记为孤立并移除分配。所有清理成功后才删除清理标记。

周期循环同时重试持久化 Deleting 快照和快照已缺失的清理标记。重复请求/完成保持幂等。快照部分删除或持久化屏障失败时保留 consumer 保护，并尝试恢复快照/endpoint。恢复失败明确返回错误，不宣称回滚成功。这是顺序写入与补偿，不是跨仓储事务。

Pending 删除意图和注册一样使用普通快照写入；显式 `sync` 保证属于最终收尾，不代表每个请求确认都具备断电持久性。Memory 存储仍是易失的。

consumer 释放可能部分提交或结果不确定。快照缺失的持久化屏障保证之后删除对象是安全的；未完成清理由标记继续追踪。Released 历史仍保留。不自动删除 Object 内容、用户数据库、bucket、volume 或历史 cursor。

## 观测与所有权

状态/结果请求传入字段补丁，而不是先前读出的 Task。worker 先获得共享 registry 锁，再读取当前快照并更新。不存在的 Task 保持不存在，Deleting 状态不会回退，结果 URI 继续去重。正时间戳原样使用，非正值使用当前时间；不新增 status-version 排序语义。

观测更新和删除请求不再单独刷新依赖就绪状态。注册、正常分配对账和 endpoint 解析仍负责依赖刷新。删除对账分支直接移除分配，不再重复验证依赖。

每个已启动操作使用独立 Tokio worker。调用方取消不会中断写入或补偿；Project 成员锁覆盖权威修改。这不是进程退出 drain 保证，进程级所有权/join 仍属于 P4。既有单 SMS 存储 owner 和实例新鲜度规则不变。

## 响应

- Delete 成功表示请求已接受；返回 Task 表示删除仍在进行。
- Complete 成功表示已删除/此前已删除；存在活跃实例或没有删除意图时返回 `success=false`。
- Unregister 改用相同的运行态安全删除流程。删除未完成时返回 `success=false`，不再绕过活跃实例检查。
- 存储/worker 失败映射为领域协议错误。删除意图持久化成功后，即使主动收尾失败，删除请求仍视为已接受。
- Task 缺失但仍有活跃实例时，不宣称清理已完成。

## 验证

[独立生命周期测试](../src/sms/tasks/lifecycle/tests.rs) 使用真实协作者，在存储边界注入故障，覆盖删除意图检查、幂等、迟到观测、结果合并、部分删除、sync 失败、consumer 释放重试，以及取消后仍持锁。[既有 RPC 测试](../src/sms/task_status_test.rs) 覆盖活跃实例、执行收口、synthetic instance 清理、重启和周期补偿。资源测试区分标识符实际长度与 String 预留容量，不代表进程整体内存上限。

定向验证通过 292 条 Rust 测试和 130 条继承前端测试。正式报告登记 392 条不同的继承/新增用例，其中本轮新增 10 条、修改 4 条。首次运行发现新 worker 使三条资源测试的计量前提失效；隔离构造器后台循环并预热实际 RPC 后通过，没有放宽精确分配量或响应断言。未测量行覆盖率。

完整 `make test` 也成功完成：WasmEdge（1,071 条库测试）、Wasmi（1,075 条库测试）、各自集成测试、Web Admin（242 条）和 Console（52 条）。每个引擎均保留一条原有 ignored 集成测试。混合命令的 warm-run 包装器在命令退出码为零时仍报告 `WARM_RUN_EVIDENCE_MISSING`，因此该执行不作为正式用例证据。正式报告使用有效的分语言执行；修正将生产文件误归为测试输入的目录声明后，相同的 292 条 Rust 测试再次通过，报告已成功发布。

最终资源扫描器报告 `20 项 / 6 项 measured / 0 项 excluded / 14 项 pending`。其中三项计数来自与本轮位置不匹配的历史 ID，因此只确认删除/状态/结果三个位置的本轮有效观测；其余位置未在资源预算内完成，不能宣称整份工作区资源验证完成。P1.3 查询封装和字段可见性另见查询边界文档。
