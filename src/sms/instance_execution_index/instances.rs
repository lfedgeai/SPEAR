//! Instance records and task membership share one commit.
//! 实例记录与任务成员关系共用一次提交。
use super::commit::put;
use super::*;
use crate::proto::sms::RetirementOutcome;

impl InstanceExecutionIndex {
    // Includes expired and starting members for deletion, independently of UI pagination.
    // 删除流程读取所有成员，包括过期与启动中的实例，不依赖界面分页。
    pub(crate) async fn task_members(
        &self,
        task: &str,
    ) -> Result<Vec<crate::proto::sms::InstanceSummary>, SmsError> {
        let _guard = self.ready().await?;
        Ok(self
            .load_vec::<StoredInstanceSummary>(&format!("{IDX_TASK_ACTIVE_INSTANCES_PREFIX}{task}"))
            .await?
            .into_iter()
            .map(|s| InstanceSummary {
                instance_id: s.instance_id,
                node_uuid: s.node_uuid,
                status: s.status,
                last_seen_ms: s.last_seen_ms,
                current_execution_id: s.current_execution_id,
                bootstrapped: s.bootstrapped,
            })
            .collect())
    }
    #[cfg(test)]
    pub(crate) async fn observe_instance(&self, inst: Instance) -> Result<(bool, i64), SmsError> {
        self.observe(
            inst.updated_at_ms.max(1) as u64,
            inst.last_seen_ms,
            true,
            inst,
        )
        .await
    }

    pub(crate) async fn observe(
        &self,
        sequence: u64,
        received: i64,
        admit: bool,
        inst: Instance,
    ) -> Result<(bool, i64), SmsError> {
        if sequence == 0 {
            return Err(SmsError::InvalidRequest(
                "observation sequence must be positive".into(),
            ));
        }
        if inst.instance_id.is_empty() || inst.task_id.is_empty() || inst.node_uuid.is_empty() {
            return Err(SmsError::InvalidRequest(
                "instance_id, task_id, node_uuid are required".into(),
            ));
        }
        let guard = self.ready().await?;
        let key = format!("{INSTANCE_KEY_PREFIX}{}", inst.instance_id);
        match self.load::<InstanceRecord>(&key).await? {
            Some(InstanceRecord::Retired { retired_at, .. }) => return Ok((false, retired_at)),
            Some(InstanceRecord::Present {
                snapshot,
                sequence: prior,
                ..
            }) => {
                let previous = proto_instance_from_stored(snapshot);
                if previous.task_id != inst.task_id
                    || previous.node_uuid != inst.node_uuid
                    || prior >= sequence
                    || (previous.status == InstanceStatus::Terminating as i32
                        && previous.status != inst.status)
                {
                    return Ok((
                        prior == sequence && previous == inst,
                        previous.updated_at_ms,
                    ));
                }
            }
            None if !admit => return Ok((false, 0)),
            None => {}
        }
        if inst.status == InstanceStatus::Terminated as i32 {
            return Ok((false, 0));
        }
        let mut batch = Vec::new();
        put(
            &mut batch,
            key,
            &InstanceRecord::Present {
                snapshot: stored_instance_record_from_proto(&inst),
                sequence,
                received,
            },
        )?;
        let inst = Instance {
            last_seen_ms: received,
            ..inst
        };
        self.stage_membership(&inst.task_id, &inst.instance_id, Some(&inst), &mut batch)
            .await?;
        self.publish(batch, guard).await?;
        Ok((true, inst.updated_at_ms))
    }

    pub(crate) async fn retire(
        &self,
        id: &str,
        task: &str,
        node: &str,
        reason: RetirementReason,
        now: i64,
    ) -> Result<RetirementOutcome, SmsError> {
        if id.is_empty() || task.is_empty() || node.is_empty() {
            return Err(SmsError::InvalidRequest(
                "retirement requires instance, task and node".into(),
            ));
        }
        let guard = self.ready().await?;
        let key = format!("{INSTANCE_KEY_PREFIX}{id}");
        let retired_at = match self.load::<InstanceRecord>(&key).await? {
            Some(InstanceRecord::Present { snapshot, .. })
                if snapshot.task_id != task || snapshot.node_uuid != node =>
            {
                return Ok(RetirementOutcome::OwnerConflict)
            }
            Some(InstanceRecord::Retired {
                task_id,
                node_uuid,
                reason: prior,
                retired_at,
            }) => {
                if task_id != task || node_uuid != node {
                    return Ok(RetirementOutcome::OwnerConflict);
                }
                if prior == reason || prior == RetirementReason::RuntimeStopped {
                    return Ok(RetirementOutcome::AlreadyRetired);
                }
                retired_at
            }
            _ => now,
        };
        let mut batch = Vec::new();
        put(
            &mut batch,
            key,
            &InstanceRecord::Retired {
                task_id: task.into(),
                node_uuid: node.into(),
                reason,
                retired_at,
            },
        )?;
        self.stage_membership(task, id, None, &mut batch).await?;
        self.publish(batch, guard).await?;
        Ok(RetirementOutcome::Applied)
    }

    async fn stage_membership(
        &self,
        task: &str,
        id: &str,
        inst: Option<&Instance>,
        batch: &mut Vec<KvMutation>,
    ) -> Result<(), SmsError> {
        let key = format!("{IDX_TASK_ACTIVE_INSTANCES_PREFIX}{task}");
        let mut list = self.load_vec::<StoredInstanceSummary>(&key).await?;
        list.retain(|s| s.instance_id != id);
        // Freshness is evaluated by queries, never against another reporter's clock.
        // 新鲜度由查询判断，不使用其他上报者的时钟裁剪成员。
        if let Some(inst) = inst {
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
