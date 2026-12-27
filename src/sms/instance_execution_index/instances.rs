//! Instance records and task membership share one commit.
//! 实例记录与任务成员关系共用一次提交。
use super::commit::put;
use super::*;

impl InstanceExecutionIndex {
    pub async fn upsert_instance_record(&self, inst: Instance) -> Result<(bool, i64), SmsError> {
        if inst.instance_id.is_empty() || inst.task_id.is_empty() || inst.node_uuid.is_empty() {
            return Err(SmsError::InvalidRequest(
                "instance_id, task_id, node_uuid are required".into(),
            ));
        }
        let guard = self.ready().await?;
        let mut batch = Vec::new();
        let result = self.stage_instance(&inst, &mut batch).await?;
        if result.0 {
            self.publish(batch, guard).await?;
        }
        Ok(result)
    }

    pub async fn tombstone_instance_record(
        &self,
        id: &str,
        task: &str,
        deleted_at_ms: i64,
    ) -> Result<(bool, i64), SmsError> {
        if id.is_empty() || task.is_empty() {
            return Err(SmsError::InvalidRequest(
                "instance_id and task_id are required".into(),
            ));
        }
        let guard = self.ready().await?;
        let mut batch = Vec::new();
        let result = self
            .stage_tombstone(id, task, deleted_at_ms, &mut batch)
            .await?;
        if result.0 {
            self.publish(batch, guard).await?;
        }
        Ok(result)
    }

    pub(super) async fn stage_instance(
        &self,
        inst: &Instance,
        batch: &mut Vec<KvMutation>,
    ) -> Result<(bool, i64), SmsError> {
        let previous = self.load_instance(&inst.instance_id).await?;
        let latest = previous
            .as_ref()
            .map(|i| i.updated_at_ms)
            .into_iter()
            .chain(self.instance_tombstone_ms(&inst.instance_id).await?)
            .max();
        if let Some(clock) = latest.filter(|clock| *clock > inst.updated_at_ms) {
            return Ok((false, clock));
        }
        if let Some(old) = previous.filter(|i| i.task_id != inst.task_id) {
            self.stage_membership(&old.task_id, &inst.instance_id, None, batch)
                .await?;
        }
        put(
            batch,
            format!("{INSTANCE_KEY_PREFIX}{}", inst.instance_id),
            &stored_instance_record_from_proto(inst),
        )?;
        batch.push(KvMutation::Delete(format!(
            "{INSTANCE_TOMBSTONE_KEY_PREFIX}{}",
            inst.instance_id
        )));
        self.stage_membership(&inst.task_id, &inst.instance_id, Some(inst), batch)
            .await?;
        Ok((true, inst.updated_at_ms))
    }

    pub(super) async fn stage_tombstone(
        &self,
        id: &str,
        task: &str,
        deleted_at_ms: i64,
        batch: &mut Vec<KvMutation>,
    ) -> Result<(bool, i64), SmsError> {
        let previous = self.load_instance(id).await?;
        let latest = previous
            .as_ref()
            .map(|i| i.updated_at_ms)
            .into_iter()
            .chain(self.instance_tombstone_ms(id).await?)
            .max()
            .unwrap_or_default();
        if latest > deleted_at_ms {
            return Ok((false, latest));
        }
        batch.push(KvMutation::Delete(format!("{INSTANCE_KEY_PREFIX}{id}")));
        batch.push(KvMutation::Put(
            format!("{INSTANCE_TOMBSTONE_KEY_PREFIX}{id}"),
            deleted_at_ms.to_string().into_bytes(),
        ));
        // Use stored ownership too; an outdated request must not leave dangling membership.
        // 同时采用已存归属，过时请求不能留下悬空成员关系。
        if let Some(old) = previous.filter(|i| i.task_id != task) {
            self.stage_membership(&old.task_id, id, None, batch).await?;
        }
        self.stage_membership(task, id, None, batch).await?;
        Ok((true, deleted_at_ms))
    }

    async fn stage_membership(
        &self,
        task: &str,
        id: &str,
        inst: Option<&Instance>,
        batch: &mut Vec<KvMutation>,
    ) -> Result<(), SmsError> {
        let key = format!("{IDX_TASK_ACTIVE_INSTANCES_PREFIX}{task}");
        // Two instance effects in one execution move may update the same task.
        // 一次执行迁移的两个实例影响可能更新同一任务。
        let staged = batch.iter().rev().find_map(|mutation| match mutation {
            KvMutation::Put(k, value) if k == &key => Some(value),
            _ => None,
        });
        let mut list = match staged {
            Some(bytes) => serialization::deserialize::<Vec<StoredInstanceSummary>>(bytes)?,
            None => self.load_vec::<StoredInstanceSummary>(&key).await?,
        };
        list.retain(|s| s.instance_id != id);
        // Freshness is evaluated by queries, never against another reporter's clock.
        // 新鲜度由查询判断，不使用其他上报者的时钟裁剪成员。
        if let Some(inst) =
            inst.filter(|i| crate::sms::is_instance_live(i.status) && i.last_seen_ms > 0)
        {
            list.push(StoredInstanceSummary {
                instance_id: inst.instance_id.clone(),
                node_uuid: inst.node_uuid.clone(),
                status: inst.status,
                last_seen_ms: inst.last_seen_ms,
                current_execution_id: inst.current_execution_id.clone(),
                bootstrapped: inst.bootstrapped,
            });
        }
        put(batch, key, &list)
    }
}
