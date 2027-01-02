//! Project ownership and lifecycle regression tests / Project 归属及生命周期回归测试

use crate::proto::sms::{
    project_service_server::ProjectService, task_service_server::TaskService, CreateProjectRequest,
    DeleteProjectRequest, GetProjectRequest, ListProjectsRequest, ListTasksRequest,
    RegisterTaskRequest, TaskStatus, UpdateProjectRequest,
};
use crate::sms::{projects::ProjectRepository, service::SmsServiceImpl};
use crate::storage::MemoryKvStore;
use std::sync::Arc;
use tonic::{Code, Request};

async fn service() -> SmsServiceImpl {
    SmsServiceImpl::with_storage_config(&crate::config::base::StorageConfig {
        backend: "memory".to_string(),
        ..Default::default()
    })
    .await
    .unwrap()
}

fn registration(project_id: &str, name: &str) -> RegisterTaskRequest {
    RegisterTaskRequest {
        project_id: project_id.to_string(),
        name: name.to_string(),
        endpoint: name.to_string(),
        version: "v1".to_string(),
        ..Default::default()
    }
}

#[tokio::test]
async fn project_repository_roundtrip_and_validation() {
    let kv = Arc::new(MemoryKvStore::new());
    let repo = ProjectRepository::new(kv.clone());
    for name in ["", "  ", "bad\nname"] {
        assert_eq!(
            repo.create(name, "", "").await.unwrap_err().code(),
            Code::InvalidArgument
        );
    }
    assert_eq!(
        repo.create(&"a".repeat(129), "", "")
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );
    assert_eq!(
        repo.create("ok", &"x".repeat(4097), "")
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );
    assert!(repo.list().await.unwrap().is_empty());
    let created = repo.create("  Alpha  ", "first\nsecond", "").await.unwrap();
    assert_eq!(created.name, "Alpha");
    assert_eq!(created.description, "first\nsecond");
    assert!(uuid::Uuid::parse_str(&created.project_id).is_ok());
    let reopened = ProjectRepository::new(kv);
    assert_eq!(reopened.get(&created.project_id).await.unwrap(), created);
    let updated = reopened
        .update(&created.project_id, "Beta", "new")
        .await
        .unwrap();
    assert_eq!(updated.name, "Beta");
    assert_eq!(updated.created_at_ms, created.created_at_ms);
    assert_eq!(updated.project_id, created.project_id);
    assert_eq!(reopened.list().await.unwrap(), vec![updated]);
    assert_eq!(
        tonic::Status::from(repo.get("").await.unwrap_err()).code(),
        Code::InvalidArgument
    );
    assert_eq!(
        tonic::Status::from(
            repo.get(&uuid::Uuid::new_v4().to_string())
                .await
                .unwrap_err()
        )
        .code(),
        Code::NotFound
    );
}

#[tokio::test]
async fn project_rpc_crud_and_page_bounds() {
    let svc = service().await;
    let first = svc
        .create_project(Request::new(CreateProjectRequest {
            parent_project_id: String::new(),
            name: "A".into(),
            description: "description".into(),
        }))
        .await
        .unwrap()
        .into_inner();
    svc.create_project(Request::new(CreateProjectRequest {
        parent_project_id: String::new(),
        name: "B".into(),
        description: "".into(),
    }))
    .await
    .unwrap();
    let page = svc
        .list_projects(Request::new(ListProjectsRequest {
            limit: 1,
            offset: 1,
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(page.total_count, 2);
    assert_eq!(page.projects.len(), 1);
    for (limit, offset) in [(201, 0), (-1, 0), (1, -1)] {
        assert_eq!(
            svc.list_projects(Request::new(ListProjectsRequest { limit, offset }))
                .await
                .unwrap_err()
                .code(),
            Code::InvalidArgument
        );
    }
    let updated = svc
        .update_project(Request::new(UpdateProjectRequest {
            project_id: first.project_id.clone(),
            name: "updated".into(),
            description: "".into(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(updated.name, "updated");
    svc.delete_project(Request::new(DeleteProjectRequest {
        project_id: first.project_id.clone(),
    }))
    .await
    .unwrap();
    assert_eq!(
        svc.get_project(Request::new(GetProjectRequest {
            project_id: first.project_id.clone()
        }))
        .await
        .unwrap_err()
        .code(),
        Code::NotFound
    );
    assert_eq!(
        svc.update_project(Request::new(UpdateProjectRequest {
            project_id: first.project_id,
            name: "resurrect".into(),
            description: "".into()
        }))
        .await
        .unwrap_err()
        .code(),
        Code::NotFound
    );
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-111", "status":"not_applicable",
            "source":"src/sms/project_rpc.rs:delete_project; tokio::sync::RwLock::write_owned",
            "reason":"Borrowed membership guard becomes an owned guard by cloning the existing Arc. Task snapshots and Project lists are unchanged; no collection capacity or reservation derives from the deletion request."
        })
    );
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-112", "status":"not_applicable",
            "source":"src/sms/project_rpc.rs:delete_project; src/sms/projects.rs:delete_unreferenced",
            "reason":"This call moves the existing owned guard into the fixed four-mutation deletion task. It neither clones request collections nor derives any collection capacity from Project size; the response remains a single boolean."
        })
    );
}

#[tokio::test]
async fn project_registration_requires_existing_project_and_filters_before_paging() {
    let svc = service().await;
    for (id, code) in [
        ("".to_string(), Code::InvalidArgument),
        (uuid::Uuid::new_v4().to_string(), Code::NotFound),
    ] {
        assert_eq!(
            svc.register_task(Request::new(registration(&id, "rejected")))
                .await
                .unwrap_err()
                .code(),
            code
        );
    }
    assert!(svc
        .tasks
        .test_task_repository()
        .list_tasks()
        .await
        .unwrap()
        .is_empty());
    let a = svc.projects.create("A", "", "").await.unwrap();
    let b = svc.projects.create("B", "", "").await.unwrap();
    for (project, name) in [(&a, "a1"), (&b, "b1"), (&a, "a2")] {
        let task = svc
            .register_task(Request::new(registration(&project.project_id, name)))
            .await
            .unwrap()
            .into_inner();
        assert!(task.success);
        assert_eq!(task.task.unwrap().project_id, project.project_id);
    }
    let page = svc
        .list_tasks(Request::new(ListTasksRequest {
            project_id: a.project_id.clone(),
            status_filter: -1,
            priority_filter: -1,
            sort_by: "name".into(),
            offset: 1,
            limit: 1,
            ..Default::default()
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(page.total_count, 2);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].task.as_ref().unwrap().name, "a2");
    assert_eq!(
        page.items[0].task.as_ref().unwrap().project_id,
        a.project_id
    );
}

#[tokio::test]
async fn project_deletion_restricts_even_deleting_tasks_and_ownership_is_immutable() {
    let svc = service().await;
    let a = svc.projects.create("A", "", "").await.unwrap();
    let b = svc.projects.create("B", "", "").await.unwrap();
    let mut task = svc
        .register_task(Request::new(registration(&a.project_id, "task")))
        .await
        .unwrap()
        .into_inner()
        .task
        .unwrap();
    task.status = TaskStatus::Deleting as i32;
    svc.tasks
        .test_task_repository()
        .upsert_task(&task)
        .await
        .unwrap();
    assert_eq!(
        svc.delete_project(Request::new(DeleteProjectRequest {
            project_id: a.project_id.clone()
        }))
        .await
        .unwrap_err()
        .code(),
        Code::FailedPrecondition
    );
    let original = task.clone();
    task.project_id = b.project_id;
    assert!(svc
        .tasks
        .test_task_repository()
        .upsert_task(&task)
        .await
        .is_err());
    assert_eq!(
        svc.tasks
            .test_task_repository()
            .get_task(&task.task_id)
            .await
            .unwrap(),
        Some(original)
    );
    svc.tasks
        .test_task_repository()
        .delete_task(&task.task_id)
        .await
        .unwrap();
    svc.delete_project(Request::new(DeleteProjectRequest {
        project_id: a.project_id,
    }))
    .await
    .unwrap();
}

#[tokio::test]
async fn project_concurrent_registration_and_deletion_cannot_orphan_task() {
    let svc = service().await;
    let project = svc.projects.create("race", "", "").await.unwrap();
    let register = svc.register_task(Request::new(registration(&project.project_id, "race")));
    let delete = svc.delete_project(Request::new(DeleteProjectRequest {
        project_id: project.project_id.clone(),
    }));
    let (registered, deleted) = tokio::join!(register, delete);
    match registered {
        Ok(response) => {
            assert!(response.into_inner().success);
            assert_eq!(deleted.unwrap_err().code(), Code::FailedPrecondition);
            assert_eq!(
                svc.projects.get(&project.project_id).await.unwrap(),
                project
            );
        }
        Err(error) => {
            assert_eq!(error.code(), Code::NotFound);
            assert!(deleted.unwrap().into_inner().success);
            assert!(svc
                .tasks
                .test_task_repository()
                .list_tasks()
                .await
                .unwrap()
                .is_empty());
        }
    }
}

#[tokio::test]
async fn project_corrupt_storage_is_not_reported_as_empty() {
    use crate::storage::kv::KvStore;
    let kv = Arc::new(MemoryKvStore::new());
    kv.put(&"project:record:broken".to_string(), &vec![255])
        .await
        .unwrap();
    assert_eq!(
        ProjectRepository::new(kv).list().await.unwrap_err().code(),
        Code::Internal
    );
}

/// Response capacity follows actual page demand, not the requested limit.
/// 响应容量跟随实际分页需求，而非请求的上限。
#[tokio::test]
async fn task_list_response_capacity_tracks_actual_items() {
    let svc = service().await;
    let project = svc.projects.create("capacity", "", "").await.unwrap();
    let mut expected = Vec::new();
    for name in ["first", "second"] {
        let response = svc
            .register_task(Request::new(registration(&project.project_id, name)))
            .await
            .unwrap()
            .into_inner();
        assert!(response.success);
        expected.push(response.task.unwrap());
    }
    for (variant, limit) in [("control", 2), ("stress", 128)] {
        let request = ListTasksRequest {
            project_id: project.project_id.clone(),
            status_filter: -1,
            priority_filter: -1,
            limit,
            offset: 0,
            sort_by: "name".into(),
            ..Default::default()
        };
        let demand = expected
            .iter()
            .filter(|t| t.project_id == request.project_id)
            .count();
        let sizing = request.limit as usize;
        let response = svc
            .list_tasks(Request::new(request))
            .await
            .unwrap()
            .into_inner();
        let observed = response.items.capacity();
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-727", "variant":variant,
                "test":"task_list_response_capacity_tracks_actual_items",
                "demand":demand, "sizing":sizing, "metric":"capacity",
                "observed":observed, "status":"completed"
            })
        );
        // Vec::with_capacity and page cardinality define this bound independently.
        // Vec::with_capacity 与分页实际数量独立决定容量上界。
        assert_eq!(observed, demand);
        assert_eq!(response.total_count, demand as i32);
        assert_eq!(
            response
                .items
                .iter()
                .map(|v| v.task.clone().unwrap())
                .collect::<Vec<_>>(),
            expected
        );
        assert!(response.items.iter().all(|v| v.operational_state.is_some()));
    }
}

/// Missing-task deletion moves the identifier, without cloning its spare capacity.
/// 删除不存在的 Task 时移动标识符，不按剩余容量克隆分配。
#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn missing_task_deletion_allocation_ignores_identifier_capacity() {
    use crate::proto::sms::DeleteTaskRequest;
    use crate::storage::kv::allocation_tests::measure;
    let svc = crate::sms::tasks::test_support::isolated_sms_service();
    let id = uuid::Uuid::new_v4().to_string();
    // Warm worker/storage setup outside the allocation measurement.
    // 在分配测量之外预热 worker 和存储初始化。
    svc.delete_task(Request::new(DeleteTaskRequest {
        task_id: id.clone(),
        ..Default::default()
    }))
    .await
    .unwrap();
    let mut measured = Vec::new();
    for (variant, capacity) in [("control", 36), ("stress", 256)] {
        let mut task_id = String::with_capacity(capacity);
        task_id.push_str(&id);
        let request = Request::new(DeleteTaskRequest {
            task_id,
            ..Default::default()
        });
        let demand = request.get_ref().task_id.len();
        let sizing = request.get_ref().task_id.capacity();
        let (response, observed) = measure(svc.delete_task(request)).await;
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-728", "variant":variant,
                "test":"missing_task_deletion_allocation_ignores_identifier_capacity",
                "demand":demand, "sizing":sizing, "metric":"bytes",
                "observed":observed, "status":"completed"
            })
        );
        let response = response.unwrap().into_inner();
        assert!(response.success);
        assert_eq!(response.task_id, id);
        assert_eq!(response.task_id.capacity(), sizing);
        assert_eq!(response.message, "Task already deleted");
        assert!(response.task.is_none());
        measured.push(observed);
    }
    assert_eq!(measured[0], measured[1]);
}
