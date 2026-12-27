mod asr;
mod asr_response;
mod cchat;
mod cchat_capture;
mod cchat_invocation;
mod cchat_mcp;
mod cchat_response;
mod cchat_tool_loop;
mod core;
pub(crate) mod errno;
mod fd;
pub(crate) mod files;
mod iface;
mod mic;
mod rtasr;
pub(crate) mod ssf;
mod task;
pub(crate) mod termination;
pub(crate) mod user_stream;
mod util;

#[cfg(test)]
mod tests;

pub use cchat::ChatSessionSnapshot;
pub use core::{
    clear_wasm_logs_by_execution, create_host_execution_scope_handle, get_wasm_logs_by_execution,
    DefaultHostApi, HostExecutionScopeHandle, WasmLogEntry,
};
pub use iface::{HttpCallResult, SpearHostApi};
pub use user_stream::{map_ws_close_to_channels, ws_pop_any_outbound, ws_push_frame};
