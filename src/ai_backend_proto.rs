//! Protobuf conversions for shared backend values; unknown wire values fail closed.
//! 共享 backend 取值的 protobuf 转换，未知 wire 值明确失败。

use crate::ai_backend_types::{
    BackendDesiredState, BackendHosting, BackendManagementMode, BackendOrigin,
};
use crate::proto::sms::{
    AiBackendDesiredState as ProtoDesiredState, AiBackendHosting as ProtoHosting,
    AiBackendManagementMode as ProtoManagementMode, BackendOrigin as ProtoOrigin,
};

impl BackendHosting {
    pub fn to_proto_enum(self) -> ProtoHosting {
        match self {
            Self::Local => ProtoHosting::Local,
            Self::Remote => ProtoHosting::Remote,
        }
    }

    pub fn from_proto_i32(value: i32) -> Result<Self, String> {
        match ProtoHosting::try_from(value) {
            Ok(ProtoHosting::Local) => Ok(Self::Local),
            Ok(ProtoHosting::Remote) => Ok(Self::Remote),
            _ => Err("invalid ai backend hosting".into()),
        }
    }
}

impl BackendDesiredState {
    pub fn to_proto_enum(self) -> ProtoDesiredState {
        match self {
            Self::Enabled => ProtoDesiredState::Enabled,
            Self::Disabled => ProtoDesiredState::Disabled,
        }
    }

    pub fn from_proto_i32(value: i32) -> Result<Self, String> {
        match ProtoDesiredState::try_from(value) {
            Ok(ProtoDesiredState::Enabled) => Ok(Self::Enabled),
            Ok(ProtoDesiredState::Disabled) => Ok(Self::Disabled),
            _ => Err("invalid ai backend desired state".into()),
        }
    }
}

impl BackendManagementMode {
    pub fn to_proto_enum(self) -> ProtoManagementMode {
        match self {
            Self::SmsLocal => ProtoManagementMode::SmsLocal,
            Self::SmsRemote => ProtoManagementMode::SmsRemote,
        }
    }

    pub fn from_proto_i32(value: i32) -> Result<Self, String> {
        match ProtoManagementMode::try_from(value) {
            Ok(ProtoManagementMode::SmsLocal) => Ok(Self::SmsLocal),
            Ok(ProtoManagementMode::SmsRemote) => Ok(Self::SmsRemote),
            _ => Err("invalid ai backend management mode".into()),
        }
    }
}

impl BackendOrigin {
    pub fn to_proto_enum(self) -> ProtoOrigin {
        match self {
            Self::Sms => ProtoOrigin::Sms,
            Self::StaticConfig => ProtoOrigin::StaticConfig,
            Self::LocalController => ProtoOrigin::LocalController,
        }
    }

    pub fn from_proto_i32(value: i32) -> Result<Self, String> {
        match ProtoOrigin::try_from(value) {
            Ok(ProtoOrigin::Sms) => Ok(Self::Sms),
            Ok(ProtoOrigin::StaticConfig) => Ok(Self::StaticConfig),
            Ok(ProtoOrigin::LocalController) => Ok(Self::LocalController),
            _ => Err("invalid backend origin".into()),
        }
    }
}
