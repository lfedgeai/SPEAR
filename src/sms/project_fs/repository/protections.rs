//! Durable content claims fence pins and publication before remote deletion.
//! 持久化内容认领在远端删除前隔离 pin 与发布。
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::sms::project_fs) enum ContentState {
    Active,
    Deleting,
}

fn state_key(project: &str, content: &str) -> String {
    format!("project:fs:content_state:{project}:{content}")
}

impl ProjectFsRepository {
    pub(in crate::sms::project_fs) async fn content_state(
        &self,
        project: &str,
        content: &str,
    ) -> Result<Option<ContentState>, Status> {
        self.value(&state_key(project, content))
            .await?
            .map(|bytes| {
                serde_json::from_slice(&bytes)
                    .map_err(|_| Status::data_loss("Invalid filesystem content state"))
            })
            .transpose()
    }

    pub(super) async fn activate_content(
        &self,
        project: &str,
        content: &str,
        mutations: &mut Vec<KvMutation>,
    ) -> Result<(), Status> {
        match self.content_state(project, content).await? {
            Some(ContentState::Deleting) => Err(Status::aborted("Content is being deleted")),
            Some(ContentState::Active) => Ok(()),
            None => {
                mutations.push(KvMutation::Put(
                    state_key(project, content),
                    b"\"active\"".to_vec(),
                ));
                Ok(())
            }
        }
    }

    pub(in crate::sms::project_fs) async fn has_pins(
        &self,
        project: &str,
        content: &str,
    ) -> Result<bool, Status> {
        // Time is not evidence of release: only a terminal batch can remove a pin.
        // 时间不证明保护已释放，只有终态批次才能移除 pin。
        Ok(!self
            .page(
                &format!("project:fs:content_pin:{project}:{content}:"),
                None,
                1,
            )
            .await?
            .is_empty())
    }

    pub(in crate::sms::project_fs) async fn claim_content(
        &self,
        project: &str,
        content: &str,
        guards: PublicationGuards,
    ) -> Result<bool, Status> {
        if self.has_content(project, content).await? || self.has_pins(project, content).await? {
            return Ok(false);
        }
        if self.content_state(project, content).await? != Some(ContentState::Deleting) {
            self.publish(
                vec![KvMutation::Put(
                    state_key(project, content),
                    b"\"deleting\"".to_vec(),
                )],
                guards,
            )
            .await?;
        }
        Ok(true)
    }
}
