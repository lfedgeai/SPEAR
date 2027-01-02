//! One publication/recovery contract for both native daemons and Linux images.
//! 原生 daemon 与 Linux 镜像共用同一份发布和恢复契约。
use super::{client, guest};
use client::{Endpoint, Files};
use spear_next::proto::{sms::*, spearlet::ExecutionStatus};
use std::time::Duration;
use tokio::time::timeout;

pub struct Published {
    identity: FsIdentity,
    entry: FsEntry,
    bytes: Vec<u8>,
}

impl Published {
    pub async fn verify(&self, sms: &Endpoint) {
        let mut files = Files::new(sms.channel().await);
        assert_eq!(
            files
                .stat(client::path(&self.identity, "/renamed"))
                .await
                .unwrap()
                .into_inner(),
            self.entry
        );
        assert_eq!(
            client::read(&mut files, &self.identity, "/renamed").await,
            self.bytes
        );
        missing(&mut files, &self.identity, "/never").await;
        missing(&mut files, &self.identity, "/shared").await;
    }
}

pub async fn publish(sms: &Endpoint, workers: &[Endpoint; 2], stale: i32) -> Published {
    let channel = sms.channel().await;
    let project = project_service_client::ProjectServiceClient::new(channel.clone())
        .create_project(CreateProjectRequest {
            name: "e2e-files".into(),
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner();
    let identity = FsIdentity {
        principal: Some(fs_identity::Principal::ProjectId(
            project.project_id.clone(),
        )),
        owner: "e2e-test".into(),
    };
    let mut files = Files::new(channel);
    files
        .settings(FsSettingsRequest {
            identity: Some(identity.clone()),
            agent_writable: Some(true),
        })
        .await
        .unwrap();
    let mut tasks = Vec::new();
    for label in ['A', 'B'] {
        let task = client::register(
            sms,
            &project.project_id,
            guest::module(label),
            &format!("writer-{label}"),
        )
        .await;
        for worker in workers {
            client::reconcile(worker.channel().await, &task).await;
        }
        tasks.push(task);
    }
    let seed = client::invoke(workers[0].channel().await, tasks[0].clone(), "seed").await;
    assert_eq!(seed.status, ExecutionStatus::Completed as i32, "{seed:?}");
    assert_eq!(
        client::read(&mut files, &identity, "/shared").await,
        b"\0\xff\r\n"
    );
    missing(&mut files, &identity, "/never").await;
    let original = files
        .stat(client::path(&identity, "/shared"))
        .await
        .unwrap()
        .into_inner();
    let left = client::invoke(workers[0].channel().await, tasks[0].clone(), "race");
    let right = client::invoke(workers[1].channel().await, tasks[1].clone(), "race");
    // Poll all three futures together; cancellation cannot leave detached invocations.
    // 一起轮询三个 future，取消时不会遗留脱离测试生命周期的调用。
    let (left, right, ()) = tokio::join!(left, right, async {
        await_markers(&mut files, &identity).await;
        let moved = files
            .r#move(FsMoveRequest {
                identity: Some(identity.clone()),
                path: "/shared".into(),
                destination: "/renamed".into(),
            })
            .await
            .unwrap()
            .into_inner();
        assert_eq!(moved.id, original.id);
        files
            .mkdir(client::path(&identity, "/release"))
            .await
            .unwrap();
    });
    for result in [left, right] {
        assert_eq!(
            result.status,
            ExecutionStatus::Completed as i32,
            "{result:?}"
        );
    }
    let l = result(&mut files, &identity, "/result-A").await;
    let r = result(&mut files, &identity, "/result-B").await;
    assert!(
        (l == 0 && r == -stale) || (r == 0 && l == -stale),
        "{l}, {r}"
    );
    let bytes = if l == 0 {
        b"\0\xff\r\nA"
    } else {
        b"\0\xff\r\nB"
    }
    .to_vec();
    assert_eq!(client::read(&mut files, &identity, "/renamed").await, bytes);
    let entry = files
        .stat(client::path(&identity, "/renamed"))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(entry.id, original.id);
    assert_eq!(entry.content_revision, 2);
    println!(
        "E2E_PUBLICATION {}",
        serde_json::json!({
            "project": project.project_id, "errors": [l, r],
            "node_id": entry.id, "content_revision": entry.content_revision,
            "bytes": bytes,
        })
    );
    Published {
        identity,
        entry,
        bytes,
    }
}

async fn result(files: &mut Files, identity: &FsIdentity, path: &str) -> i32 {
    i32::from_le_bytes(
        client::read(files, identity, path)
            .await
            .try_into()
            .unwrap(),
    )
}

async fn missing(files: &mut Files, identity: &FsIdentity, path: &str) {
    assert_eq!(
        files
            .stat(client::path(identity, path))
            .await
            .unwrap_err()
            .code(),
        tonic::Code::NotFound
    );
}

async fn await_markers(files: &mut Files, identity: &FsIdentity) {
    timeout(Duration::from_secs(15), async {
        for marker in ["/ready-A", "/ready-B"] {
            loop {
                match files.stat(client::path(identity, marker)).await {
                    Ok(_) => break,
                    Err(status) if status.code() == tonic::Code::NotFound => {}
                    Err(status) => panic!("{status}"),
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    })
    .await
    .expect("Both append sessions must open before release");
}
