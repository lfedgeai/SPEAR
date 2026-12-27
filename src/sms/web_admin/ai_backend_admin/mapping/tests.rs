//! Write mapping contracts / 写入映射契约。
use super::{
    ai_backend_proto_from_body, parse_ai_backend_desired_state, AiBackendLlamaCppLocalWriteBody,
    AiBackendLocalRuntimeWriteBody, AiBackendRemoteConfig, AiBackendRemoteWriteBody,
    AiBackendSpecBody, AiBackendVllmLocalWriteBody, AiBackendWriteBody, BackendHosting,
    BackendManagementMode, Probe,
};

fn proto_struct_string_field<'a>(
    value: Option<&'a prost_types::Struct>,
    field_name: &str,
) -> Option<&'a str> {
    value
        .and_then(|inner| inner.fields.get(field_name))
        .and_then(|field| field.kind.as_ref())
        .and_then(|kind| match kind {
            prost_types::value::Kind::StringValue(value) => Some(value.as_str()),
            _ => None,
        })
}

#[test]
fn ai_backend_proto_from_body_preserves_provider_identity_and_api_profile() {
    let record = ai_backend_proto_from_body(
        AiBackendWriteBody {
            display_name: "Local llama.cpp".to_string(),
            provider_name: "llamacpp".to_string(),
            model: "qwen".to_string(),
            hosting: "local".to_string(),
            api_profile: "llamacpp".to_string(),
            management_mode: None,
            credential_ref: None,
            desired_state: None,
            spec: AiBackendSpecBody {
                base_url: Some(String::new()),
                operations: vec!["chat_completions".to_string()],
                features: None,
                transports: None,
                weight: None,
                priority: None,
            },
            labels: None,
            local: Some(AiBackendLocalRuntimeWriteBody::LlamaCpp(
                AiBackendLlamaCppLocalWriteBody {
                    model_url: None,
                    model_path: Some("/models/qwen.gguf".to_string()),
                    skip_download: None,
                    download_timeout_s: None,
                    server_mode: None,
                    server_cmd: None,
                    server_cmd_args: None,
                    threads: None,
                    ctx_size: None,
                    ready_probe: None,
                    start_timeout_s: None,
                },
            )),
            remote: None,
            metadata: Some(serde_json::json!({})),
        },
        "backend-1".to_string(),
    )
    .expect("body should accept domain values");

    assert_eq!(record.provider_name, "llamacpp");
    assert_eq!(record.api_profile, "llamacpp");
    assert_eq!(
        record
            .spec
            .as_ref()
            .expect("spec should exist")
            .provider_name,
        "llamacpp"
    );
    assert_eq!(
        record.spec.as_ref().expect("spec should exist").api_profile,
        "llamacpp"
    );
}

#[test]
fn desired_state_and_management_mode_use_shared_domain_parsers() {
    assert_eq!(
        parse_ai_backend_desired_state("enabled").expect("enabled should parse") as i32,
        crate::proto::sms::AiBackendDesiredState::Enabled as i32
    );
    assert_eq!(
        BackendManagementMode::parse("sms_remote")
            .expect("mode should parse")
            .to_proto_enum() as i32,
        crate::proto::sms::AiBackendManagementMode::SmsRemote as i32
    );
    assert_eq!(
        BackendManagementMode::default_for_hosting(BackendHosting::Local).to_proto_enum() as i32,
        crate::proto::sms::AiBackendManagementMode::SmsLocal as i32
    );
}

#[test]
fn ai_backend_proto_from_body_normalizes_llamacpp_metadata_scalars() {
    let record = ai_backend_proto_from_body(
        AiBackendWriteBody {
            display_name: "Local llama.cpp".to_string(),
            provider_name: "llamacpp".to_string(),
            model: "qwen".to_string(),
            hosting: "local".to_string(),
            api_profile: "llamacpp".to_string(),
            management_mode: None,
            credential_ref: None,
            desired_state: None,
            spec: AiBackendSpecBody {
                base_url: Some(String::new()),
                operations: vec!["chat_completions".to_string()],
                features: None,
                transports: None,
                weight: None,
                priority: None,
            },
            labels: None,
            local: Some(AiBackendLocalRuntimeWriteBody::LlamaCpp(
                AiBackendLlamaCppLocalWriteBody {
                    model_url: Some(" https://models.example.com/qwen.gguf ".to_string()),
                    model_path: None,
                    skip_download: Some(true),
                    download_timeout_s: Some(45),
                    server_mode: Some(" RAW ".to_string()),
                    server_cmd: None,
                    server_cmd_args: Some("--port 8080".to_string()),
                    threads: Some(8),
                    ctx_size: Some(4096),
                    ready_probe: Some(" HTTP ".to_string()),
                    start_timeout_s: None,
                },
            )),
            remote: None,
            metadata: Some(serde_json::json!({
                "extra_key": "preserve-me"
            })),
        },
        "backend-1".to_string(),
    )
    .expect("body should normalize metadata");

    assert_eq!(
        proto_struct_string_field(record.metadata.as_ref(), "model_url"),
        Some("https://models.example.com/qwen.gguf")
    );
    assert_eq!(
        proto_struct_string_field(record.metadata.as_ref(), "skip_download"),
        Some("true")
    );
    assert_eq!(
        proto_struct_string_field(record.metadata.as_ref(), "download_timeout_s"),
        Some("45")
    );
    assert_eq!(
        proto_struct_string_field(record.metadata.as_ref(), "server_mode"),
        Some("raw")
    );
    assert_eq!(
        proto_struct_string_field(record.metadata.as_ref(), "threads"),
        Some("8")
    );
    assert_eq!(
        proto_struct_string_field(record.metadata.as_ref(), "ctx_size"),
        Some("4096")
    );
    assert_eq!(
        proto_struct_string_field(record.metadata.as_ref(), "ready_probe"),
        Some("http")
    );
    assert_eq!(
        proto_struct_string_field(record.metadata.as_ref(), "extra_key"),
        Some("preserve-me")
    );
}

#[test]
fn ai_backend_proto_from_body_rejects_raw_llamacpp_mode_without_args() {
    let err = ai_backend_proto_from_body(
        AiBackendWriteBody {
            display_name: "Local llama.cpp".to_string(),
            provider_name: "llamacpp".to_string(),
            model: "qwen".to_string(),
            hosting: "local".to_string(),
            api_profile: "llamacpp".to_string(),
            management_mode: None,
            credential_ref: None,
            desired_state: None,
            spec: AiBackendSpecBody {
                base_url: Some(String::new()),
                operations: vec!["chat_completions".to_string()],
                features: None,
                transports: None,
                weight: None,
                priority: None,
            },
            labels: None,
            local: Some(AiBackendLocalRuntimeWriteBody::LlamaCpp(
                AiBackendLlamaCppLocalWriteBody {
                    model_url: None,
                    model_path: None,
                    skip_download: None,
                    download_timeout_s: None,
                    server_mode: Some("raw".to_string()),
                    server_cmd: None,
                    server_cmd_args: None,
                    threads: None,
                    ctx_size: None,
                    ready_probe: None,
                    start_timeout_s: None,
                },
            )),
            remote: None,
            metadata: Some(serde_json::json!({})),
        },
        "backend-1".to_string(),
    )
    .expect_err("raw mode without args should fail");

    assert_eq!(
        err,
        "llamacpp metadata server_mode=raw requires server_cmd_args"
    );
}

#[test]
fn llamacpp_preflight_request_accepts_typed_metadata_scalars() {
    let Probe::Local(request) = Probe::new(
        AiBackendWriteBody {
            display_name: "Local llama.cpp".to_string(),
            provider_name: "llamacpp".to_string(),
            model: "qwen".to_string(),
            hosting: "local".to_string(),
            api_profile: "llamacpp".to_string(),
            management_mode: None,
            credential_ref: None,
            desired_state: None,
            spec: AiBackendSpecBody {
                base_url: Some(String::new()),
                operations: vec!["chat_completions".to_string()],
                features: None,
                transports: None,
                weight: None,
                priority: None,
            },
            labels: None,
            local: Some(AiBackendLocalRuntimeWriteBody::LlamaCpp(
                AiBackendLlamaCppLocalWriteBody {
                    model_url: Some("https://models.example.com/qwen.gguf".to_string()),
                    model_path: None,
                    skip_download: Some(false),
                    download_timeout_s: Some(30),
                    server_mode: None,
                    server_cmd: None,
                    server_cmd_args: None,
                    threads: None,
                    ctx_size: None,
                    ready_probe: None,
                    start_timeout_s: None,
                },
            )),
            remote: None,
            metadata: Some(serde_json::json!({})),
        },
        None,
    )
    .expect("preflight request should parse typed metadata") else {
        panic!("expected local probe")
    };

    assert_eq!(request.runtime, "llamacpp");
    assert_eq!(request.model, "qwen");
    assert_eq!(
        request.model_url.as_deref(),
        Some("https://models.example.com/qwen.gguf")
    );
    assert_eq!(request.skip_download, Some(false));
    assert_eq!(request.download_timeout_s, Some(30));
}

#[test]
fn ai_backend_proto_from_body_normalizes_vllm_local_body() {
    let record = ai_backend_proto_from_body(
        AiBackendWriteBody {
            display_name: "Local vLLM".to_string(),
            provider_name: "vllm".to_string(),
            model: "qwen2.5".to_string(),
            hosting: "local".to_string(),
            api_profile: "vllm".to_string(),
            management_mode: None,
            credential_ref: None,
            desired_state: None,
            spec: AiBackendSpecBody {
                base_url: Some("http://127.0.0.1:8000".to_string()),
                operations: vec!["chat_completions".to_string()],
                features: None,
                transports: None,
                weight: None,
                priority: None,
            },
            labels: None,
            local: Some(AiBackendLocalRuntimeWriteBody::Vllm(
                AiBackendVllmLocalWriteBody {
                    mode: Some(" OpenAI ".to_string()),
                    managed_externally: Some(false),
                },
            )),
            remote: None,
            metadata: Some(serde_json::json!({
                "extra_key": "preserve-me"
            })),
        },
        "backend-2".to_string(),
    )
    .expect("body should normalize vllm local input");

    assert_eq!(
        proto_struct_string_field(record.metadata.as_ref(), "mode"),
        Some("openai")
    );
    assert_eq!(
        proto_struct_string_field(record.metadata.as_ref(), "managed_externally"),
        Some("false")
    );
    assert_eq!(
        proto_struct_string_field(record.metadata.as_ref(), "extra_key"),
        Some("preserve-me")
    );
}

#[test]
fn ai_backend_proto_from_body_rejects_mismatched_local_runtime_body() {
    let err = ai_backend_proto_from_body(
        AiBackendWriteBody {
            display_name: "Local llama.cpp".to_string(),
            provider_name: "llamacpp".to_string(),
            model: "qwen".to_string(),
            hosting: "local".to_string(),
            api_profile: "llamacpp".to_string(),
            management_mode: None,
            credential_ref: None,
            desired_state: None,
            spec: AiBackendSpecBody {
                base_url: Some(String::new()),
                operations: vec!["chat_completions".to_string()],
                features: None,
                transports: None,
                weight: None,
                priority: None,
            },
            labels: None,
            local: Some(AiBackendLocalRuntimeWriteBody::Vllm(
                AiBackendVllmLocalWriteBody {
                    mode: Some("openai".to_string()),
                    managed_externally: Some(false),
                },
            )),
            remote: None,
            metadata: Some(serde_json::json!({})),
        },
        "backend-3".to_string(),
    )
    .expect_err("mismatched local provider body should fail");

    assert_eq!(
        err,
        "local.runtime must be llamacpp for api_profile llamacpp"
    );
}

#[test]
fn ai_backend_proto_from_body_rejects_duplicate_local_llamacpp_sources() {
    let err = ai_backend_proto_from_body(
        AiBackendWriteBody {
            display_name: "Local llama.cpp".to_string(),
            provider_name: "llamacpp".to_string(),
            model: "qwen".to_string(),
            hosting: "local".to_string(),
            api_profile: "llamacpp".to_string(),
            management_mode: None,
            credential_ref: None,
            desired_state: None,
            spec: AiBackendSpecBody {
                base_url: Some(String::new()),
                operations: vec!["chat_completions".to_string()],
                features: None,
                transports: None,
                weight: None,
                priority: None,
            },
            labels: None,
            local: Some(AiBackendLocalRuntimeWriteBody::LlamaCpp(
                AiBackendLlamaCppLocalWriteBody {
                    model_url: Some("https://models.example.com/qwen.gguf".to_string()),
                    model_path: None,
                    skip_download: Some(false),
                    download_timeout_s: None,
                    server_mode: None,
                    server_cmd: None,
                    server_cmd_args: None,
                    threads: None,
                    ctx_size: None,
                    ready_probe: None,
                    start_timeout_s: None,
                },
            )),
            remote: None,
            metadata: Some(serde_json::json!({
                "model_url": "https://duplicate.example.com/qwen.gguf"
            })),
        },
        "backend-local-dup".to_string(),
    )
    .expect_err("duplicate local structured and metadata fields should fail");

    assert_eq!(
        err,
        "local llamacpp structured input cannot be combined with metadata keys: model_url"
    );
}

#[test]
fn ai_backend_proto_from_body_requires_local_structured_input_for_llamacpp() {
    let err = ai_backend_proto_from_body(
        AiBackendWriteBody {
            display_name: "Local llama.cpp".to_string(),
            provider_name: "llamacpp".to_string(),
            model: "qwen".to_string(),
            hosting: "local".to_string(),
            api_profile: "llamacpp".to_string(),
            management_mode: None,
            credential_ref: None,
            desired_state: None,
            spec: AiBackendSpecBody {
                base_url: Some("http://127.0.0.1:8080/v1".to_string()),
                operations: vec!["chat_completions".to_string()],
                features: None,
                transports: None,
                weight: None,
                priority: None,
            },
            labels: None,
            local: None,
            remote: None,
            metadata: Some(serde_json::json!({
                "model_path": "/models/qwen.gguf"
            })),
        },
        "backend-local-required".to_string(),
    )
    .expect_err("llamacpp should require structured local input");

    assert_eq!(
        err,
        "local.runtime and local.config are required for api_profile llamacpp"
    );
}

#[test]
fn ai_backend_proto_from_body_resolves_remote_openai_body() {
    let record = ai_backend_proto_from_body(
        AiBackendWriteBody {
            display_name: "Remote OpenAI".to_string(),
            provider_name: "openai".to_string(),
            model: "gpt-4o-mini".to_string(),
            hosting: "remote".to_string(),
            api_profile: "chat_http".to_string(),
            management_mode: None,
            credential_ref: None,
            desired_state: None,
            spec: AiBackendSpecBody {
                base_url: Some(String::new()),
                operations: vec![],
                features: Some(vec![]),
                transports: Some(vec![]),
                weight: None,
                priority: None,
            },
            labels: None,
            local: None,
            remote: Some(AiBackendRemoteWriteBody {
                config: AiBackendRemoteConfig {
                    base_url: Some(" https://api.openai.com/v1 ".to_string()),
                    credential_ref: Some("openai-prod".to_string()),
                    operations: Some(vec!["chat_completions".to_string()]),
                    features: Some(vec!["streaming".to_string()]),
                    transports: Some(vec!["http".to_string()]),
                },
            }),
            metadata: Some(serde_json::json!({})),
        },
        "backend-4".to_string(),
    )
    .expect("body should resolve remote openai input");

    let spec = record.spec.as_ref().expect("spec should exist");
    assert_eq!(spec.base_url, "https://api.openai.com/v1");
    assert_eq!(spec.operations, vec!["chat_completions"]);
    assert_eq!(spec.features, vec!["streaming"]);
    assert_eq!(spec.transports, vec!["http"]);
    assert_eq!(record.credential_ref.as_deref(), Some("openai-prod"));
}

#[test]
fn ai_backend_proto_from_body_rejects_duplicate_remote_operations() {
    let err = ai_backend_proto_from_body(
        AiBackendWriteBody {
            display_name: "Remote OpenAI".to_string(),
            provider_name: "openai".to_string(),
            model: "gpt-4o-mini".to_string(),
            hosting: "remote".to_string(),
            api_profile: "chat_http".to_string(),
            management_mode: None,
            credential_ref: None,
            desired_state: None,
            spec: AiBackendSpecBody {
                base_url: Some(String::new()),
                operations: vec!["chat_completions".to_string()],
                features: None,
                transports: None,
                weight: None,
                priority: None,
            },
            labels: None,
            local: None,
            remote: Some(AiBackendRemoteWriteBody {
                config: AiBackendRemoteConfig {
                    base_url: Some("http://ollama.local:11434".to_string()),
                    credential_ref: None,
                    operations: Some(vec!["chat_completions".to_string()]),
                    features: None,
                    transports: Some(vec!["http".to_string()]),
                },
            }),
            metadata: Some(serde_json::json!({})),
        },
        "backend-5".to_string(),
    )
    .expect_err("duplicate remote operations should fail");

    assert_eq!(
        err,
        "remote openai structured input cannot be combined with legacy fields: spec.operations"
    );
}

#[test]
fn ai_backend_proto_from_body_rejects_duplicate_remote_openai_sources() {
    let err = ai_backend_proto_from_body(
        AiBackendWriteBody {
            display_name: "Remote OpenAI".to_string(),
            provider_name: "openai".to_string(),
            model: "gpt-4o-mini".to_string(),
            hosting: "remote".to_string(),
            api_profile: "chat_http".to_string(),
            management_mode: None,
            credential_ref: Some("legacy-openai".to_string()),
            desired_state: None,
            spec: AiBackendSpecBody {
                base_url: Some("https://legacy.example.com/v1".to_string()),
                operations: vec!["chat_completions".to_string()],
                features: Some(vec!["streaming".to_string()]),
                transports: Some(vec!["http".to_string()]),
                weight: None,
                priority: None,
            },
            labels: None,
            local: None,
            remote: Some(AiBackendRemoteWriteBody {
                config: AiBackendRemoteConfig {
                    base_url: Some("https://api.openai.com/v1".to_string()),
                    credential_ref: Some("openai-prod".to_string()),
                    operations: Some(vec!["chat_completions".to_string()]),
                    features: Some(vec!["streaming".to_string()]),
                    transports: Some(vec!["http".to_string()]),
                },
            }),
            metadata: Some(serde_json::json!({})),
        },
        "backend-remote-dup".to_string(),
    )
    .expect_err("duplicate remote structured and legacy fields should fail");

    assert_eq!(
        err,
        "remote openai structured input cannot be combined with legacy fields: spec.base_url, credential_ref, spec.operations, spec.features, spec.transports"
    );
}

#[test]
fn ai_backend_proto_from_body_requires_remote_structured_input_for_openai() {
    let err = ai_backend_proto_from_body(
        AiBackendWriteBody {
            display_name: "Remote OpenAI".to_string(),
            provider_name: "openai".to_string(),
            model: "gpt-4o-mini".to_string(),
            hosting: "remote".to_string(),
            api_profile: "chat_http".to_string(),
            management_mode: None,
            credential_ref: None,
            desired_state: None,
            spec: AiBackendSpecBody {
                base_url: Some("https://api.openai.com/v1".to_string()),
                operations: vec!["chat_completions".to_string()],
                features: Some(vec!["streaming".to_string()]),
                transports: Some(vec!["http".to_string()]),
                weight: None,
                priority: None,
            },
            labels: None,
            local: None,
            remote: None,
            metadata: Some(serde_json::json!({})),
        },
        "backend-remote-required".to_string(),
    )
    .expect_err("openai should require structured remote input");

    assert_eq!(err, "remote.config is required");
}
