//! Shared host ABI surface declarations and precheck rules.
//! 共享 host ABI 能力面声明与预检规则。

use crate::spearlet::execution::runtime::wasm::hostcall_registry;
use crate::spearlet::execution::{ExecutionError, ExecutionResult};

/// Return the canonical `spear` imports allowed by the runtime.
/// 返回运行时允许的标准 `spear` imports 列表。
pub(crate) fn supported_spear_imports() -> Vec<&'static str> {
    hostcall_registry::public_spear_hostcall_names()
}

/// Validate that all declared `spear` imports belong to the shared ABI surface.
/// 校验模块声明的 `spear` imports 是否都属于共享 ABI 能力面。
pub(crate) fn validate_spear_imports(
    backend_name: &str,
    required_spear_imports: &[String],
) -> ExecutionResult<()> {
    let supported = supported_spear_imports();
    let unsupported = required_spear_imports
        .iter()
        .filter(|name| !supported.contains(&name.as_str()))
        .cloned()
        .collect::<Vec<_>>();
    if unsupported.is_empty() {
        return Ok(());
    }

    Err(ExecutionError::InvalidConfiguration {
        message: format!(
            "WASM host ABI precheck failed for {}: unsupported `spear` imports: {}. Supported imports: {}",
            backend_name,
            unsupported.join(", "),
            supported.join(", ")
        ),
    })
}

/// Validate whether declared WASI imports are compatible with runtime configuration.
/// 校验声明的 WASI imports 是否与运行时配置兼容。
pub(crate) fn validate_wasi_imports(
    backend_name: &str,
    required_wasi_imports: &[String],
    enable_wasi: bool,
    backend_supports_wasi: bool,
) -> ExecutionResult<()> {
    if required_wasi_imports.is_empty() {
        return Ok(());
    }

    if !enable_wasi {
        return Err(ExecutionError::InvalidConfiguration {
            message: format!(
                "WASM host ABI precheck failed for {}: WASI imports are declared but `wasm.execution.enable_wasi` is disabled. Required WASI imports: {}",
                backend_name,
                required_wasi_imports.join(", ")
            ),
        });
    }

    if !backend_supports_wasi {
        return Err(ExecutionError::InvalidConfiguration {
            message: format!(
                "WASM host ABI precheck failed for {}: WASI imports are declared and enabled, but the current backend has not wired WASI support yet. Required WASI imports: {}",
                backend_name,
                required_wasi_imports.join(", ")
            ),
        });
    }

    Ok(())
}

/// Reject any non-`spear` imports that are not currently allowed by the runtime.
/// 拒绝当前运行时尚未允许的非 `spear` imports。
pub(crate) fn validate_non_spear_imports(
    backend_name: &str,
    unsupported_non_spear_imports: &[String],
) -> ExecutionResult<()> {
    if unsupported_non_spear_imports.is_empty() {
        return Ok(());
    }

    Err(ExecutionError::InvalidConfiguration {
        message: format!(
            "WASM host ABI precheck failed for {}: unsupported non-`spear` imports: {}",
            backend_name,
            unsupported_non_spear_imports.join(", "),
        ),
    })
}
