//! Session resources follow saved identities, not stale paths.
//! 会话资源跟随已保存身份，不依赖过时路径。
use super::*;
use crate::sms::project_fs::{test_support::Fixture, writes::WriteChange};

async fn requests(f: &Fixture, operation: Operation<'_>) -> Requests {
    let mut plan = LockPlan::default();
    LockPlanner::new(&f.fs.repo, f.config.max_depth)
        .discover(&f.admin.project, &operation, &mut plan)
        .await
        .unwrap();
    plan.requests
}

fn session_resources(id: &str) -> Requests {
    Requests::from([
        (Resource::Policy, false),
        (Resource::Session(id.into()), true),
        (Resource::Content(id.into()), true),
    ])
}

#[tokio::test]
async fn begin_modes_and_retries_preserve_content_protection() {
    let f = Fixture::new().await;
    let file = f.create("/file", b"base").await;
    let node =
        f.fs.repo
            .node(&f.admin.project, &file.id)
            .await
            .unwrap()
            .unwrap();
    let Entry::File { content_key, .. } = node.entry else {
        panic!("Expected a file");
    };
    for mode in [WriteMode::Create, WriteMode::Replace, WriteMode::Append] {
        let id = uuid::Uuid::new_v4().to_string();
        let path = if mode == WriteMode::Create {
            "/new"
        } else {
            "/file"
        };
        let mut expected = session_resources(&id);
        expected.insert(Resource::WriteQuota, true);
        expected.insert(Resource::Directory("".into()), false);
        expected.insert(Resource::Name("".into(), path[1..].into()), false);
        if mode != WriteMode::Create {
            expected.insert(Resource::Node(file.id.clone()), false);
            expected.insert(
                Resource::Content(content_key.clone()),
                mode == WriteMode::Append,
            );
        }
        assert_eq!(
            requests(&f, Operation::Begin(path, &id, mode)).await,
            expected
        );
    }
    let id = uuid::Uuid::new_v4().to_string();
    f.fs.begin_write(&f.admin, &id, "/file", WriteMode::Append, None)
        .await
        .unwrap();
    f.fs.move_entry(&f.admin, "/file", "/renamed")
        .await
        .unwrap();
    let mut retry = session_resources(&id);
    retry.insert(Resource::WriteQuota, true);
    assert_eq!(
        requests(&f, Operation::Begin("/file", &id, WriteMode::Append)).await,
        retry
    );
}

#[tokio::test]
async fn session_maintenance_alone_serializes_write_quota() {
    let f = Fixture::new().await;
    f.create("/file", b"base").await;
    let id = uuid::Uuid::new_v4().to_string();
    let session =
        f.fs.begin_write(&f.admin, &id, "/file", WriteMode::Append, None)
            .await
            .unwrap();
    let Entry::File { content_key, .. } = session.node.entry else {
        panic!("Expected a file");
    };
    let mut expected = session_resources(&id);
    expected.insert(Resource::Content(content_key), true);
    assert_eq!(requests(&f, Operation::Session(&id)).await, expected);
    expected.insert(Resource::WriteQuota, true);
    assert_eq!(
        requests(&f, Operation::MaintainSession(&id)).await,
        expected
    );
    for (operation, quota) in [
        (Operation::Session("missing"), false),
        (Operation::MaintainSession("missing"), true),
    ] {
        let mut missing = Requests::from([
            (Resource::Policy, false),
            (Resource::Session("missing".into()), true),
        ]);
        if quota {
            missing.insert(Resource::WriteQuota, true);
        }
        assert_eq!(requests(&f, operation).await, missing);
    }
}

#[tokio::test]
async fn publication_uses_current_parent_and_terminal_sessions_skip_namespace() {
    let f = Fixture::new().await;
    f.create("/file", b"base").await;
    let dir = f.fs.mkdir(&f.admin, "/dir").await.unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let session =
        f.fs.begin_write(&f.admin, &id, "/file", WriteMode::Append, None)
            .await
            .unwrap();
    let Entry::File { content_key, .. } = &session.node.entry else {
        panic!("Expected a file");
    };
    f.fs.move_entry(&f.admin, "/file", "/dir/moved")
        .await
        .unwrap();
    let mut pins = session_resources(&id);
    pins.insert(Resource::Content(content_key.clone()), true);
    let mut publishing = pins.clone();
    publishing.insert(Resource::Node(session.node.id), true);
    publishing.insert(Resource::Name(dir.id.clone(), "moved".into()), false);
    publishing.insert(Resource::Directory(dir.id), false);
    publishing.insert(Resource::Directory("".into()), false);
    assert_eq!(requests(&f, Operation::Publish(&id)).await, publishing);
    f.fs.change_write(&f.admin, &id, WriteChange::Abort)
        .await
        .unwrap();
    assert_eq!(requests(&f, Operation::Publish(&id)).await, pins);
}

#[tokio::test]
async fn create_publication_keeps_quota_and_missing_parent_conflict_resources() {
    let f = Fixture::new().await;
    let dir = f.fs.mkdir(&f.admin, "/dir").await.unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let session =
        f.fs.begin_write(&f.admin, &id, "/dir/new", WriteMode::Create, None)
            .await
            .unwrap();
    let mut expected = session_resources(&id);
    expected.insert(Resource::NodeQuota, true);
    expected.insert(Resource::Node(session.node.id), true);
    expected.insert(Resource::Name(dir.id.clone(), "new".into()), true);
    expected.insert(Resource::Directory(dir.id), false);
    expected.insert(Resource::Directory("".into()), false);
    assert_eq!(requests(&f, Operation::Publish(&id)).await, expected);
    f.fs.remove_entry(&f.admin, "/dir").await.unwrap();
    expected.remove(&Resource::Directory("".into()));
    assert_eq!(requests(&f, Operation::Publish(&id)).await, expected);
}
