/// Public MCP runtime facade modules live under the standard directory-based module tree.
/// MCP 运行时对外入口采用标准的目录模块结构，避免使用过渡性的路径重定向。
pub(crate) mod budgets;
pub mod builtin;
pub mod client;
pub mod policy;
pub mod registry_sync;
pub mod task_subset;
