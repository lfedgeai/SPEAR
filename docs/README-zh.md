# 文档目录

本目录包含项目文档，记录了项目开发过程中的重要变更、解决方案和配置说明。

## 从这里开始

如果你是第一次接触 SPEAR，建议先看下面这些文档：

- **[../README.zh.md](../README.zh.md)** - 仓库级概览、架构说明，以及 Docker Compose 的 HTTP / HTTPS 快速上手
- **[当前模块职责](module-owners-zh.md)** - 业务规则改在哪里、停机由谁负责、各边界靠哪些测试保护
- **[web-admin-overview-zh.md](./web-admin-overview-zh.md)** - Web Admin 可以做什么
- **[spear-console-overview-zh.md](./spear-console-overview-zh.md)** - Console 的用途和使用方式
- **[samples-build-guide-zh.md](./samples-build-guide-zh.md)** - 如何构建并体验 samples

## 文档列表

### 架构设计与实施记录
- **[ProjectFS 分布式写入改造方案](./project-filesystem-distributed-write-zh.md)** - 持久控制、直接上传、旧传输移除及 Linux 运行时验收
- **[ProjectFS distributed write redesign](./project-filesystem-distributed-write-en.md)** - 同一改造方案的英文版
- **[ProjectFS 优化实施计划](./project-filesystem-refactor-plan-zh.md)** - B0-B7 职责、实施记录及明确的后续边界
- **[ProjectFS B7 验收](./project-filesystem-acceptance-2027-01-02-zh.md)** - 当前回归、分域覆盖率、新镜像验收及未测范围
- **[architecture-modularity-design-zh.md](./architecture-modularity-design-zh.md)** - 模块职责、状态所有权、依赖方向与可读性设计；不引入统一存储层
- **[architecture-modularity-design-en.md](./architecture-modularity-design-en.md)** - 模块化架构设计的英文版
- **[architecture-modularity-roadmap-zh.md](./architecture-modularity-roadmap-zh.md)** - 先收敛事件机制，再推进 P0–P6 模块化、验收与回退
- **[architecture-modularity-roadmap-en.md](./architecture-modularity-roadmap-en.md)** - 分阶段实施路线的英文版

### 当前文档
- **[E2E 测试组织](./e2e-testing-zh.md)** - 存储、原生进程和发布镜像套件、共享场景、隔离清理及 CI
- **[公共事件传输退役](event-transport-retirement-zh.md)** - 删除的 API、保留状态及索引存储配置
- **[Task 注册用例](task-registration-use-case-zh.md)** - 显式协作者、写入顺序、补偿、取消及剩余边界
- **[Instance/Execution 索引提交](./instance-execution-index-commits-zh.md)** - 记录与视图原子提交、取消保护及事件 projector 清理
- **[assignment-reconciliation-zh.md](./assignment-reconciliation-zh.md)** - Assignment 状态查询、即时通知与独立周期对账；明确剩余事件迁移范围
- **[Task 生命周期对账](./task-events-subscriber-zh.md)** - 权威状态查询、完整运行态清理、无需事件游标的 SMS 周期删除收尾
- **[storage-backend-cleanup-zh.md](./storage-backend-cleanup-zh.md)** - RocksDB 后端收敛、旧数据保护、macOS 构建和资源验证
- **[objects-storage-zh.md](./objects-storage-zh.md)** - KV 权威 Objects metadata、OpenDAL 内容、生命周期恢复及验证边界
- **[objects-storage-en.md](./objects-storage-en.md)** - Objects 存储的英文版
- **[metadata-storage-cache-design-zh.md](./metadata-storage-cache-design-zh.md)** - 共享业务 KV、独立领域 Repository 与有界数据库缓存
- **[metadata-storage-cache-design-en.md](./metadata-storage-cache-design-en.md)** - metadata 与缓存设计的英文版
- **[project-resource-access-design-zh.md](./project-resource-access-design-zh.md)** - Project 归属与历史 Object 授权设计，以及后续 executable 与其他资源授权
- **[project-resource-access-design-en.md](./project-resource-access-design-en.md)** - Project 实现状态与资源访问设计的英文版
- **[project-file-access-zh.md](./project-file-access-zh.md)** - 已退出的 Object 文件契约、迁移链接和旧授权撤销
- **[project-file-access-en.md](./project-file-access-en.md)** - 历史契约的英文版
- **[project-filesystem-api-zh.md](./project-filesystem-api-zh.md)** - 当前独立文件系统：管理端、MCP、Wasm、SDK 和迁移保护
- **[project-filesystem-api-en.md](./project-filesystem-api-en.md)** - 当前文件系统 API 的英文版
- **[project-filesystem-design-zh.md](./project-filesystem-design-zh.md)** - 独立 Project 文件系统实施与验收状态：根目录 /、逐节点 KV、受限写入、append 与 close 提交
- **[project-filesystem-design-en.md](./project-filesystem-design-en.md)** - Project 文件系统设计与验收清单的英文版
- **[project-filesystem-validation-zh.md](./project-filesystem-validation-zh.md)** - 后端验收命令、进程退出恢复、真实 S3 验证和剩余边界
- **[project-filesystem-validation-en.md](./project-filesystem-validation-en.md)** - 后端验证的英文版
- **[project-filesystem-indexes-zh.md](./project-filesystem-indexes-zh.md)** - 索引元数据、原子提交、流式 GC、激活保护及实测边界
- **[project-filesystem-indexes-en.md](./project-filesystem-indexes-en.md)** - 索引元数据实施与验证的英文版
- **[task-file-access-design-zh.md](./task-file-access-design-zh.md)** - 已取代的 Task 清单提案，作为设计历史保留
- **[task-file-access-design-en.md](./task-file-access-design-en.md)** - Task 文件访问提案的英文版
- **[ai-async-invocation-proposal-zh.md](./ai-async-invocation-proposal-zh.md)** - 异步 engine、chat/MCP 与借用式工具编排、共享任务/响应生命周期和独立实时驱动；记录剩余 guest 驱动 SDK 迁移
- **[ai-async-invocation-proposal-en.md](./ai-async-invocation-proposal-en.md)** - 异步调用与实时会话重构提案的英文版
- **[file-asr-zh.md](./api/spear-hostcall/file-asr-zh.md)** - 文件 ASR FD/epoll 生命周期、Qwen 临时上传/Filetrans、SDK、限制与验证
- **[file-asr-en.md](./api/spear-hostcall/file-asr-en.md)** - 文件 ASR 契约的英文版
- **[ai-backend-unified-control-plane-design-zh.md](./ai-backend-unified-control-plane-design-zh.md)** - 统一 AI backend 控制面重构设计，覆盖 UUID 资源模型、placement、node status 与 AI Models 只读聚合视图
- **[ai-backend-unified-control-plane-design-en.md](./ai-backend-unified-control-plane-design-en.md)** - Unified AI backend control-plane redesign 的英文版
- **[remote-ai-backend-preflight-design-zh.md](./remote-ai-backend-preflight-design-zh.md)** - Remote AI backend 创建前预检设计，覆盖 credential 校验、model 可访问性检查与 `all_nodes` 验证策略
- **[remote-ai-backend-preflight-design-en.md](./remote-ai-backend-preflight-design-en.md)** - Remote AI backend preflight design 的英文版
- **[repo-type-model-refactor-roadmap-zh.md](./repo-type-model-refactor-roadmap-zh.md)** - 仓库级类型模型重构路线图，聚焦弱类型 bag、魔法字符串与多语义扁平 DTO 的收敛
- **[repo-type-model-refactor-roadmap-en.md](./repo-type-model-refactor-roadmap-en.md)** - Repository type-model refactor roadmap 的英文版
- **[wasm-dual-engine-runtime-design-zh.md](./wasm-dual-engine-runtime-design-zh.md)** - WASM 双引擎运行时设计，说明如何在保持现有 `WasmRuntime` 外部接口的前提下同时支持 `WasmEdge` 与 `Wasmi`
- **[wasm-dual-engine-runtime-design-en.md](./wasm-dual-engine-runtime-design-en.md)** - WASM dual-engine runtime design 的英文版
- **[wasm-dual-engine-runtime-roadmap-zh.md](./wasm-dual-engine-runtime-roadmap-zh.md)** - WASM 双引擎运行时实现路线图，按 phase 拆分结构重构、`wasmi` 接入与后续调度增强
- **[wasm-dual-engine-runtime-roadmap-en.md](./wasm-dual-engine-runtime-roadmap-en.md)** - WASM dual-engine runtime roadmap 的英文版
- **[web-admin-overview-zh.md](./web-admin-overview-zh.md)** - 当前 Web Admin 页面与 API 概览
- **[web-admin-overview-en.md](./web-admin-overview-en.md)** - Web Admin overview (English)
- **[web-admin-ui-guide-zh.md](./web-admin-ui-guide-zh.md)** - 当前 Web Admin 使用指南
- **[web-admin-ui-guide-en.md](./web-admin-ui-guide-en.md)** - Web Admin UI guide (English)
- **[backend-support-matrix-zh.md](./backend-support-matrix-zh.md)** - 当前 backend 能力矩阵
- **[backend-support-matrix-en.md](./backend-support-matrix-en.md)** - Backend support matrix (English)

### 历史提案
- **[sms-dependency-lifecycle-design-zh.md](./sms-dependency-lifecycle-design-zh.md)** - 已被模块化架构方案取代，保留供参考，不再作为当前实施计划
- **[sms-dependency-lifecycle-design-en.md](./sms-dependency-lifecycle-design-en.md)** - 已被取代的 SMS 依赖提案英文版

### 项目结构变更
- **[rust-module-layout-zh.md](./rust-module-layout-zh.md)** - Rust 标准模块目录、共享测试夹具及显式路径清理
- **[rust-module-layout-en.md](./rust-module-layout-en.md)** - Rust 模块目录约定的英文版
- **[spear-next-library-conversion-zh.md](./spear-next-library-conversion-zh.md)** - spear-next 项目转换为纯库项目的详细记录
- **[spear-next-library-conversion-en.md](./spear-next-library-conversion-en.md)** - spear-next Project Conversion to Pure Library (English)

## 文档说明

### 命名规范
- 中文文档以 `-zh.md` 结尾
- 英文文档以 `-en.md` 结尾
- 文档名称使用小写字母和连字符分隔

### 内容范围
本目录记录以下类型的文档：
1. **项目结构变更** - 重要的代码结构调整和重构
2. **配置修改** - 构建配置、依赖管理等变更
3. **问题解决方案** - 开发过程中遇到的问题及解决方法
4. **最佳实践** - 项目开发中总结的经验和规范

### 使用目的
- 为未来的开发者提供项目历史和变更记录
- 便于其他 AI 工具理解项目结构和设计决策
- 作为项目知识传递的重要载体

## 更新记录
- 2024-01-XX: 创建 docs 目录和索引文件
- 2024-01-XX: 添加 spear-next 库项目转换文档
- 2026-07-05: 添加统一 AI backend 控制面设计文档
- 2026-08-16: 更新 Web Admin / AI backend 相关文档并补充英文能力矩阵
- 2026-08-16: 将 docs 索引拆分为“当前文档”和“历史 / 已替代文档”
- 2026-08-21: 添加 remote AI backend 预检设计文档
- 2026-08-21: 添加仓库级类型模型重构路线图文档
- 2026-12-07: 添加 WASM 双引擎运行时设计与实现路线图文档
