//! WASI configuration adaptation for WasmEdge.
//! WasmEdge 的 WASI 配置适配。

use crate::spearlet::execution::{ExecutionError, ExecutionResult};
use std::collections::HashMap;
use std::path::Path;
use wasmedge_sdk::wasi::WasiModule;

/// Resolve only the host side; keep the guest-visible preopen name unchanged.
/// 仅解析宿主路径，保持 guest 可见的预打开名称不变。
fn directory_mapping(configured: &str) -> ExecutionResult<String> {
    let invalid = |detail: String| ExecutionError::InvalidConfiguration {
        message: format!("invalid WASI directory {configured:?}: {detail}"),
    };
    // Preserve WasmEdge's existing guest:host configuration support.
    // 保留 WasmEdge 原有的 guest:host 配置支持。
    let (guest, host) = configured
        .split_once(':')
        .unwrap_or((configured, configured));
    if guest.is_empty() || host.is_empty() || configured.contains('\0') || host.contains(':') {
        return Err(invalid(
            "expected a directory path or guest:host mapping".into(),
        ));
    }
    let resolved = Path::new(host)
        .canonicalize()
        .map_err(|error| invalid(error.to_string()))?;
    let metadata = resolved
        .metadata()
        .map_err(|error| invalid(error.to_string()))?;
    if !metadata.is_dir() {
        return Err(invalid("host path is not a directory".into()));
    }
    let host = resolved
        .to_str()
        .filter(|path| !path.contains(':'))
        .ok_or_else(|| invalid("resolved host path cannot be represented by WasmEdge".into()))?;
    Ok(format!("{guest}:{host}"))
}

/// Build and verify preopens for both ABI preflight and worker execution.
/// 为 ABI 预检与 worker 执行构建并验证预打开目录。
pub(super) fn build_wasi_module(
    wasi_allowed_dirs: &[String],
    wasi_env_vars: &HashMap<String, String>,
) -> ExecutionResult<WasiModule> {
    let directories = wasi_allowed_dirs
        .iter()
        .map(|path| directory_mapping(path))
        .collect::<ExecutionResult<Vec<_>>>()?;
    let env_pairs = wasi_env_vars
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>();
    let module = WasiModule::create(
        None,
        (!env_pairs.is_empty()).then(|| env_pairs.iter().map(String::as_str).collect()),
        (!directories.is_empty()).then(|| directories.iter().map(String::as_str).collect()),
    )
    .map_err(|error| ExecutionError::RuntimeError {
        message: format!("wasi module create error: {error}"),
    })?;
    // Native creation can succeed after logging a failed bind. Never accept missing preopens.
    // 原生创建可能在记录绑定失败后仍返回成功，不能接受缺失的预打开目录。
    for (index, path) in wasi_allowed_dirs.iter().enumerate() {
        let fd = i32::try_from(index)
            .ok()
            .and_then(|index| index.checked_add(3));
        if fd.is_none_or(|fd| module.get_native_handler(fd).is_err()) {
            return Err(ExecutionError::InvalidConfiguration {
                message: format!("failed to bind WASI directory {path:?}"),
            });
        }
    }
    Ok(module)
}
