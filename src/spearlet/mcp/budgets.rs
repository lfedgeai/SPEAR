/// Keep MCP budget constants and clamp helpers in one place so timeout and size tuning stays
/// consistent across injection and execution paths.
/// 将 MCP budget 常量与 clamp helper 集中放在一处，确保注入与执行路径的 timeout/大小调优
/// 保持一致，避免散落的 magic number。
pub(crate) const DEFAULT_MCP_TOOL_TIMEOUT_MS: u64 = 8_000;
pub(crate) const MIN_MCP_TOOL_TIMEOUT_MS: u64 = 100;
pub(crate) const MAX_MCP_TOOL_TIMEOUT_MS: u64 = 120_000;
pub(crate) const DEFAULT_MCP_MAX_TOOL_OUTPUT_BYTES: u64 = 64 * 1024;
pub(crate) const MAX_MCP_MAX_TOOL_OUTPUT_BYTES: u64 = 10 * 1024 * 1024;

/// MCP `list_tools` usually runs earlier than tool execution and may tolerate a slightly larger
/// default timeout while still sharing the same lower-bound safety clamp.
/// MCP `list_tools` 通常发生在真正执行 tool 之前，因此可以使用稍大的默认 timeout，同时仍
/// 共享相同的最小安全下界。
pub(crate) const DEFAULT_MCP_LIST_TOOLS_TIMEOUT_MS: u64 = 12_000;
pub(crate) const MIN_MCP_LIST_TOOLS_TIMEOUT_MS: u64 = 100;
pub(crate) const MAX_MCP_LIST_TOOLS_TIMEOUT_MS: u64 = 180_000;

pub(crate) fn clamp_mcp_tool_timeout_ms(configured_timeout_ms: Option<u64>) -> u64 {
    configured_timeout_ms
        .unwrap_or(DEFAULT_MCP_TOOL_TIMEOUT_MS)
        .max(MIN_MCP_TOOL_TIMEOUT_MS)
        .min(MAX_MCP_TOOL_TIMEOUT_MS)
}

pub(crate) fn clamp_mcp_list_tools_timeout_ms(configured_timeout_ms: Option<u64>) -> u64 {
    configured_timeout_ms
        .unwrap_or(DEFAULT_MCP_LIST_TOOLS_TIMEOUT_MS)
        .max(MIN_MCP_LIST_TOOLS_TIMEOUT_MS)
        .min(MAX_MCP_LIST_TOOLS_TIMEOUT_MS)
}

pub(crate) fn clamp_mcp_max_tool_output_bytes(configured_max_bytes: Option<u64>) -> u64 {
    configured_max_bytes
        .unwrap_or(DEFAULT_MCP_MAX_TOOL_OUTPUT_BYTES)
        .min(MAX_MCP_MAX_TOOL_OUTPUT_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clamp_mcp_tool_timeout_ms_uses_shared_bounds() {
        assert_eq!(clamp_mcp_tool_timeout_ms(None), DEFAULT_MCP_TOOL_TIMEOUT_MS);
        assert_eq!(clamp_mcp_tool_timeout_ms(Some(1)), MIN_MCP_TOOL_TIMEOUT_MS);
        assert_eq!(
            clamp_mcp_tool_timeout_ms(Some(MAX_MCP_TOOL_TIMEOUT_MS * 2)),
            MAX_MCP_TOOL_TIMEOUT_MS
        );
    }

    #[test]
    fn test_clamp_mcp_list_tools_timeout_ms_uses_shared_bounds() {
        assert_eq!(
            clamp_mcp_list_tools_timeout_ms(None),
            DEFAULT_MCP_LIST_TOOLS_TIMEOUT_MS
        );
        assert_eq!(
            clamp_mcp_list_tools_timeout_ms(Some(1)),
            MIN_MCP_LIST_TOOLS_TIMEOUT_MS
        );
        assert_eq!(
            clamp_mcp_list_tools_timeout_ms(Some(MAX_MCP_LIST_TOOLS_TIMEOUT_MS * 2)),
            MAX_MCP_LIST_TOOLS_TIMEOUT_MS
        );
    }

    #[test]
    fn test_clamp_mcp_max_tool_output_bytes_uses_shared_bounds() {
        assert_eq!(
            clamp_mcp_max_tool_output_bytes(None),
            DEFAULT_MCP_MAX_TOOL_OUTPUT_BYTES
        );
        assert_eq!(
            clamp_mcp_max_tool_output_bytes(Some(MAX_MCP_MAX_TOOL_OUTPUT_BYTES * 2)),
            MAX_MCP_MAX_TOOL_OUTPUT_BYTES
        );
    }
}
