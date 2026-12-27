//! Project-owned filesystem, independent from Objects / Project 自有文件系统，与 Objects 独立。
mod commit;
pub mod config;
mod config_env;
mod content;
mod directories;
mod io;
mod lifecycle;
mod model;
mod repository;
mod rpc;
mod service;
mod handles;
pub(crate) use rpc::ProjectFsRpc;
pub(crate) use service::ProjectFileSystem;
#[cfg(test)]
mod activation_tests;
#[cfg(test)]
mod backend_tests;
#[cfg(test)]
mod config_env_tests;
#[cfg(test)]
mod durability_tests;
#[cfg(test)]
mod http_tests;
#[cfg(test)]
mod rpc_tests;
#[cfg(test)]
mod runtime_tests;
#[cfg(all(test, feature = "sms-rustfs"))]
mod s3_tests;
#[cfg(test)]
mod service_tests;
#[cfg(test)]
mod handle_tests;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod transport_test_support;
