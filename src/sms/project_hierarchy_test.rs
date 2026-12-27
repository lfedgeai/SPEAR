//! Hierarchy invariants through the authoritative service / 通过权威服务验证项目树不变量

use crate::proto::sms::{
    project_service_server::ProjectService, task_service_server::TaskService, CreateProjectRequest,
    DeleteProjectRequest, ListProjectsRequest, RegisterTaskRequest,
};
use crate::sms::{projects::ProjectRepository, service::SmsServiceImpl};
use crate::storage::MemoryKvStore;
use std::sync::Arc;
use tonic::{Code, Request};

async fn service() -> SmsServiceImpl {
    SmsServiceImpl::with_storage_config(&crate::config::base::StorageConfig {
        backend: "memory".into(),
        ..Default::default()
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn project_parent_is_persisted_and_fourth_level_is_rejected() {
    let kv = Arc::new(MemoryKvStore::new());
    let repo = ProjectRepository::new(kv.clone());
    let root = repo.create("root", "", "").await.unwrap();
    let child = repo.create("child", "", &root.project_id).await.unwrap();
    let leaf = repo.create("leaf", "", &child.project_id).await.unwrap();
    assert_eq!(root.parent_project_id, "");
    assert_eq!(child.parent_project_id, root.project_id);
    assert_eq!(leaf.parent_project_id, child.project_id);
    assert_eq!(
        repo.create("fourth", "", &leaf.project_id)
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    for (parent, code) in [
        ("invalid".to_string(), Code::InvalidArgument),
        (uuid::Uuid::new_v4().to_string(), Code::NotFound),
    ] {
        assert_eq!(
            repo.create("rejected", "", &parent)
                .await
                .unwrap_err()
                .code(),
            code
        );
    }
    let reopened = ProjectRepository::new(kv);
    assert_eq!(reopened.get(&leaf.project_id).await.unwrap(), leaf);
    let updated = reopened
        .update(&child.project_id, "renamed", "")
        .await
        .unwrap();
    assert_eq!(updated.parent_project_id, root.project_id);
    assert_eq!(reopened.list().await.unwrap().len(), 3);
}

#[tokio::test]
async fn project_only_empty_leaves_can_be_deleted() {
    let svc = service().await;
    let root = svc.projects.create("root", "", "").await.unwrap();
    let child = svc
        .projects
        .create("child", "", &root.project_id)
        .await
        .unwrap();
    let remove = |id: &str| {
        Request::new(DeleteProjectRequest {
            project_id: id.to_string(),
        })
    };
    // An empty child still makes its parent nonempty / 即使子项目无任务，父项目仍不为空
    assert_eq!(
        svc.delete_project(remove(&root.project_id))
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    let task = svc
        .register_task(Request::new(RegisterTaskRequest {
            project_id: child.project_id.clone(),
            name: "owned".into(),
            endpoint: "owned".into(),
            version: "v1".into(),
            ..Default::default()
        }))
        .await
        .unwrap()
        .into_inner()
        .task
        .unwrap();
    assert_eq!(
        svc.delete_project(remove(&child.project_id))
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    assert_eq!(svc.projects.list().await.unwrap().len(), 2);
    svc.tasks
        .test_task_repository()
        .delete_task(&task.task_id)
        .await
        .unwrap();
    assert!(
        svc.delete_project(remove(&child.project_id))
            .await
            .unwrap()
            .into_inner()
            .success
    );
    assert!(
        svc.delete_project(remove(&root.project_id))
            .await
            .unwrap()
            .into_inner()
            .success
    );
    assert!(svc.projects.list().await.unwrap().is_empty());
}

#[tokio::test]
async fn project_child_creation_and_parent_deletion_are_serialized() {
    // Exercise both lock acquisition orders without sleeps / 无需 sleep，验证两种取锁顺序
    for create_first in [true, false] {
        let svc = service().await;
        let root = svc.projects.create("root", "", "").await.unwrap();
        let create = svc.create_project(Request::new(CreateProjectRequest {
            name: "child".into(),
            description: String::new(),
            parent_project_id: root.project_id.clone(),
        }));
        let delete = svc.delete_project(Request::new(DeleteProjectRequest {
            project_id: root.project_id.clone(),
        }));
        let (created, deleted) = if create_first {
            tokio::join!(biased; create, delete)
        } else {
            let (deleted, created) = tokio::join!(biased; delete, create);
            (created, deleted)
        };
        match created {
            Ok(child) => {
                assert_eq!(child.into_inner().parent_project_id, root.project_id);
                assert_eq!(deleted.unwrap_err().code(), Code::FailedPrecondition);
                assert_eq!(svc.projects.list().await.unwrap().len(), 2);
            }
            Err(error) => {
                assert_eq!(error.code(), Code::NotFound);
                assert!(deleted.unwrap().into_inner().success);
                assert!(svc.projects.list().await.unwrap().is_empty());
            }
        }
    }
}

#[tokio::test]
async fn project_list_exposes_authoritative_depth_limit_and_parent() {
    let svc = service().await;
    let root = svc.projects.create("root", "", "").await.unwrap();
    let child = svc
        .projects
        .create("child", "", &root.project_id)
        .await
        .unwrap();
    let page = svc
        .list_projects(Request::new(ListProjectsRequest::default()))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(page.max_depth, 3);
    assert_eq!(page.total_count, 2);
    assert_eq!(
        page.projects
            .iter()
            .find(|p| p.project_id == child.project_id)
            .unwrap()
            .parent_project_id,
        root.project_id
    );
}
