//! Project-owned filesystem, independent from Objects / Project 自有文件系统，与 Objects 独立。
pub mod config;
mod config_env;
mod content;
mod coordination;
mod directories;
mod domain_locks;
mod handles;
mod lock_plan;
mod maintenance;
mod model;
mod read_pins;
mod reads;
mod repository;
mod rpc;
mod rpc_writes;
mod service;
mod types;
mod upload_backend;
mod write_session;
mod writes;
pub(crate) use rpc::ProjectFsRpc;
pub(crate) use service::ProjectFileSystem;
#[cfg(test)]
mod activation_tests;
#[cfg(test)]
mod backend_tests;
#[cfg(test)]
mod config_env_tests;
#[cfg(test)]
mod content_version_tests;
#[cfg(test)]
mod durability_tests;
#[cfg(test)]
mod handle_tests;
#[cfg(test)]
mod http_tests;
// Physical fixture grouping preserves logical parents and test selectors.
// 夹具按物理目录归组，保留逻辑父模块与测试选择器。
#[cfg(all(test, feature = "sms-rustfs", feature = "rocksdb"))]
#[path = "test_support/process_backend.rs"]
mod process_backend;
#[cfg(all(test, feature = "sms-rustfs", feature = "rocksdb"))]
mod process_protocol_tests;
#[cfg(all(test, feature = "sms-rustfs", feature = "rocksdb"))]
#[path = "test_support/process.rs"]
mod process_support;
#[cfg(all(test, feature = "sms-rustfs", feature = "rocksdb"))]
mod process_tests;
#[cfg(test)]
mod rpc_tests;
#[cfg(test)]
mod runtime_tests;
#[cfg(all(test, feature = "sms-rustfs"))]
mod s3_tests;
#[cfg(test)]
mod service_tests;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
#[cfg(test)]
#[path = "test_support/http.rs"]
mod transport_test_support;
#[cfg(test)]
#[path = "test_support/write_driver.rs"]
mod write_fixture;
