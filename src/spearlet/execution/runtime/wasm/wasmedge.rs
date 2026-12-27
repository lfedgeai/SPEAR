//! WasmEdge-specific runtime helpers.
//! WasmEdge 专属运行时辅助入口。

use super::RuntimeConfig;
use crate::spearlet::execution::archive::ExecutionArchiveWriter;
use crate::spearlet::execution::host_api::{
    create_host_execution_scope_handle, DefaultHostApi, HostExecutionScopeHandle,
};
use crate::spearlet::execution::ExecutionResult;
use crate::spearlet::mcp::task_subset::McpTaskPolicy;
use std::sync::Arc;
use wasmedge_sdk::ImportObject;

/// Bundled WasmEdge host bindings that keep the import object and shared execution scope together.
/// 收拢后的 WasmEdge host 绑定对象，统一持有 import object 与共享 execution scope。
pub struct WasmEdgeHostBindings {
    import_object: ImportObject<DefaultHostApi>,
    execution_scope: HostExecutionScopeHandle,
}

impl WasmEdgeHostBindings {
    /// Build host bindings with a fresh execution scope owned by the caller.
    /// 构建一组新的 host 绑定，并为调用方分配一份独立 execution scope。
    pub fn new(
        runtime_config: RuntimeConfig,
        task_id: String,
        mcp_task_policy: Arc<McpTaskPolicy>,
        instance_id: String,
        archive_writer: Option<Arc<dyn ExecutionArchiveWriter>>,
    ) -> ExecutionResult<Self> {
        Self::with_execution_scope(
            runtime_config,
            task_id,
            mcp_task_policy,
            instance_id,
            archive_writer,
            create_host_execution_scope_handle(),
        )
    }

    /// Build host bindings on top of an existing shared execution scope.
    /// 基于现有的共享 execution scope 构建一组 host 绑定。
    pub fn with_execution_scope(
        runtime_config: RuntimeConfig,
        task_id: String,
        mcp_task_policy: Arc<McpTaskPolicy>,
        instance_id: String,
        archive_writer: Option<Arc<dyn ExecutionArchiveWriter>>,
        execution_scope: HostExecutionScopeHandle,
    ) -> ExecutionResult<Self> {
        let import_object =
            super::backends::wasmedge_hostcalls_impl::build_spear_import_with_api_and_scope(
                runtime_config,
                task_id,
                mcp_task_policy,
                instance_id,
                archive_writer,
                execution_scope.clone(),
            )?;
        Ok(Self {
            import_object,
            execution_scope,
        })
    }

    /// Borrow the shared execution scope so callers can manage invoke-local context.
    /// 借用共享 execution scope，供调用方管理 invoke 级上下文。
    pub fn execution_scope(&self) -> &HostExecutionScopeHandle {
        &self.execution_scope
    }

    /// Consume the bindings and return the WasmEdge import object.
    /// 消费这组绑定并取出 WasmEdge import object。
    pub fn into_import_object(self) -> ImportObject<DefaultHostApi> {
        self.import_object
    }

    /// Consume the bindings and return both the import object and execution scope.
    /// 消费这组绑定并同时返回 import object 与 execution scope。
    pub fn split(self) -> (ImportObject<DefaultHostApi>, HostExecutionScopeHandle) {
        (self.import_object, self.execution_scope)
    }
}
