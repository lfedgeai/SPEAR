//! Test-only trusted transport construction and local observations.
//! 仅用于测试的可信传输构造与本地观测。
use super::*;

impl TaskFilesClient {
    /// Age the real admission, keeping the production deadline and opening path unchanged.
    /// 调整真实准入的年龄，保持生产截止时间与打开流程不变。
    #[cfg(feature = "sms-rustfs")]
    pub(crate) async fn open_aged_for_test(
        &self,
        path: &str,
        mode: FsOpenMode,
        age: std::time::Duration,
    ) -> Result<FsOpenResponse, Status> {
        let mut slot = self.runtime.admit(&self.owner)?;
        slot.created -= age;
        self.open_admitted(path, mode, None, slot).await
    }

    #[cfg(feature = "sms-rustfs")]
    pub(crate) fn pending_projects_for_test(&self) -> BTreeSet<String> {
        self.owner.projects.lock().clone()
    }

    /// Reach only the publication control after a completed test upload.
    /// 测试上传完成后仅进入发布控制。
    pub(crate) async fn commit_for_test(&self, project: &str, id: &str) -> Result<FsEntry, Status> {
        Ok(self
            .client
            .clone()
            .commit_write(timed(FsWriteHandle {
                identity: Some(self.identity.clone()),
                project_id: project.into(),
                write_id: id.into(),
            }))
            .await?
            .into_inner())
    }

    /// Prepare the real upload before pausing only the publication batch.
    /// 先完成真实上传，随后只暂停发布批次。
    pub(crate) async fn prepare_for_test(&self, id: &str) {
        let write = self
            .runtime
            .get(&self.identity, &self.endpoint, id)
            .unwrap();
        let frozen = write.freeze().unwrap();
        let response = self
            .client
            .clone()
            .prepare_upload(timed(FsPrepareUploadRequest {
                handle: Some(write.handle.clone()),
                size: frozen.bytes.len() as u64,
                sha256: frozen.sha256.to_vec(),
                content_type: "application/octet-stream".into(),
            }))
            .await
            .unwrap()
            .into_inner();
        let ticket = response.ticket.unwrap();
        let mut request = reqwest::Client::new()
            .put(ticket.url)
            .body(frozen.bytes.clone());
        for (name, value) in ticket.headers {
            request = request.header(name, value);
        }
        assert!(request.send().await.unwrap().status().is_success());
    }

    pub(crate) fn for_test(
        endpoint: &str,
        identity: FsIdentity,
        runtime: Arc<ProjectFilesRuntime>,
    ) -> Self {
        let principal = match identity.principal.as_ref().unwrap() {
            fs_identity::Principal::TaskId(id) => format!("task:{id}"),
            fs_identity::Principal::ProjectId(id) => format!("project:{id}"),
        };
        runtime.start_maintenance();
        Self {
            client: ProjectFileSystemServiceClient::new(
                Channel::from_shared(format!("http://{endpoint}"))
                    .unwrap()
                    .connect_lazy(),
            ),
            endpoint: endpoint.into(),
            owner: runtime
                .execution(endpoint, &principal, &identity.owner)
                .unwrap(),
            runtime,
            identity,
        }
    }
}
