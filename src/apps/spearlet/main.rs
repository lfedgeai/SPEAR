//! SPEARlet main entry point
//! SPEARlet 主入口点

use clap::Parser;
use spear_next::config::init_tracing;
use spear_next::network::bound_listeners::BoundListeners;
use spear_next::network::listeners::ProcessListeners;
use spear_next::spearlet::ai::backend_assignment_controller::BackendAssignmentController;
use spear_next::spearlet::ai::credential_sync::CredentialSyncService;
use spear_next::spearlet::backend_reporter::BackendReportTrigger;
use spear_next::spearlet::backend_reporter::BackendReporterService;
use spear_next::spearlet::config::CliArgs;
use spear_next::spearlet::controller::ControllerGroup;
use spear_next::spearlet::execution::ai::engine_holder::{init_global, EngineHolder};
use spear_next::spearlet::execution::ai::router::grpc_filter_stream::RouterFilterStreamHub;
use spear_next::spearlet::execution::ai::router::Router;
use spear_next::spearlet::execution::ai::AiEngine;
use spear_next::spearlet::execution::runtime::{ResourcePoolConfig, RuntimeConfig, RuntimeType};
use spear_next::spearlet::grpc_server::GrpcServer;
use spear_next::spearlet::http_gateway::HttpGateway;
use spear_next::spearlet::mcp::registry_sync::McpRegistrySyncService;
use spear_next::spearlet::ollama_discovery::maybe_import_ollama_serving_models;
use spear_next::spearlet::registration::RegistrationService;
use spear_next::spearlet::shared_services::SpearletSharedServices;
use spear_next::spearlet::sms_connector::sms_channel_lazy;
use tonic::transport::Channel;

use std::sync::Arc;

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args = CliArgs::parse();
    let log_args = format!("{:?}", args);

    let app_cfg = spear_next::spearlet::config::AppConfig::load_with_cli(&args)?;
    let spearlet_cfg = app_cfg.spearlet;

    init_tracing(&spearlet_cfg.logging.to_logging_config()).unwrap();

    let max_blocking_threads = spearlet_cfg.max_blocking_threads.max(1);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .max_blocking_threads(max_blocking_threads)
        .build()?;

    runtime.block_on(run(args, log_args, spearlet_cfg))
}

async fn run(
    args: CliArgs,
    log_args: String,
    mut spearlet_cfg: spear_next::spearlet::config::SpearletConfig,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if spearlet_cfg.ai.discovery.ollama.enabled {
        match maybe_import_ollama_serving_models(&mut spearlet_cfg).await {
            Ok(n) => {
                if n > 0 {
                    tracing::info!(imported = n, "Imported Ollama serving models");
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "Ollama model import failed");
            }
        }
    }

    let sms_channel = if spearlet_cfg.sms_grpc_addr.trim().is_empty() {
        None
    } else {
        Some(sms_channel_lazy(&spearlet_cfg)?)
    };
    let config = Arc::new(spearlet_cfg.clone());

    let _ = spear_next::spearlet::ai::credential_resolver::init_global(&config);
    let ai_tls_skip_verify = spear_next::spearlet::ai::tls_settings::init_global(&config);

    tracing::info!("Starting SPEARlet with args: {}", log_args);

    tracing::info!("SPEARlet starting with:");
    tracing::info!("  - gRPC server on: {}", config.grpc.addr);
    tracing::info!("  - HTTP gateway on: {}", config.http.server.addr);
    tracing::info!("  - SMS gRPC target at: {}", config.sms_grpc_addr);
    tracing::info!("  - Node Name: {}", config.node_name);
    tracing::info!("  - Storage backend: {:?}", config.storage.backend);
    tracing::info!("  - Auto register: {}", config.auto_register);
    tracing::info!("  - AI insecure TLS skip verify: {}", ai_tls_skip_verify);

    let connect_requested = config.auto_register
        || args.sms_grpc_addr.is_some()
        || std::env::var("SPEARLET_SMS_GRPC_ADDR")
            .ok()
            .map(|v| !v.is_empty())
            .unwrap_or(false);

    let env = spear_next::spearlet::ai::collect_ai_global_environment(&config);
    let runtime_config = RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: std::collections::HashMap::new(),
        global_environment: env,
        spearlet_config: Some((*config).clone()),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    };
    let (registry, policy) =
        spear_next::spearlet::execution::ai::router::builder::build_registry_from_runtime_config(
            &runtime_config,
        );
    let grpc_filter_stream = runtime_config
        .spearlet_config
        .as_ref()
        .and_then(|cfg| {
            cfg.ai.router_grpc_filter_stream.clone().map(|mut f| {
                if f.enabled && f.addr.trim().is_empty() {
                    f.addr = cfg.sms_grpc_addr.clone();
                }
                f
            })
        })
        .map(RouterFilterStreamHub::init_global)
        .or_else(RouterFilterStreamHub::global)
        .filter(|h| h.config.enabled);
    let router = Router::new_with_filter(registry, policy, grpc_filter_stream);
    let engine = std::sync::Arc::new(AiEngine::new(router));
    let _holder = init_global(std::sync::Arc::new(EngineHolder::new(engine, 0)));

    let mut controllers = ControllerGroup::new();
    let backend_report_trigger = BackendReportTrigger::default();

    if let Some(ch) = sms_channel.clone() {
        controllers.register(Arc::new(McpRegistrySyncService::new(
            config.clone(),
            ch.clone(),
        )));
        let poll_ms = config.ai.backend_control_plane_sync.poll_interval_ms;
        let credential_sync =
            CredentialSyncService::new(ch.clone(), std::time::Duration::from_millis(poll_ms));
        controllers.register(credential_sync);

        let backend_assignment_controller = BackendAssignmentController::new(
            config.clone(),
            ch.clone(),
            std::time::Duration::from_millis(poll_ms),
            backend_report_trigger.clone(),
        );
        controllers.register(backend_assignment_controller);
    }

    let shared_services = SpearletSharedServices::new(config.clone(), sms_channel.clone()).await?;
    let grpc_server = GrpcServer::from_shared(shared_services.clone());

    let function_service = shared_services.function_service();
    let health_service = shared_services.health_service();

    let sockets = BoundListeners::bind(config.grpc.addr, config.http.server.addr, None).await?;
    let grpc_channel =
        Channel::from_shared(format!("http://{}", sockets.grpc.local_addr()?))?.connect_lazy();

    let http_gateway = HttpGateway::new(
        config.clone(),
        Arc::new(health_service),
        function_service.clone(),
        grpc_channel,
    );
    if connect_requested {
        let registration_service = RegistrationService::new(config.clone(), sms_channel.clone());
        registration_service.connect_to_sms().await?;
        if config.auto_register {
            controllers.register(Arc::new(registration_service));
        }
        let execution_manager = function_service.get_execution_manager();
        // Task cleanup converges from SMS state without a durable event cursor.
        // Task 清理根据 SMS 状态收敛，不依赖持久事件游标。
        controllers.register(Arc::new(spear_next::spearlet::TaskStateReconciler::new(
            execution_manager.clone(),
        )));
        // Assignment polling survives notification failures and follows controller shutdown.
        // 分配轮询不依赖通知成功，并随控制器组停止。
        controllers.register(Arc::new(
            spear_next::spearlet::task_assignments::TaskAssignmentReconciler::new(
                execution_manager,
            ),
        ));

        let backend_reporter = BackendReporterService::new(
            config.clone(),
            sms_channel.clone(),
            backend_report_trigger,
        );
        controllers.register(std::sync::Arc::new(backend_reporter));
    }

    // No listener or execution worker runs before fallible startup work finishes.
    // 可能失败的启动步骤完成前，不运行监听器或执行 worker。
    let shutdown = spear_next::network::shutdown_signal::shutdown_signal()?;
    let execution_workers = spear_next::spearlet::execution::manager::ExecutionWorkers::start(
        function_service.get_execution_manager(),
    )?;
    let mut listeners = ProcessListeners::with_grpc(|stop| grpc_server.serve(sockets.grpc, stop));
    listeners.add_http("Spearlet HTTP", |stop| {
        http_gateway.serve(sockets.http, stop)
    });
    let mut controllers = controllers.start();
    let stop_reason = tokio::select! {
        signal = shutdown => signal,
        error = controllers.unexpected_exit() => Err(error),
        failure = listeners.unexpected_exit() => Err(failure),
    };
    tracing::info!("SPEARlet shutting down");
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    let transport = listeners.shutdown(deadline).await;
    // Only close execution admission after the last transport handler returns.
    // 最后一个传输处理器返回后才关闭执行准入。
    let background = tokio::time::timeout_at(deadline, async {
        let (controllers, workers) =
            tokio::join!(controllers.shutdown(), execution_workers.shutdown());
        controllers?;
        workers?;
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    })
    .await
    .map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "Spearlet shutdown deadline exceeded",
        )
    });

    stop_reason?;
    transport?;
    background??;
    tracing::info!("SPEARlet shutdown complete");
    Ok(())
}
