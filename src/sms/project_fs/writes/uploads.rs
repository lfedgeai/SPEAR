//! Durable Prepare and lease-bounded tickets precede verification at Commit.
//! 持久 Prepare 与租期内票据先于 Commit 的上传验证。
use crate::sms::project_fs::{
    service::ProjectFileSystem,
    upload_backend::unsupported,
    write_session::{FrozenUpload, WriteSession},
};
use tonic::Status;

#[cfg(feature = "sms-rustfs")]
use {
    super::WriteChange,
    crate::{
        sms::project_fs::{
            types::FsAccessContext,
            upload_backend::{parse_id, upload_status},
            write_session::WriteState,
        },
        storage::content::upload::{UploadSpec, UploadTicket},
    },
    std::time::Duration,
};

impl ProjectFileSystem {
    pub(in crate::sms::project_fs) fn require_direct_uploads(&self) -> Result<(), Status> {
        #[cfg(feature = "sms-rustfs")]
        if self.uploads.is_some() {
            return Ok(());
        }
        Err(unsupported())
    }

    #[cfg(feature = "sms-rustfs")]
    pub(in crate::sms::project_fs) async fn prepare_upload(
        &self,
        access: &FsAccessContext,
        id: &str,
        upload: FrozenUpload,
    ) -> Result<(WriteSession, UploadTicket), Status> {
        let store = self.uploads.as_ref().ok_or_else(unsupported)?;
        let spec = UploadSpec::new(upload.size, upload.sha256, &upload.content_type)
            .map_err(upload_status)?;
        let session = self
            .change_write(access, id, WriteChange::Prepare(upload))
            .await?;
        if !matches!(session.state, WriteState::Prepared { .. }) {
            return Err(Status::failed_precondition("Write is not prepared"));
        }
        // A capability never outlives its durable protection lease.
        // 上传能力的有效期绝不超过持久化保护租期。
        let remaining = (session.expires_at_ms - chrono::Utc::now().timestamp_millis()) / 1000;
        if remaining < 1 {
            return Err(Status::failed_precondition("Write lease is expiring"));
        }
        let ticket = store
            .prepare(
                parse_id(&access.project)?,
                parse_id(id)?,
                &spec,
                Duration::from_secs((remaining as u64).min(120)),
            )
            .await
            .map_err(upload_status)?;
        Ok((session, ticket))
    }

    pub(in crate::sms::project_fs) async fn verify_upload(
        &self,
        session: &WriteSession,
        upload: &FrozenUpload,
    ) -> Result<(), Status> {
        #[cfg(feature = "sms-rustfs")]
        {
            let store = self.uploads.as_ref().ok_or_else(unsupported)?;
            let spec = UploadSpec::new(upload.size, upload.sha256, &upload.content_type)
                .map_err(upload_status)?;
            return store
                .verify(
                    parse_id(&session.access.project)?,
                    parse_id(&session.id)?,
                    &spec,
                )
                .await
                .map_err(upload_status);
        }
        #[cfg(not(feature = "sms-rustfs"))]
        {
            let _ = (session, upload);
            Err(unsupported())
        }
    }
}
