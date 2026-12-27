//! Shared backend lifecycle values, independent of protobuf and vendor identity.
//! 共享 backend 生命周期取值，与 protobuf 和厂商身份无关。

use serde::{Deserialize, Serialize};

/// Where requests execute / 请求在哪里执行。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BackendHosting {
    Local,
    Remote,
}

impl BackendHosting {
    /// Reject invalid input at the boundary / 在边界拒绝非法输入。
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim() {
            "local" => Ok(Self::Local),
            "remote" => Ok(Self::Remote),
            _ => Err("hosting must be remote or local".into()),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Remote => "remote",
        }
    }
}

/// Requested lifecycle state / 请求的生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BackendDesiredState {
    Enabled,
    Disabled,
}

impl BackendDesiredState {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim() {
            "enabled" => Ok(Self::Enabled),
            "disabled" => Ok(Self::Disabled),
            _ => Err("desired_state must be enabled or disabled".into()),
        }
    }

    pub fn is_enabled(self) -> bool {
        matches!(self, Self::Enabled)
    }
}

/// Control-plane ownership, not runtime implementation / 控制面归属，不是运行时实现。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BackendManagementMode {
    SmsRemote,
    SmsLocal,
}

impl BackendManagementMode {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim() {
            "sms_remote" => Ok(Self::SmsRemote),
            "sms_local" => Ok(Self::SmsLocal),
            _ => Err("management_mode must be sms_remote or sms_local".into()),
        }
    }

    pub fn default_for_hosting(hosting: BackendHosting) -> Self {
        match hosting {
            BackendHosting::Local => Self::SmsLocal,
            BackendHosting::Remote => Self::SmsRemote,
        }
    }
}

/// Source of a backend declaration / Backend 声明的来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BackendOrigin {
    Sms,
    StaticConfig,
    LocalController,
}

impl BackendOrigin {
    /// Missing values have a default; invalid explicit values never do.
    /// 缺省值有默认来源，显式非法取值没有默认回退。
    pub fn parse_optional(value: Option<&str>) -> Result<Self, String> {
        match value.map(str::trim) {
            None | Some("static_config") => Ok(Self::StaticConfig),
            Some("sms") => Ok(Self::Sms),
            Some("local_controller") => Ok(Self::LocalController),
            Some(value) => Err(format!("unsupported backend origin '{value}'")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sms => "sms",
            Self::StaticConfig => "static_config",
            Self::LocalController => "local_controller",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosting_accepts_only_domain_values() {
        assert_eq!(BackendHosting::parse("local").unwrap().as_str(), "local");
        assert_eq!(
            BackendHosting::parse(" remote ").unwrap(),
            BackendHosting::Remote
        );
        assert!(BackendHosting::parse("edge").is_err());
    }

    #[test]
    fn origin_defaults_only_when_absent() {
        assert_eq!(
            BackendOrigin::parse_optional(None).unwrap(),
            BackendOrigin::StaticConfig
        );
        assert_eq!(
            BackendOrigin::parse_optional(Some("local_controller"))
                .unwrap()
                .as_str(),
            "local_controller"
        );
        for value in ["", "other", "SMS"] {
            assert!(BackendOrigin::parse_optional(Some(value)).is_err());
        }
    }

    #[test]
    fn desired_state_rejects_unknown_values() {
        assert!(BackendDesiredState::parse("enabled").unwrap().is_enabled());
        assert!(!BackendDesiredState::parse("disabled").unwrap().is_enabled());
        assert!(BackendDesiredState::parse("paused").is_err());
    }

    #[test]
    fn management_mode_defaults_from_hosting_without_legacy_aliases() {
        assert_eq!(
            BackendManagementMode::default_for_hosting(BackendHosting::Remote),
            BackendManagementMode::SmsRemote
        );
        assert_eq!(
            BackendManagementMode::default_for_hosting(BackendHosting::Local),
            BackendManagementMode::SmsLocal
        );
        assert_eq!(
            BackendManagementMode::parse("sms_remote").unwrap(),
            BackendManagementMode::SmsRemote
        );
        for value in ["remote", "local", "unknown"] {
            assert!(BackendManagementMode::parse(value).is_err());
        }
    }
}
