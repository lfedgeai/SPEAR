# Task 删除验证报告

日期：2026-12-15。[英文版](task-deletion-validation-en.md)。

## 范围

- Crate：`spear-next`，仓库根目录，Rust 2021 / rustc 1.91.1 / Tokio。
- 业务目标：[task_rpc.rs](../src/sms/task_rpc.rs) 中的
  `SmsServiceImpl::delete_task`、`update_task_status` 和 `complete_task_deletion_inner`。
- 本次修复仅修改 [task_status_test.rs](../src/sms/task_status_test.rs) 与文档；
  不修改业务逻辑、依赖、guest ABI 或 samples 行为。

## 缺陷分析

原状态保护测试没有注册活跃实例，因此 `DeleteTask` 正确地完成了 eager 删除，
随后的 runtime 上报返回 `Task not found`。
此时仍期望成功更新一个存在的 `deleting` 任务，是测试前置条件过时，
并非业务实现有缺陷的证据。

修复是在请求删除前注册 running 实例，保留原有“runtime 上报不能将删除中的任务
改为其他状态”的断言。本次限定范围内未确认新的业务实现缺陷。

## 用例

强化两项既有测试，没有删除、禁用或忽略任何测试。

| 测试 | 断言 |
|---|---|
| `test_deleting_task_preserves_status_on_runtime_updates` | 活跃实例使删除保持待完成；registered/inactive 上报成功但保留 `Deleting`、删除时间/原因和 force 元数据；持久化快照与响应一致；最终删除等待实例移除，随后移除快照 |
| `delete_task_eagerly_completes_when_no_active_instances` | eager 删除成功；后续 registered/inactive 上报返回失败、`Task not found` 且不携带任务；任务查询与 endpoint 解析均保持不存在 |

两项测试沿用内存服务夹具，调用真实服务方法，不 mock 被测方法。
契约见[删除流程说明](task-api-refactor-zh.md)。

## 验证结果

在仓库根目录执行：

```bash
cargo test -p spear-next --lib sms::task_status_test:: -- --test-threads=1
cargo test -p spear-next --lib -- --test-threads=1
cargo test -p spear-next --no-default-features --features wasmedge --lib -- --test-threads=1
```

| 轮次 | 结果 | 处置 |
|---|---|---|
| 第 1 轮 | 新增断言编译失败：实例响应字段为 `accepted`，而非 `success` | 修正字段名，并增加存储时间戳检查 |
| 第 2 轮 | 15 项定向测试通过，退出码 0 | 已复核断言，原删除状态保护目标未弱化 |
| 扩展回归 | Wasmi 860 项、WasmEdge 848 项通过，均退出码 0，无失败或忽略项 | 全部通过 |

格式与限定范围的空白校验通过。规定的 `utree flush` 已成功执行。
未统计或宣称覆盖率百分比。[异步重构状态](ai-async-invocation-proposal-zh.md) 中的
43 项 AI 集成契约是上一轮验证结果，本次仅修复测试，未重复执行这些集成契约。

## 部署边界

此前因可用空间仅约 11 GiB 而暂缓构建。用户清理磁盘后，可用空间约为 87 GiB，
已恢复隔离的 Wasmi 镜像构建。Compose 项目为 `spear-acceptance-ayifhx`，
使用独立镜像标签、数据卷和端口（Web Admin：28082）。
Spearlet 构建目标包含 Node，不包含 llama.cpp。两个镜像均已构建并启动。
RustFS、SMS 重启后的凭据持久化、eager 任务删除均通过。
部署的 backend 检查暴露运行时 hosting 投影缺陷。
修复后 SMS 已重建，5 类 backend 与真实同步 chat guest 均通过验收，
guest 任务删除也成功收敛。

现有四容器服务未被修改，助手未执行缓存清理。
不将旧容器作为当前源码的验收证据。后续两项真实厂商文件 ASR 测试均通过、未跳过，
该结果独立于 Docker。详见最新的 [AI 验收状态](ai-async-invocation-proposal-zh.md)。
浏览器模板检查已通过。当前部署范围与剩余检查见[部署验证记录](ai-deployment-validation-zh.md)。
