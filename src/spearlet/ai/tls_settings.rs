//! Global AI TLS settings shared by preflight and runtime clients.
//! 供预检与运行时客户端共享的 AI TLS 全局设置。

use std::sync::OnceLock;

use crate::spearlet::config::SpearletConfig;

static GLOBAL_AI_INSECURE_SKIP_VERIFY: OnceLock<bool> = OnceLock::new();

/// Initialize the global AI TLS policy from spearlet config.
/// 基于 spearlet 配置初始化全局 AI TLS 策略。
pub fn init_global(cfg: &SpearletConfig) -> bool {
    *GLOBAL_AI_INSECURE_SKIP_VERIFY.get_or_init(|| cfg.ai.insecure_skip_verify)
}

/// Return whether AI HTTP clients should skip certificate verification.
/// 返回 AI HTTP 客户端是否应跳过证书校验。
pub fn insecure_skip_verify() -> bool {
    GLOBAL_AI_INSECURE_SKIP_VERIFY
        .get()
        .copied()
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::insecure_skip_verify;

    #[test]
    fn global_tls_skip_verify_defaults_to_false() {
        assert!(!insecure_skip_verify());
    }
}
