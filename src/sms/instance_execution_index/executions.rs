//! Execution history and instance effects are committed with the record.
//! 执行历史及实例影响与执行记录一起提交。
use super::commit::put;
use super::*;

impl InstanceExecutionIndex {
    pub async fn upsert_execution_record(&self, exe: Execution) -> Result<(bool, i64), SmsError> {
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
        if let Some(old) = previous
            .as_ref()
            .filter(|old| old.updated_at_ms > exe.updated_at_ms)
        {
            return Ok((false, old.updated_at_ms));
        }
        let mut batch = Vec::new();
        if let Some(old) = previous {
            remove_history(&old, &mut batch);
            if old.instance_id != exe.instance_id {
                self.stage_recent(&old, false, &mut batch).await?;
            }
            if old.instance_id != exe.instance_id || old.task_id != exe.task_id {
                self.stage_execution_instance(&old, true, &mut batch)
                    .await?;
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
        self.stage_execution_instance(&exe, is_execution_terminal(exe.status), &mut batch)
            .await?;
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
        self.stage_execution_instance(&exe, true, &mut batch)
            .await?;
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

    async fn stage_execution_instance(
        &self,
        exe: &Execution,
        terminal: bool,
        batch: &mut Vec<KvMutation>,
    ) -> Result<(), SmsError> {
        let existing = self.load_instance(&exe.instance_id).await?;
        if terminal {
            let Some(mut inst) = existing
                .filter(|i| i.task_id == exe.task_id && i.current_execution_id == exe.execution_id)
            else {
                return Ok(());
            };
            let clock = inst
                .updated_at_ms
                .max(exe.updated_at_ms)
                .max(exe.completed_at_ms);
            if is_synthetic_execution_instance(&inst) {
                self.stage_tombstone(&inst.instance_id, &inst.task_id, clock, batch)
                    .await?;
            } else {
                inst.updated_at_ms = clock;
                inst.current_execution_id.clear();
                self.stage_instance(&inst, batch).await?;
            }
        } else if existing
            .as_ref()
            .is_none_or(is_synthetic_execution_instance)
        {
            // Execution reports cannot overwrite the metadata or heartbeat of a real instance.
            // 执行上报不能覆盖真实实例的元数据或心跳。
            let inst = synthetic_instance_from_execution(exe, exe.updated_at_ms);
            self.stage_instance(&inst, batch).await?;
        }
        Ok(())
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
