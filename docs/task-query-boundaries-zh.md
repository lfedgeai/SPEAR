# Task 查询与状态边界

[English](task-query-boundaries-en.md) · [路线图](architecture-modularity-roadmap-zh.md)

## 职责

- [TaskRegistry](../src/sms/tasks/registry.rs) 保存内存 Task 记录和 endpoint 索引，处理占用检查与启动恢复。旧称为 `TaskProjection`；旧 `TaskService` 类型别名及旧模块入口已删除，协议生成的 service 不受影响。它不是事件 projector，也不是有容量上限或淘汰策略的缓存。
- [TaskRepository](../src/sms/task_repository.rs) 保存 Task 当前记录、endpoint 索引与删除清理标记，不保存历史版本。统一为一个基于 KV 的具体类型，取代旧 `KvTaskRepository` 名称与 `TaskSnapshotRepository` 别名，不增加 trait 或包装层。仓储句柄使用 `task_repository`，已有 `task:snapshot:`、`task:endpoint:`、`task:deletion_cleanup:` 键及 protobuf 编码保持不变。
- [TaskQueries](../src/sms/tasks/queries.rs) 集中列表、详情和 endpoint 解析的业务查询，不返回 map、锁或仓储句柄。[查询过滤](../src/sms/tasks/query_filter.rs) 复用原有过滤、排序和分页规则。
- [TaskDomainContext](../src/sms/tasks/domain.rs) 移入 Task 模块，可写字段仅在该模块内可见。装配入口返回具体注册、生命周期及查询用例；不引入通用依赖容器。对象引用保护仍是跨业务共享的独立能力。

## 查询契约

列表和详情读取持久快照，不把暂存 registry 记录当作已持久化 Task。项目过滤先于计数、排序和分页。列表和详情复用已有的派生就绪状态，缺失时校验并尽力保存；endpoint 解析始终重新校验依赖。匹配 endpoint 不等于可路由，Deleting 或依赖阻塞仍不可路由。

存储错误不降级为不存在或空列表。用例返回类型化查询错误，[协议映射](../src/sms/tasks/transport.rs) 保留既有状态码和错误文案。RPC 只转换参数、调用用例并映射结果，不再持有查询编排规则。

后台分配对账和 Project 删除通过查询接口读取持久快照；running-execution 对账保留“先持久快照，缺失时再查 registry”的既有回退语义，内部锁不通过 Task 上下文暴露。

## 写入与所有权

注册和删除仍共享同一 registry 锁与 Project 成员锁。[注册契约](task-registration-use-case-zh.md)及[删除契约](task-lifecycle-use-case-zh.md)不变。启动装配保留创建状态、恢复引用保护和内存记录的权限；测试专用访问器仅在 `cfg(test)` 下提供，不进入生产构建。

清理 registry 中无生产调用的心跳与生命周期迁移方法；列表和端点检查辅助仅保留在测试构建中，用于验证补偿和索引契约。删除意图和完成检查统一由 `TaskLifecycle` 承担，登记表只保存记录与索引。底层仓储的全仓可见性、KV 错误归属和进程 shutdown owner 不在本批解决范围；此处不宣称所有 SMS 仓储均已封装。

## 验证

[仓储命名回归测试](../tests/task_repository_contract_tests.rs)验证公开具体类型通过同一 KV 共享记录、覆盖更新而非保存历史版本、维护 endpoint 索引、保留原始键与 protobuf 字节，以及删除时移除记录。既有测试保留原断言，仅更新类型与字段名；适配层边界测试继续要求仓储访问限制在模块内部。

本次命名调整通过 347 条定向 Rust 用例（331 条库测试、15 条 KV 集成测试及新增的仓储契约测试）和 130 条继承前端用例。保留一条既有 Docker/RustFS ignored 测试。改动文件格式和文档链接检查通过，未重跑完整 `make test`，未测量覆盖率。两项继承缺陷均已实际复验。正式发布对生产代码/内联测试混合文件返回 `INPUT_UNBOUND`，不宣称已生成正式报告。资源扫描原始计数为 `30 项 / 3 measured / 0 excluded / 27 pending`；历史 ID 冲突意味着这三个计数不等于三个当前位置均已验证。具名 mailbox upsert 测试仍测得 `689/689` 字节，但本次更名不证明更大范围的内存上限。

### P1.3 查询抽取结果

以下结果属于此前的查询抽取批次，不作为后续仓储更名的验证结果。

[查询测试](../src/sms/tasks/queries/tests.rs)覆盖持久快照与暂存内存记录的区别、项目分页、就绪状态复用与刷新、非法 endpoint、损坏快照错误传播和适配边界。保留注册补偿、endpoint 占用、删除幂等、取消持锁与重启恢复等既有测试。资源验证沿用独立的分配量观测，不以重命名或功能测试通过证明整仓资源上限。

本批定向验证通过 313 条 Rust 用例和 130 条继承前端用例。新增 7 条查询/边界测试及 2 条资源测试；另有命名迁移和夹具访问调整，不等同于全部新增业务测试。未测量行覆盖率。最初两条就绪状态测试误将“不指定 executable”当作阻塞条件；改为显式引用缺失对象后，按原断言通过，生产就绪语义未变。

首次 `make test` 完成 WasmEdge 验收（1080 条库测试及集成测试），并通过 Wasmi 1084 条库测试，随后因 Wasmi 集成测试可执行文件不存在而中断。重新构建后已恢复该文件，完整 `make test-wasmi RUN_WEB_TESTS=0` 通过，包括集成及 doc-test 目标。独立 `make test-web` 通过 Admin 242 和 Console 52 条测试。这些是已完成的分项验收，不宣称首次 `make test` 成功退出。保留既有 ignored 测试与真实服务环境门控；门控跳过的检查不代表已验证真实服务调用。不将前一批完整测试结果作为当前代码的验收证据。

格式化后的最终定向执行已通过。正式报告发布仍被 runner 对生产代码/内联测试混合文件的归类校验阻塞：将 registry 和 mailbox 文件声明为测试时返回 `INPUT_UNBOUND`，绑定为源码时返回 `TEST_UNBOUND`。完整用例映射及不可变日志均已保留，不删除或削弱测试，也不宣称发布成功。本批没有发布正式 `test_report.json` 或 `ut_test_report.md`。

资源扫描原始计数为 `44 项 / 6 measured / 1 excluded / 37 pending`。其中两项沿用的历史 ID 与当前位置不匹配，不作为该位置的测量证据；另两项只覆盖较大代码段中的特定分支。两项新增位置观测为快照写入 `689/689` 字节、running-execution 对账 `4750/4750` 字节。唯一排除项仅包含模块声明；其余未开始位置仍待补测，不能据此宣称全仓内存上限已验证。
