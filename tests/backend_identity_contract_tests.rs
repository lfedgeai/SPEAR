//! Backend identity contracts across configuration, protobuf and runtime diagnostics.
//! 配置、protobuf 与运行时诊断之间的 backend 身份契约。

use prost::Message;
use spear_next::ai_backend_types::{
    BackendDesiredState, BackendHosting, BackendManagementMode, BackendOrigin,
};
use spear_next::proto::sms::BackendSpec;
use spear_next::spearlet::ai::backend_assembly::{
    ai_backend_config_from_spec, backend_spec_from_config, build_instance_from_spec,
};
use spear_next::spearlet::config::{AiBackendConfig, AppConfig, RouterGrpcFilterStreamConfig};
use spear_next::spearlet::execution::ai::ir::{AiRequest, Operation, Payload, SpeechToTextPayload};
use spear_next::spearlet::execution::ai::router::{
    debug, filter_protocol, policy::SelectionPolicy, registry::BackendRegistry, Router,
};

const CONFIG: &str = r#"
name = "custom-asr"
provider_name = "my-company-asr"
api_profile = "rt_asr_qwen_ws"
base_url = "https://asr.example.com"
hosting = "remote"
model = "custom-model"
ops = ["speech_to_text"]
transports = ["websocket"]
"#;

#[test]
fn lifecycle_wire_conversions_reject_unspecified_and_unknown_values() {
    // Transport errors cannot become valid domain defaults.
    // 传输层错误不能被转换为合法领域默认值。
    for value in [0, -1, 999] {
        assert!(BackendHosting::from_proto_i32(value).is_err());
        assert!(BackendDesiredState::from_proto_i32(value).is_err());
        assert!(BackendManagementMode::from_proto_i32(value).is_err());
        assert!(BackendOrigin::from_proto_i32(value).is_err());
    }
    for origin in [
        BackendOrigin::Sms,
        BackendOrigin::StaticConfig,
        BackendOrigin::LocalController,
    ] {
        assert_eq!(
            BackendOrigin::from_proto_i32(origin.to_proto_enum() as i32).unwrap(),
            origin
        );
    }
}

#[test]
fn invalid_config_origin_is_reportable_but_never_invokable() {
    use spear_next::spearlet::ai::backend_assembly::build_instance_from_config;
    let config: AiBackendConfig = toml::from_str(&format!("{CONFIG}\norigin = \"typo\"")).unwrap();
    assert!(config.typed_view().unwrap_err().contains("origin"));
    assert!(build_instance_from_config(&config, None, false).is_none());
    let diagnostic = backend_spec_from_config(&config);
    assert_eq!(diagnostic.provider_name, "my-company-asr");
    assert_eq!(
        diagnostic.origin,
        spear_next::proto::sms::BackendOrigin::Unspecified as i32
    );
}

#[test]
fn config_and_proto_preserve_identity_and_profile() {
    let config: AiBackendConfig = toml::from_str(CONFIG).unwrap();
    config.typed_view().unwrap();
    let spec = backend_spec_from_config(&config);
    let decoded = BackendSpec::decode(spec.encode_to_vec().as_slice()).unwrap();
    assert_eq!(decoded.provider_name, "my-company-asr");
    assert_eq!(decoded.api_profile, "rt_asr_qwen_ws");
    let roundtrip = ai_backend_config_from_spec(decoded);
    let json = serde_json::to_value(roundtrip).unwrap();
    assert_eq!(json["provider_name"], "my-company-asr");
    assert_eq!(json["api_profile"], "rt_asr_qwen_ws");
    assert!(json.get("kind").is_none());
    assert!(json.get("provider").is_none());
}

#[test]
fn old_config_fields_are_rejected_even_alongside_current_fields() {
    // No alias, fallback, or precedence rule is retained for the old contract.
    // 不为旧契约保留别名、回退或优先级规则。
    for (old, new, value) in [
        ("kind", "api_profile", "rt_asr_qwen_ws"),
        ("provider", "provider_name", "my-company-asr"),
    ] {
        for input in [
            CONFIG.replace(new, old),
            format!("{CONFIG}\n{old} = \"{value}\"\n"),
        ] {
            let error = toml::from_str::<AiBackendConfig>(&input).unwrap_err();
            assert!(error
                .to_string()
                .contains(&format!("unknown field `{old}`")));
        }
    }
}

#[test]
fn maintained_config_contains_explicit_valid_backend_identities() {
    let app: AppConfig = toml::from_str(include_str!("../config/spearlet/config.toml")).unwrap();
    assert!(!app.spearlet.ai.backends.is_empty());
    for config in app.spearlet.ai.backends {
        config.typed_view().unwrap();
        let spec = backend_spec_from_config(&config);
        spear_next::spearlet::ai::backend_assembly::verify_backend_spec_for_runtime(&spec).unwrap();
        assert!(!spec.model.is_empty(), "model missing for {}", spec.name);
    }
}

#[test]
fn diagnostics_and_filter_candidates_use_api_profile() {
    let config: AiBackendConfig = toml::from_str(CONFIG).unwrap();
    let instance =
        build_instance_from_spec(backend_spec_from_config(&config), None, false).unwrap();
    let request = AiRequest {
        version: 1,
        request_id: "identity-contract".into(),
        operation: Operation::SpeechToText,
        meta: Default::default(),
        routing: Default::default(),
        requirements: Default::default(),
        timeout_ms: None,
        payload: Payload::SpeechToText(SpeechToTextPayload {
            model: Some("custom-model".into()),
            audio: None,
            sample_rate: None,
        }),
        extra: Default::default(),
    };
    let filter = filter_protocol::build_filter_request(
        &request,
        &[&instance],
        &RouterGrpcFilterStreamConfig::default(),
        "contract".into(),
        100,
    );
    assert_eq!(filter.candidates[0].api_profile, "rt_asr_qwen_ws");
    let router = Router::new(
        BackendRegistry::new(vec![instance]),
        SelectionPolicy::WeightedRandom,
    );
    let snapshot = serde_json::to_value(debug::snapshot(&router)).unwrap();
    let backend = &snapshot["static_backends"][0];
    assert_eq!(backend["api_profile"], "rt_asr_qwen_ws");
    assert_eq!(backend["provider_name"], "my-company-asr");
    assert!(backend.get("kind").is_none());
    assert!(backend.get("provider").is_none());
}
