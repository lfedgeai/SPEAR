//! SMS (SPEAR Metadata Server) main entry point
//! SMS (SPEAR元数据服务器) 主入口点

use clap::Parser;
use spear_next::config::init_tracing;
use spear_next::network::bound_listeners::BoundListeners;
use spear_next::network::listeners::ProcessListeners;
use spear_next::sms::config::{CliArgs, SmsConfig};
use spear_next::sms::execution_logs::init_execution_logs_dir;
use spear_next::sms::gateway::ExecutionStreamRegistry;
use spear_next::sms::grpc_server::GrpcServer;
use spear_next::sms::http_gateway::HttpGateway;
use spear_next::sms::maintenance::SmsMaintenance;
use spear_next::sms::service::{SmsProcessSharedState, SmsServiceImpl};
use spear_next::sms::services::{NodeService, ResourceService};
use spear_next::sms::session_trigger_store::SessionTriggerStore;
use spear_next::sms::web_admin::WebAdminServer;
use std::sync::Arc;
use tokio::sync::RwLock;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Parse command line arguments / 解析命令行参数
    let args = CliArgs::parse();

    // Store args values for logging before they are moved / 在参数被移动之前存储参数值用于日志记录
    let log_args = format!("{:?}", args);

    // Load configuration with home-first, then CLI override /
    // 先从主目录加载配置，其次使用命令行覆盖
    let cfg = SmsConfig::load_with_cli(&args)?;
    let config = Arc::new(cfg);

    init_execution_logs_dir(&config.execution_logs_dir);

    // Initialize logging with configuration / 使用配置初始化日志
    init_tracing(&config.logging.to_logging_config())?;

    tracing::info!("Starting SMS server with args: {}", log_args);

    tracing::info!("SMS server starting with:");
    tracing::info!("  - gRPC server on: {}", config.grpc.addr);
    tracing::info!("  - HTTP gateway on: {}", config.http.addr);
    tracing::info!("  - Database type: {:?}", config.database.db_type);
    tracing::info!("  - Database path: {:?}", config.database.path);
    tracing::info!("  - Enable Swagger: {}", config.enable_swagger);

    // Initialize services / 初始化服务
    let node_service = NodeService::new();
    let resource_service = ResourceService::new();
    let process_shared_state = SmsProcessSharedState::new();
    // Create SMS service collection / 创建SMS服务集合
    let sms_service = SmsServiceImpl::new_with_process_shared_state(
        Arc::new(RwLock::new(node_service)),
        Arc::new(resource_service),
        config.clone(),
        process_shared_state,
    )
    .await?;

    if !config.mcp.dir.is_empty() {
        let loaded = sms_service.bootstrap_mcp_from_dir(&config.mcp.dir).await?;
        tracing::info!(loaded, dir = %config.mcp.dir, "MCP servers loaded from directory");
    }
    let sockets = BoundListeners::bind(
        config.grpc.addr,
        config.http.addr,
        config.enable_web_admin.then_some(config.web_admin.addr),
    )
    .await?;
    let grpc_addr = sockets.grpc.local_addr()?;
    let http_addr = sockets.http.local_addr()?;
    let shutdown = spear_next::network::shutdown_signal::shutdown_signal()?;
    let mut maintenance = SmsMaintenance::start(&sms_service);
    // All transports share one object store and consumer repository.
    // 所有传输入口共享同一对象存储及消费者仓储。
    let shared_blob_store = sms_service.blob_store();
    let shared_object_consumer_repository = sms_service.object_consumer_repository();
    let shared_session_trigger_store =
        SessionTriggerStore::with_limits(config.gateway_read_model.session_trigger_store);
    let shared_execution_stream_registry = ExecutionStreamRegistry::new();

    // Initialize gRPC server / 初始化gRPC服务器
    let grpc_server = GrpcServer::new(grpc_addr, sms_service);
    let mut listeners = ProcessListeners::with_grpc(|stop| grpc_server.serve(sockets.grpc, stop));

    // Initialize HTTP gateway / 初始化HTTP网关
    let http_gateway = HttpGateway::new(
        config.clone(),
        shared_session_trigger_store.clone(),
        shared_execution_stream_registry.clone(),
        shared_object_consumer_repository.clone(),
        shared_blob_store.clone(),
    );
    listeners.add_http("SMS HTTP", |stop| {
        http_gateway.serve(sockets.http, grpc_addr, stop)
    });

    // Initialize Web Admin (optional) / 初始化Web管理页面（可选）
    if let Some(admin) = sockets.admin {
        let web_admin_server = WebAdminServer::new(
            grpc_addr,
            config.clone(),
            config.max_upload_bytes as usize,
            shared_blob_store,
            shared_session_trigger_store,
            shared_execution_stream_registry,
            shared_object_consumer_repository,
        );
        listeners.add_http("Web Admin", |stop| web_admin_server.serve(admin, stop));
    }

    tracing::info!("SMS listener tasks launched");
    tracing::info!("gRPC server: http://{}", grpc_addr);
    tracing::info!("HTTP gateway: http://{}", http_addr);
    if config.enable_console {
        tracing::info!("SPEAR Console: http://{}/console", http_addr);
    }
    if config.enable_swagger {
        tracing::info!("Swagger UI: http://{}/swagger-ui", http_addr);
    }

    let stop_reason = tokio::select! {
        signal = shutdown => signal,
        failure = maintenance.unexpected_exit() => Err(failure),
        failure = listeners.unexpected_exit() => Err(failure),
    };
    tracing::info!("SMS server shutting down");
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    let transport = listeners.shutdown(deadline).await;
    let maintenance_result = tokio::time::timeout_at(deadline, maintenance.shutdown()).await;
    stop_reason?;
    transport?;
    maintenance_result.map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "SMS maintenance or Task writes did not drain before the shutdown deadline",
        )
    })??;
    Ok(())
}
