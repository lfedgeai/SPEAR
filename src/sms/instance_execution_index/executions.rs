//! Execution reports update history, never node observations.
//! 执行报告只更新执行历史，不修改节点观测。
use super::commit::put;
use super::*;

impl InstanceExecutionIndex {
    pub async fn upsert_execution_record(&self, exe: Execution) -> Result<(bool, i64), SmsError> {
        self.write_execution(exe, None).await
    }

    // A stale scan must never overwrite a concurrently received completion.
    // 过期扫描不得覆盖并发到达的真实执行结果。
    pub(crate) async fn reconcile_execution(
        &self,
        observed: &Execution,
        terminal: Execution,
    ) -> Result<bool, SmsError> {
        Ok(self.write_execution(terminal, Some(observed)).await?.0)
    }

    async fn write_execution(
        &self,
        exe: Execution,
        expected: Option<&Execution>,
    ) -> Result<(bool, i64), SmsError> {
        if exe.execution_id.is_empty()
            || exe.task_id.is_empty()
            || exe.node_uuid.is_empty()
            || exe.instance_id.is_empty()
        {
            return Err(SmsError::InvalidRequest(
                "execution_id, task_id, node_uuid, instance_id are required".into(),
            ));
        }
        let guard = self.ready().await?;
        let previous = self.load_execution(&exe.execution_id).await?;
        if expected.is_some() && previous.as_ref() != expected {
            return Ok((false, previous.map_or(0, |old| old.updated_at_ms)));
        }
        if let Some(old) = previous.as_ref().filter(|old| {
            let confirms_inferred_result = expected.is_none()
                && is_execution_terminal(exe.status)
                && old
                    .metadata
                    .get("stale_running_reconciled")
                    .is_some_and(|v| v == "true");
            (old.updated_at_ms > exe.updated_at_ms && !confirms_inferred_result)
                || (is_execution_terminal(old.status) && !is_execution_terminal(exe.status))
        }) {
            return Ok((false, old.updated_at_ms));
        }
        let mut batch = Vec::new();
        if let Some(old) = previous {
            remove_history(&old, &mut batch);
            if old.instance_id != exe.instance_id {
                self.stage_recent(&old, false, &mut batch).await?;
            }
        }
        let record = stored_execution_record_from_proto(&exe);
        put(
            &mut batch,
            format!("{EXECUTION_KEY_PREFIX}{}", exe.execution_id),
            &record,
        )?;
        for task in [None, Some(exe.task_id.as_str())] {
            batch.push(KvMutation::Put(
                execution_history_index_key(task, &record),
                exe.execution_id.as_bytes().to_vec(),
            ));
        }
        self.stage_recent(&exe, true, &mut batch).await?;
        self.publish(batch, guard).await?;
        Ok((true, exe.updated_at_ms))
    }

    pub async fn delete_execution_record(&self, id: &str) -> Result<Option<Execution>, SmsError> {
        let guard = self.ready().await?;
        let Some(exe) = self.load_execution(id).await? else {
            return Ok(None);
        };
        let mut batch = vec![KvMutation::Delete(format!("{EXECUTION_KEY_PREFIX}{id}"))];
        remove_history(&exe, &mut batch);
        self.stage_recent(&exe, false, &mut batch).await?;
        self.publish(batch, guard).await?;
        Ok(Some(exe))
    }

    async fn stage_recent(
        &self,
        exe: &Execution,
        insert: bool,
        batch: &mut Vec<KvMutation>,
    ) -> Result<(), SmsError> {
        let mut view = self.load_recent_executions_view(&exe.instance_id).await?;
        view.summaries
            .retain(|s| s.execution_id != exe.execution_id);
        if insert {
            view.summaries.push(StoredExecutionSummary {
                execution_id: exe.execution_id.clone(),
                task_id: exe.task_id.clone(),
                status: exe.status,
                started_at_ms: exe.started_at_ms,
                completed_at_ms: exe.completed_at_ms,
                function_name: exe.function_name.clone(),
            });
        }
        view.summaries
            .sort_by(|a, b| b.started_at_ms.cmp(&a.started_at_ms));
        let limit = self.max_recent_executions_per_instance;
        if view.summaries.len() > limit {
            let evicted = view.summaries[limit].started_at_ms;
            view.retention = Some(StoredExecutionRetentionMarker {
                evicted_before_started_at_ms: view
                    .retention
                    .map(|r| r.evicted_before_started_at_ms.max(evicted))
                    .unwrap_or(evicted),
            });
            view.summaries.truncate(limit);
        }
        put(
            batch,
            format!("{IDX_INSTANCE_RECENT_EXECUTIONS_PREFIX}{}", exe.instance_id),
            &view,
        )
    }
}

fn remove_history(exe: &Execution, batch: &mut Vec<KvMutation>) {
    let record = stored_execution_record_from_proto(exe);
    for task in [None, Some(exe.task_id.as_str())] {
        batch.push(KvMutation::Delete(execution_history_index_key(
            task, &record,
        )));
    }
}
