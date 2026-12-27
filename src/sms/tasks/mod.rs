//! Task application use cases, independent of transport servers.
//! Task 应用用例，不依赖协议服务器。

mod creation;
mod domain;
mod lifecycle;
mod mutation_tracker;
pub(crate) mod placement;
mod queries;
pub(crate) mod query_filter;
mod registration;
mod registry;
#[cfg(test)]
pub(crate) mod test_support;
pub(crate) mod transport;

pub(crate) use creation::NewTask;
pub(crate) use domain::TaskDomainContext;
pub(crate) use lifecycle::{DeletionCompletion, DeletionOutcome, TaskLifecycle, TaskObservation};
pub(crate) use mutation_tracker::TaskMutationTracker;
pub(crate) use queries::{TaskQueries, TaskQueryError};
pub(crate) use registration::{RegisterTask, RegistrationError};
pub(crate) use registry::TaskRegistry;
