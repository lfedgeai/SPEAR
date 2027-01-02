# Documentation Directory

This directory contains project documentation, recording important changes, solutions, and configuration instructions during project development.

## Start Here

If this is your first time using SPEAR, read these documents first:

- **[../README.md](../README.md)** - Repository-level overview, architecture, and Docker Compose HTTP / HTTPS quick start
- **[Current module owners](module-owners-en.md)** - Where to change business rules, which components own shutdown, and which tests protect each boundary
- **[web-admin-overview-en.md](./web-admin-overview-en.md)** - What you can do in Web Admin
- **[spear-console-overview-en.md](./spear-console-overview-en.md)** - What Console is for
- **[samples-build-guide-en.md](./samples-build-guide-en.md)** - How to build and try samples

## Document List

### Architecture Design and Delivery
- **[ProjectFS distributed write redesign](./project-filesystem-distributed-write-en.md)** - Durable controls, direct uploads, legacy transport removal and Linux runtime acceptance
- **[ProjectFS 分布式写入改造方案](./project-filesystem-distributed-write-zh.md)** - Chinese version of the same proposal
- **[ProjectFS optimization plan](./project-filesystem-refactor-plan-en.md)** - B0-B7 responsibilities, implementation records and explicit follow-up boundaries
- **[ProjectFS B7 acceptance](./project-filesystem-acceptance-2027-01-02-en.md)** - Current regression, per-domain coverage, new-image acceptance and unmeasured scopes
- **[architecture-modularity-design-en.md](./architecture-modularity-design-en.md)** - Module responsibilities, state ownership, dependency direction, and readability without a unified storage layer
- **[architecture-modularity-design-zh.md](./architecture-modularity-design-zh.md)** - Chinese version of the modular architecture design
- **[architecture-modularity-roadmap-en.md](./architecture-modularity-roadmap-en.md)** - Event consolidation followed by P0–P6 modularization, acceptance, and rollback
- **[architecture-modularity-roadmap-zh.md](./architecture-modularity-roadmap-zh.md)** - Chinese version of the phased implementation roadmap

### Current Documentation
- **[E2E test organization](./e2e-testing-en.md)** - Storage, native-process and release-image suites, shared scenarios, isolated cleanup and CI
- **[public event transport retirement](event-transport-retirement-en.md)** - Removed APIs, retained state and index storage configuration
- **[Task registration use case](task-registration-use-case-en.md)** - Explicit collaborators, write ordering, compensation, cancellation and remaining boundaries
- **[Instance/Execution index commits](./instance-execution-index-commits-en.md)** - Atomic records and views, cancellation protection, and removal of event projectors
- **[assignment-reconciliation-en.md](./assignment-reconciliation-en.md)** - Assignment queries, immediate hints, independent polling, and remaining event migration scope
- **[Task lifecycle reconciliation](./task-events-subscriber-en.md)** - Authoritative reads, complete runtime cleanup, and periodic SMS deletion completion without event cursors
- **[storage-backend-cleanup-en.md](./storage-backend-cleanup-en.md)** - RocksDB consolidation, existing-data protection, macOS builds and resource validation
- **[objects-storage-en.md](./objects-storage-en.md)** - KV-authoritative Objects metadata, OpenDAL content, lifecycle recovery and validation boundaries
- **[objects-storage-zh.md](./objects-storage-zh.md)** - Chinese version of Objects storage
- **[metadata-storage-cache-design-en.md](./metadata-storage-cache-design-en.md)** - Shared business KV, separate domain repositories and bounded database caching
- **[metadata-storage-cache-design-zh.md](./metadata-storage-cache-design-zh.md)** - Chinese version of the metadata and cache design
- **[project-resource-access-design-en.md](./project-resource-access-design-en.md)** - Project ownership and historical Object-grant design; planned executable and other resource authorization
- **[project-resource-access-design-zh.md](./project-resource-access-design-zh.md)** - Chinese version of the Project implementation status and resource access design
- **[project-file-access-en.md](./project-file-access-en.md)** - Retired Object-backed file contract; migration links and legacy revocation
- **[project-file-access-zh.md](./project-file-access-zh.md)** - Chinese version of the historical contract
- **[project-filesystem-api-en.md](./project-filesystem-api-en.md)** - Current independent filesystem: admin, MCP, Wasm, SDKs and migration guard
- **[project-filesystem-api-zh.md](./project-filesystem-api-zh.md)** - Chinese version of the current filesystem API
- **[project-filesystem-design-en.md](./project-filesystem-design-en.md)** - Independent Project filesystem implementation and acceptance status: root /, per-node KV, bounded writes, append, and close-time submission
- **[project-filesystem-design-zh.md](./project-filesystem-design-zh.md)** - Chinese version of the Project filesystem design and acceptance checklist
- **[project-filesystem-validation-en.md](./project-filesystem-validation-en.md)** - Backend acceptance commands, process-exit recovery, live S3 checks, and remaining limitations
- **[project-filesystem-validation-zh.md](./project-filesystem-validation-zh.md)** - Chinese version of backend validation
- **[project-filesystem-indexes-en.md](./project-filesystem-indexes-en.md)** - Indexed metadata, atomic publication, streaming GC, activation safeguards and measured limits
- **[project-filesystem-indexes-zh.md](./project-filesystem-indexes-zh.md)** - Chinese version of indexed metadata implementation and validation
- **[task-file-access-design-en.md](./task-file-access-design-en.md)** - Superseded Task-manifest proposal, retained as design history
- **[task-file-access-design-zh.md](./task-file-access-design-zh.md)** - Chinese version of the task file access proposal
- **[ai-async-invocation-proposal-en.md](./ai-async-invocation-proposal-en.md)** - Async engine, chat/MCP and borrowed tool orchestration, shared task/response lifetime and independent realtime driver; remaining guest-driven SDK migration
- **[ai-async-invocation-proposal-zh.md](./ai-async-invocation-proposal-zh.md)** - Chinese version of the async invocation and realtime session refactoring proposal
- **[file-asr-en.md](./api/spear-hostcall/file-asr-en.md)** - File-ASR FD/epoll lifecycle, Qwen temporary upload/Filetrans, SDK, limits and verification
- **[file-asr-zh.md](./api/spear-hostcall/file-asr-zh.md)** - Chinese version of the file-ASR contract
- **[ai-backend-unified-control-plane-design-en.md](./ai-backend-unified-control-plane-design-en.md)** - Unified AI backend control-plane redesign covering UUID identity, placements, node status, and the read-only AI Models view
- **[ai-backend-unified-control-plane-design-zh.md](./ai-backend-unified-control-plane-design-zh.md)** - Chinese version of the unified AI backend control-plane redesign
- **[remote-ai-backend-preflight-design-en.md](./remote-ai-backend-preflight-design-en.md)** - Remote AI backend preflight design covering credential checks, model access validation, and `all_nodes` verification policy
- **[remote-ai-backend-preflight-design-zh.md](./remote-ai-backend-preflight-design-zh.md)** - Chinese version of the remote AI backend preflight design
- **[repo-type-model-refactor-roadmap-en.md](./repo-type-model-refactor-roadmap-en.md)** - Repository-wide roadmap for replacing weak typed bags, magic strings, and flat multi-semantic DTOs with stronger typed models
- **[repo-type-model-refactor-roadmap-zh.md](./repo-type-model-refactor-roadmap-zh.md)** - Chinese version of the repository type-model refactor roadmap
- **[wasm-dual-engine-runtime-design-en.md](./wasm-dual-engine-runtime-design-en.md)** - WASM dual-engine runtime design describing how to support both `WasmEdge` and `Wasmi` while keeping the public `WasmRuntime` interface stable
- **[wasm-dual-engine-runtime-design-zh.md](./wasm-dual-engine-runtime-design-zh.md)** - Chinese version of the WASM dual-engine runtime design
- **[wasm-dual-engine-runtime-roadmap-en.md](./wasm-dual-engine-runtime-roadmap-en.md)** - Phase-based implementation roadmap for the WASM dual-engine runtime, covering refactoring, `wasmi` landing, and later scheduling upgrades
- **[wasm-dual-engine-runtime-roadmap-zh.md](./wasm-dual-engine-runtime-roadmap-zh.md)** - Chinese version of the WASM dual-engine runtime roadmap
- **[web-admin-overview-en.md](./web-admin-overview-en.md)** - Current Web Admin page / API overview
- **[web-admin-overview-zh.md](./web-admin-overview-zh.md)** - 中文版 Web Admin 页面与 API 概览
- **[web-admin-ui-guide-en.md](./web-admin-ui-guide-en.md)** - Web Admin usage guide with current AI backend and task flows
- **[web-admin-ui-guide-zh.md](./web-admin-ui-guide-zh.md)** - 中文版 Web Admin 使用指南
- **[backend-support-matrix-en.md](./backend-support-matrix-en.md)** - Current backend adapter support matrix
- **[backend-support-matrix-zh.md](./backend-support-matrix-zh.md)** - 当前 backend 能力矩阵（中文）

### Historical Proposals
- **[sms-dependency-lifecycle-design-en.md](./sms-dependency-lifecycle-design-en.md)** - Superseded by the modular architecture proposal; retained for reference, not the current implementation plan
- **[sms-dependency-lifecycle-design-zh.md](./sms-dependency-lifecycle-design-zh.md)** - Chinese version of the superseded SMS dependency proposal

### Project Structure Changes
- **[rust-module-layout-en.md](./rust-module-layout-en.md)** - Standard Rust module directories, shared test fixtures, and explicit path cleanup
- **[rust-module-layout-zh.md](./rust-module-layout-zh.md)** - Chinese version of the Rust module layout guidance
- **[spear-next-library-conversion-zh.md](./spear-next-library-conversion-zh.md)** - Detailed record of spear-next project conversion to pure library (Chinese)
- **[spear-next-library-conversion-en.md](./spear-next-library-conversion-en.md)** - spear-next Project Conversion to Pure Library

## Documentation Guidelines

### Naming Convention
- Chinese documents end with `-zh.md`
- English documents end with `-en.md`
- Document names use lowercase letters and hyphens as separators

### Content Scope
This directory records the following types of documentation:
1. **Project Structure Changes** - Important code structure adjustments and refactoring
2. **Configuration Modifications** - Build configuration, dependency management changes
3. **Problem Solutions** - Issues encountered during development and their solutions
4. **Best Practices** - Experience and standards summarized during project development

### Purpose
- Provide project history and change records for future developers
- Help other AI tools understand project structure and design decisions
- Serve as an important carrier for project knowledge transfer

## Update Log
- 2024-01-XX: Created docs directory and index files
- 2024-01-XX: Added spear-next library project conversion documentation
- 2026-07-05: Added unified AI backend control-plane design documents
- 2026-08-16: Updated Web Admin / AI backend docs to match current code and UI flows
- 2026-08-16: Split the docs index into current vs historical sections
- 2026-08-21: Added remote AI backend preflight design documents
- 2026-08-21: Added repository type-model refactor roadmap documents
- 2026-12-07: Added WASM dual-engine runtime design and implementation roadmap documents
