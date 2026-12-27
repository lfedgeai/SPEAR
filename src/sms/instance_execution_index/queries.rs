//! Consistent index queries / 一致的索引查询。
use super::*;

impl InstanceExecutionIndex {
    pub async fn get_instance(&self, instance_id: &str) -> Result<Option<Instance>, SmsError> {
        let _guard = self.ready().await?;
        self.load_instance(instance_id).await
    }

    pub async fn list_all_instances(&self) -> Result<Vec<Instance>, SmsError> {
        let _guard = self.ready().await?;
        let mut out = Vec::new();
        for pair in self.kv.scan_prefix(INSTANCE_KEY_PREFIX).await? {
            let rec: StoredInstanceRecord = serialization::deserialize(&pair.value)?;
            out.push(proto_instance_from_stored(rec));
        }
        out.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));
        Ok(out)
    }

    pub async fn get_execution(&self, execution_id: &str) -> Result<Option<Execution>, SmsError> {
        let _guard = self.ready().await?;
        self.load_execution(execution_id).await
    }

    pub async fn list_task_instances(
        &self,
        task_id: &str,
        now_ms: i64,
        limit: usize,
        page_token: &str,
    ) -> Result<(Vec<InstanceSummary>, String), SmsError> {
        let _guard = self.ready().await?;
        let key = format!("{}{}", IDX_TASK_ACTIVE_INSTANCES_PREFIX, task_id);
        let list = self.load_vec::<StoredInstanceSummary>(&key).await?;
        let mut filtered: Vec<StoredInstanceSummary> = Vec::new();
        for summary in list {
            let Some(instance) = self.load_instance(&summary.instance_id).await? else {
                continue;
            };
            if instance.task_id != task_id {
                continue;
            }
            if !is_instance_active_and_fresh(
                instance.status,
                instance.last_seen_ms,
                now_ms,
                self.stale_after_ms,
            ) {
                continue;
            }
            let canonical = StoredInstanceSummary {
                instance_id: instance.instance_id,
                node_uuid: instance.node_uuid,
                status: instance.status,
                last_seen_ms: instance.last_seen_ms,
                current_execution_id: instance.current_execution_id,
                bootstrapped: instance.bootstrapped,
            };
            filtered.push(canonical);
        }
        filtered.sort_by(|a, b| b.last_seen_ms.cmp(&a.last_seen_ms));

        let offset = parse_offset(page_token);
        let limit = limit.max(1);
        let end = offset.saturating_add(limit).min(filtered.len());
        let page: Vec<InstanceSummary> = if offset >= filtered.len() {
            Vec::new()
        } else {
            filtered[offset..end]
                .iter()
                .cloned()
                .map(|s| InstanceSummary {
                    instance_id: s.instance_id,
                    node_uuid: s.node_uuid,
                    status: s.status,
                    last_seen_ms: s.last_seen_ms,
                    current_execution_id: s.current_execution_id,
                    bootstrapped: s.bootstrapped,
                })
                .collect()
        };
        let next = if end < filtered.len() {
            end.to_string()
        } else {
            String::new()
        };
        Ok((page, next))
    }

    pub async fn list_instance_executions(
        &self,
        instance_id: &str,
        limit: usize,
        page_token: &str,
    ) -> Result<InstanceExecutionHistoryPage, SmsError> {
        let _guard = self.ready().await?;
        let stored = self.load_recent_executions_view(instance_id).await?;
        let mut list = stored.summaries;
        list.sort_by(|a, b| b.started_at_ms.cmp(&a.started_at_ms));

        let offset = parse_offset(page_token);
        let limit = limit.max(1);
        let end = offset.saturating_add(limit).min(list.len());
        let executions: Vec<ExecutionSummary> = if offset >= list.len() {
            Vec::new()
        } else {
            list[offset..end]
                .iter()
                .cloned()
                .map(|s| ExecutionSummary {
                    execution_id: s.execution_id,
                    task_id: s.task_id,
                    status: s.status,
                    started_at_ms: s.started_at_ms,
                    completed_at_ms: s.completed_at_ms,
                    function_name: s.function_name,
                })
                .collect()
        };
        let next_page_token = if end < list.len() {
            end.to_string()
        } else {
            String::new()
        };
        Ok(InstanceExecutionHistoryPage {
            executions,
            next_page_token,
            retention: ExecutionHistoryRetentionSnapshot {
                retention_limited: stored.retention.is_some(),
                evicted_before_started_at_ms: stored
                    .retention
                    .map(|marker| marker.evicted_before_started_at_ms)
                    .unwrap_or(0),
                retention_limit: self.max_recent_executions_per_instance,
            },
        })
    }

    pub async fn list_executions(
        &self,
        task_id: Option<&str>,
        status: Option<&str>,
        limit: usize,
        page_token: &str,
    ) -> Result<(Vec<Execution>, String), SmsError> {
        let _guard = self.ready().await?;
        let task_filter = task_id
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let status_filter = status
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        let prefix = execution_history_index_prefix(task_filter.as_deref());
        let start_key = if page_token.is_empty() {
            prefix.clone()
        } else {
            next_index_cursor(page_token)
        };
        let end_key = index_prefix_end(&prefix);
        let mut executions = Vec::new();
        let mut cursor = start_key;
        let mut next = String::new();
        let batch_limit = limit.max(1).max(64);
        while executions.len() < limit.max(1).saturating_add(1) {
            let pairs = self
                .kv
                .range(
                    &RangeOptions::new()
                        .start_key(cursor.clone())
                        .end_key(end_key.clone())
                        .limit(batch_limit),
                )
                .await?;
            if pairs.is_empty() {
                break;
            }

            let mut last_key = String::new();
            let mut last_returned_key = String::new();
            for pair in pairs.iter() {
                last_key = pair.key.clone();
                let execution_id = String::from_utf8(pair.value.clone()).map_err(|e| {
                    SmsError::Serialization(format!("invalid execution archive index value: {}", e))
                })?;
                let Some(exe) = self.load_execution(&execution_id).await? else {
                    continue;
                };
                if let Some(status_filter) = status_filter.as_ref() {
                    let public_status =
                        crate::sms::execution_status_to_public_str(exe.status).to_ascii_lowercase();
                    if public_status != *status_filter {
                        continue;
                    }
                }
                executions.push(exe);
                if executions.len() <= limit.max(1) {
                    last_returned_key = last_key.clone();
                }
                if executions.len() > limit.max(1) {
                    next = last_returned_key;
                    break;
                }
            }
            if !next.is_empty() {
                break;
            }
            if last_key.is_empty() || pairs.len() < batch_limit {
                break;
            }
            cursor = next_index_cursor(&last_key);
        }
        if executions.len() > limit.max(1) {
            executions.truncate(limit.max(1));
        }
        Ok((executions, next))
    }
}
