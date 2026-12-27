# 共享内容存储

> 当前存储实现已收敛为 RocksDB（持久化）和 Memory（易失）。本文涉及 Sled/evmap、旧工厂和旧环境变量的内容仅作历史记录，不再是可执行配置。当前命令、数据保护和验收边界见[后端清理说明](storage-backend-cleanup-zh.md)。

## 职责

[ContentStore](../src/storage/content.rs) 使用 OpenDAL 0.55 访问不可变字节。
ProjectFS 的 LocalFS 和 S3 兼容 RustFS 已接入此适配器。元数据、
权限、文件描述符和版本发布仍由领域服务负责。
Objects 现已使用同一适配器，KV 是 metadata 权威，不再使用 sidecar。
生命周期及验证详情见 [Objects 存储](objects-storage-zh.md)。

## Objects 实例归属

SMS 仅创建一次 Objects 存储。gRPC 保留运行时句柄，HTTP Gateway 和
Web Admin 接收同一 `SharedBlobStore` 的克隆。两个 HTTP listener 均不再
打开另一份后端。现有对象消费者仓储继续由三个入口共享；pin、保留引用及
消费者删除检查现已共用领域写锁和持久化恢复屏障。

测试检查运行时及 listener 的指针身份，保留 session/stream 共享断言，
并通过 HTTP 路由读删注入的临时存储中的对象。固定对象的删除必须继续失败，
配置中另一个根目录必须保持未使用。
运行时、HTTP 和 Admin 的回归模块使用标准子模块文件
（[运行时](../src/sms/service/shared_state_tests.rs)、
[HTTP](../src/sms/http_gateway/tests.rs)、
[Admin](../src/sms/web_admin/shared_store_tests.rs)），不使用 `#[path]` 覆盖路径。
Rust 定向回归通过 55 项测试及三次子进程执行。功能报告包含 164 项去重的
历史及当前用例，其中本次新增两项、增强两项，全部通过。这些是功能测试
数量，不是覆盖率百分比，也不是启动分配的实测结果。

## 持久化与隔离

本地写入使用 OpenDAL 的暂存后重命名机制，再同步最终文件及父目录，
完成后才报告成功。领域代码只在内容写入成功后发布元数据。
ProjectFS 取消未提交的写句柄；Objects 发布任务拥有锁，调用方取消后仍可能完成。
ProjectFS 回收自身无引用内容；Objects 仅恢复明确的 pending 记录。
这不构成跨 KV 和内容存储的事务。

配置的 S3 root 是命名空间边界。领域键仍为
ProjectFS 的 `<project>/content/<content-id>` 与 Objects S3 的 `blobs/<uuid>`
（Objects LocalFS 为 `uuid`）。键必须为相对路径，不允许空路径段、
点路径段、反斜杠或 NUL。此适配器不负责创建 bucket。
S3 使用 OpenDAL 凭据链或 Objects 显式成对凭据，HTTP endpoint 必须允许。
Objects 保留路径/虚拟主机寻址及配置的连接/操作超时，AWS SDK 负责建桶。

## 范围读取

读取要求精确的 offset 和 length。适配器拒绝算术溢出及超过 16 MiB 的
单次读取。ProjectFS 根据固定版本的文件大小裁剪范围，单次读取已经
限制为最多 64 KiB，append 初始化同样分块执行。
零长度读取直接返回空字节，不打开内容。

S3 范围响应必须为 206，Content-Range 必须与请求完全一致，
总大小必须为大于末尾请求字节位置的数字，Content-Length 必须符合预期。
服务器忽略 Range 时，在消费正文前拒绝响应；流错误和内容不完整会向上传递。
普通错误状态保留给 OpenDAL 后端映射。

返回缓冲按请求范围分配，不按整个对象大小分配。
ProjectFS S3 操作超时为 30 秒；Objects 使用配置的超时。
两者每个 operator 的并发上限均为 32。
这些并不是进程 RSS 上限，也不等于计划中的全局元数据内存预算。
此层的枚举为惰性读取。[索引化 ProjectFS GC](project-filesystem-indexes-zh.md)
现已流式处理内容候选并按键检查当前引用，不收集全部项目标识、内容键或元数据树。

## 验证

[内容测试](../src/storage/content/tests.rs)覆盖本地重开、精确二进制范围、
非法键、读取上限、命名空间隔离、返回缓冲容量以及 HTTP 范围校验。
既有 ProjectFS 测试继续验证 close、append、权限、固定版本读者和回收行为。
HTTP transport fixture 只验证协议行为，不能替代独立的 Docker RustFS 验收测试。

既有[真实后端验收](project-filesystem-validation-zh.md)也已在此 OpenDAL
适配器上通过：Sled、evmap 和隔离 RustFS 三个用例均实际执行成功，
其中包含普通单测默认忽略的 S3 用例。RustFS 验证完整二进制追加、
GC 期间的固定旧版本、close 前不上传，以及无关 Objects 类哨兵对象不变。
这确认的是 ProjectFS 内容路径，不代表 Objects 验收、
断电持久性或原生缓存/RSS 边界已经验证。

共享实例改动后的完整 `make test` 也已成功退出：WasmEdge 执行 955 项库测试，
Wasmi 执行 967 项，两者集成测试均完成，Web Admin 235 项及 Console 52 项
测试通过。外部服务测试保留既有环境条件及 ignore 限制，不代表所有真实 AI
provider 均已执行。没有屏蔽既有测试或警告。
后续 ProjectFS 索引改动已移除仅被测试调用的旧 `ProjectFileSystem::abort_owner`
辅助方法，对应测试改为验证生产 RPC 清理路径。此前共享实例包的分配审计仍未完成：
23 项候选，实测零项，不适用一项，22 项待验证。当前索引验证及其独立资源测量
记录在[索引实现说明](project-filesystem-indexes-zh.md)中。
