//! gRPC server implementation for spearlet
//! spearlet的gRPC服务器实现

use std::sync::Arc;
use tonic::transport::Channel;
use tonic::transport::Server;

use tracing::{error, info};

use crate::proto::spearlet::execution_service_server::ExecutionServiceServer;
use crate::proto::spearlet::instance_service_server::InstanceServiceServer;
use crate::proto::spearlet::invocation_service_server::InvocationServiceServer;
use crate::proto::spearlet::object_service_server::ObjectServiceServer;
use crate::spearlet::config::SpearletConfig;
use crate::spearlet::function_service::FunctionServiceImpl;
use crate::spearlet::object_service::ObjectServiceImpl;
use crate::spearlet::shared_services::SpearletSharedServices;

/// gRPC server for spearlet / spearlet的gRPC服务器
pub struct GrpcServer {
    /// Shared service graph backing this listener / 为当前 listener 提供支撑的共享服务图
    shared_services: SpearletSharedServices,
}

impl GrpcServer {
    /// Create new gRPC server / 创建新的gRPC服务器
    pub async fn new(
        config: Arc<SpearletConfig>,
        sms_channel: Option<Channel>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let shared_services = SpearletSharedServices::new(config, sms_channel).await?;
        Ok(Self::from_shared(shared_services))
    }

    /// Create gRPC server from an explicit shared service graph /
    /// 使用显式共享服务图创建 gRPC 服务器
    pub fn from_shared(shared_services: SpearletSharedServices) -> Self {
        Self { shared_services }
    }

    /// Get object service snapshot / 获取对象服务快照
    pub fn get_object_service(&self) -> ObjectServiceImpl {
        self.shared_services.object_service()
    }

    /// Get function service snapshot / 获取函数服务快照
    pub fn get_function_service(&self) -> FunctionServiceImpl {
        self.shared_services.function_service()
    }

    /// Start gRPC server / 启动gRPC服务器
    pub async fn start(self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let listener =
            tokio::net::TcpListener::bind(self.shared_services.config().grpc.addr).await?;
        self.serve(listener, std::future::pending()).await
    }

    /// Start gRPC server with shutdown signal / 使用关闭信号启动gRPC服务器
    pub async fn serve<F>(
        self,
        listener: tokio::net::TcpListener,
        shutdown: F,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        info!("Starting gRPC server on {}", listener.local_addr()?);
        let incoming = crate::network::bound_listeners::grpc_incoming(listener)?;
        let server = self
            .router()
            .serve_with_incoming_shutdown(incoming, shutdown);

        match server.await {
            Ok(_) => {
                info!("gRPC server stopped gracefully");
                Ok(())
            }
            Err(e) => {
                error!("gRPC server error: {}", e);
                Err(Box::new(e))
            }
        }
    }

    fn router(self) -> tonic::transport::server::Router {
        let config = self.shared_services.config();

        let object_service = ObjectServiceServer::new(self.shared_services.object_service())
            .max_decoding_message_size(config.storage.max_object_size as usize)
            .max_encoding_message_size(config.storage.max_object_size as usize);

        let invocation_service =
            InvocationServiceServer::new(self.shared_services.function_service())
                .max_decoding_message_size(config.storage.max_object_size as usize)
                .max_encoding_message_size(config.storage.max_object_size as usize);

        let execution_service =
            ExecutionServiceServer::new(self.shared_services.function_service())
                .max_decoding_message_size(config.storage.max_object_size as usize)
                .max_encoding_message_size(config.storage.max_object_size as usize);

        let instance_service = InstanceServiceServer::new(self.shared_services.instance_service())
            .max_decoding_message_size(config.storage.max_object_size as usize)
            .max_encoding_message_size(config.storage.max_object_size as usize);

        // Served by the same transport as the execution and object services.
        // 与执行服务、对象服务使用同一传输入口。
        let (_, health) = tonic_health::server::health_reporter();
        Server::builder()
            .add_service(health)
            .add_service(object_service)
            .add_service(invocation_service)
            .add_service(execution_service)
            .add_service(instance_service)
    }
}

/// Health service for monitoring / 用于监控的健康服务
pub struct HealthService {
    object_service: ObjectServiceImpl,
    function_service: FunctionServiceImpl,
}

impl HealthService {
    pub fn new<T, U>(object_service: T, function_service: U) -> Self
    where
        T: Into<ObjectServiceImpl>,
        U: Into<FunctionServiceImpl>,
    {
        Self {
            object_service: object_service.into(),
            function_service: function_service.into(),
        }
    }

    /// Get current health status / 获取当前健康状态
    pub async fn get_health_status(&self) -> HealthStatus {
        let object_stats = self.object_service.get_stats().await;
        let function_stats = self.function_service.get_stats().await;
        HealthStatus {
            status: "healthy".to_string(),
            object_count: object_stats.object_count,
            total_object_size: object_stats.total_size,
            pinned_object_count: object_stats.pinned_count,
            task_count: function_stats.task_count,
            execution_count: function_stats.execution_count,
            running_executions: function_stats.running_executions,
        }
    }
}

/// Health status information / 健康状态信息
#[derive(Debug, Clone)]
pub struct HealthStatus {
    pub status: String,
    pub object_count: usize,
    pub total_object_size: u64,
    pub pinned_object_count: usize,
    pub task_count: usize,
    pub execution_count: usize,
    pub running_executions: usize,
}
