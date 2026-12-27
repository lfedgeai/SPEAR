//! Local execution observations and instance membership. No guards escape this module.
//! 本地执行状态与实例成员关系；本模块不向外暴露锁。
use super::super::{
    execution_status::ExecutionPublicStatus, ExecutionError, ExecutionResponse, ExecutionResult,
};
use dashmap::{mapref::entry::Entry, DashMap};
use std::{
    collections::HashSet,
    time::{Duration, SystemTime},
};

#[derive(Default)]
pub(super) struct ExecutionState {
    responses: DashMap<String, Record>,
    active: DashMap<String, HashSet<String>>,
}

struct Record {
    response: ExecutionResponse,
    finishing: bool,
    // Cancellation is observable before the worker and runtime actually exit.
    // 取消先对外可见，工作线程与运行时随后才会真正退出。
    worker_done: bool,
    runtime_done: bool,
}

impl ExecutionState {
    pub(super) fn admit(&self, response: ExecutionResponse) -> ExecutionResult<()> {
        match self.responses.entry(response.execution_id.clone()) {
            Entry::Occupied(e) => Err(ExecutionError::InvalidRequest {
                message: format!("execution already exists: {}", e.key()),
            }),
            Entry::Vacant(e) => {
                e.insert(Record {
                    response,
                    finishing: false,
                    worker_done: false,
                    runtime_done: false,
                });
                Ok(())
            }
        }
    }
    pub(super) fn start(&self, id: &str, instance: Option<&str>) -> ExecutionResult<()> {
        let mut record =
            self.responses
                .get_mut(id)
                .ok_or_else(|| ExecutionError::InvalidRequest {
                    message: format!("execution not found: {id}"),
                })?;
        let r = &mut record.response;
        if r.is_completed() {
            return Err(ExecutionError::ExecutionTerminated {
                message: r
                    .error_message
                    .clone()
                    .unwrap_or_else(|| "execution already finished".into()),
            });
        }
        r.status = "running".into();
        r.timestamp = SystemTime::now();
        if let Some(instance) = instance {
            r.instance_id = instance.into();
            self.active
                .entry(instance.into())
                .or_default()
                .insert(id.into());
        }
        Ok(())
    }
    pub(super) fn cancel(&self, id: &str, reason: Option<&str>) -> ExecutionResult<bool> {
        let mut row = self
            .responses
            .get_mut(id)
            .ok_or_else(|| ExecutionError::InvalidRequest {
                message: format!("execution not found: {id}"),
            })?;
        if row.finishing || row.response.is_completed() {
            return Ok(false);
        }
        row.response.status = "cancelled".into();
        row.response.error_message = Some(reason.unwrap_or("execution terminated").into());
        row.response.timestamp = SystemTime::now();
        super::super::host_api::termination::register_execution_termination_request(
            id,
            -libc::ECANCELED,
            reason.map(str::to_owned),
        );
        Ok(true)
    }
    /// Choose once before final log/report I/O. An earlier cancellation keeps its reason.
    /// 在最终日志与上报 I/O 前确定结果；已生效的取消保留原始原因。
    pub(super) fn settle(
        &self,
        id: &str,
        status: super::RuntimeExecutionStatus,
        reason: &mut Option<String>,
    ) -> super::FinalExecutionState {
        if let Some(mut row) = self.responses.get_mut(id) {
            row.finishing = true;
            if row.response.status == "cancelled" {
                reason.clone_from(&row.response.error_message);
                return super::FinalExecutionState::from_runtime_status(
                    super::RuntimeExecutionStatus::Cancelled,
                );
            }
        }
        super::FinalExecutionState::from_runtime_status(status)
    }
    pub(super) fn worker_result(&self, response: ExecutionResponse) {
        if let Some(mut row) = self.responses.get_mut(&response.execution_id) {
            row.worker_done = true;
            row.runtime_done |= response.is_completed();
            if row.runtime_done {
                super::super::host_api::termination::clear_execution_termination_request(
                    &response.execution_id,
                );
            }
            if !row.response.is_completed() {
                row.response = response;
            }
        }
    }
    pub(super) fn runtime_result(&self, response: ExecutionResponse) {
        if let Some(mut row) = self.responses.get_mut(&response.execution_id) {
            row.runtime_done = true;
            super::super::host_api::termination::clear_execution_termination_request(
                &response.execution_id,
            );
            if !row.response.is_completed() {
                row.response = response;
            }
        }
    }
    pub(super) fn worker_error(
        &self,
        id: &str,
        error: &ExecutionError,
        duration: u64,
    ) -> Option<ExecutionResponse> {
        if let Some(mut row) = self.responses.get_mut(id) {
            row.worker_done = true;
            row.runtime_done = true;
            super::super::host_api::termination::clear_execution_termination_request(id);
            let r = &mut row.response;
            if !r.is_completed() {
                r.status = super::FinalExecutionState::from_runtime_status(
                    super::super::execution_finalize::error_status(error),
                )
                .public_status
                .into();
                r.error_message = Some(error.to_string());
                r.execution_time_ms = duration;
                r.timestamp = SystemTime::now();
            }
            return Some(r.clone());
        }
        None
    }
    pub(super) fn unbind(&self, instance: &str, id: &str) {
        self.active.remove_if_mut(instance, |_, ids| {
            ids.remove(id);
            ids.is_empty()
        });
    }
    pub(super) fn active_ids(&self, instance: &str) -> Vec<String> {
        self.active
            .get(instance)
            .map(|ids| ids.iter().cloned().collect())
            .unwrap_or_default()
    }
    pub(super) fn get(&self, id: &str) -> Option<ExecutionResponse> {
        self.responses.get(id).map(|r| r.response.clone())
    }
    pub(super) fn counts(&self) -> (u64, u64) {
        let (mut pending, mut running) = (0, 0);
        for row in &self.responses {
            match ExecutionPublicStatus::from_public_str(&row.response.status) {
                ExecutionPublicStatus::Pending => pending += 1,
                ExecutionPublicStatus::Running => running += 1,
                _ => {}
            }
        }
        (pending, running)
    }
    pub(super) fn page(
        &self,
        task: Option<&str>,
        invocation: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> (Vec<ExecutionResponse>, usize) {
        let mut items: Vec<_> = self
            .responses
            .iter()
            .filter(|r| {
                task.is_none_or(|t| r.response.task_id == t)
                    && invocation.is_none_or(|i| r.response.invocation_id == i)
            })
            .map(|r| r.response.clone())
            .collect();
        items.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
        let total = items.len();
        (items.into_iter().skip(offset).take(limit).collect(), total)
    }
    pub(super) fn expire(&self, now: SystemTime, ttl: Duration) {
        self.responses.retain(|_, r| {
            !(r.worker_done
                && r.runtime_done
                && now
                    .duration_since(r.response.timestamp)
                    .is_ok_and(|age| age > ttl))
        });
    }
}
