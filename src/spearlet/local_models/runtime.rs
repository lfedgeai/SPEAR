//! Select managed runtime implementations by API profile, never provider identity.
//! 按 API profile 选择托管运行时实现，绝不使用厂商身份。

use crate::ai_backend_types::ApiProfile;

/// Managed runtime implementation recognized by node-side controllers.
/// 节点侧控制器识别的托管运行时实现。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalRuntimeKind {
    LlamaCpp,
    Vllm,
    Unsupported(String),
}

impl LocalRuntimeKind {
    /// Resolve the implementation from a validated profile.
    /// 从已校验的 profile 解析实现。
    pub fn from_api_profile(value: &str) -> Self {
        match ApiProfile::parse(value) {
            ApiProfile::LlamaCpp => Self::LlamaCpp,
            ApiProfile::Vllm | ApiProfile::VllmOpenAiCompatible => Self::Vllm,
            profile => Self::Unsupported(profile.as_str().to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LocalRuntimeKind;

    #[test]
    fn resolves_llamacpp_from_canonical_value() {
        assert_eq!(
            LocalRuntimeKind::from_api_profile("llamacpp"),
            LocalRuntimeKind::LlamaCpp
        );
    }

    #[test]
    fn resolves_vllm_from_canonical_value() {
        assert_eq!(
            LocalRuntimeKind::from_api_profile("vllm_openai_compatible"),
            LocalRuntimeKind::Vllm
        );
    }

    #[test]
    fn reports_unsupported_profile_without_provider_inference() {
        assert_eq!(
            LocalRuntimeKind::from_api_profile("my-provider"),
            LocalRuntimeKind::Unsupported("my-provider".to_string())
        );
    }
}
