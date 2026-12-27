//! HTTP handlers for SPEAR Metadata Server
//! SPEAR元数据服务器的HTTP处理器
//!
//! This module contains HTTP request handlers for different API endpoints
//! 此模块包含不同API端点的HTTP请求处理器

pub mod common;
pub mod console_ui;
pub mod docs;
pub mod endpoint_gateway;
pub mod execution_artifacts;
pub mod execution_captures;
pub mod execution_index;
pub mod execution_logs;
pub mod gateway_runtime;
pub mod gateway_trigger;
pub mod health;
pub mod node;
pub mod objects;
pub mod placement;
pub mod resource;
pub mod stream;
pub mod task;

// Re-export all public items from each module / 重新导出每个模块的所有公共项
pub use common::*;
pub use console_ui::*;
pub use docs::*;
pub use endpoint_gateway::*;
pub use execution_artifacts::*;
pub use execution_captures::*;
pub use execution_index::*;
pub use execution_logs::*;
pub use gateway_runtime::*;
pub use gateway_trigger::*;
pub use health::*;
pub use node::*;
pub use objects::*;
pub use placement::*;
pub use resource::*;
pub use task::*;
