//! Exact metadata resource sets, including partial discovery on errors.
//! 精确验证元数据资源集合，包括失败时保留的部分规划。
use super::*;
use crate::sms::project_fs::test_support::Fixture;

async fn requests(f: &Fixture, operation: Operation<'_>) -> Requests {
    let mut plan = LockPlan::default();
    LockPlanner::new(&f.fs.repo, f.config.max_depth)
        .discover(&f.admin.project, &operation, &mut plan)
        .await
        .unwrap();
    plan.requests
}

#[tokio::test]
async fn namespace_operations_keep_exact_resource_modes() {
    let f = Fixture::new().await;
    let dir = f.fs.mkdir(&f.admin, "/dir").await.unwrap();
    let file = f.create("/dir/file", b"data").await;
    let node =
        f.fs.repo
            .node(&f.admin.project, &file.id)
            .await
            .unwrap()
            .unwrap();
    let Entry::File { content_key, .. } = node.entry else {
        panic!("Expected a file");
    };
    let read = Requests::from([
        (Resource::Policy, false),
        (Resource::Directory("".into()), false),
        (Resource::Name("".into(), "dir".into()), false),
        (Resource::Directory(dir.id.clone()), false),
        (Resource::Name(dir.id.clone(), "file".into()), false),
        (Resource::Node(file.id.clone()), false),
        (Resource::Content(content_key.clone()), false),
    ]);
    assert_eq!(requests(&f, Operation::Read("/dir/file")).await, read);
    assert_eq!(
        requests(&f, Operation::List("/dir")).await,
        Requests::from([
            (Resource::Policy, false),
            (Resource::Directory("".into()), false),
            (Resource::Name("".into(), "dir".into()), true),
            (Resource::Directory(dir.id.clone()), true),
            (Resource::Node(dir.id.clone()), true),
        ])
    );
    assert_eq!(
        requests(&f, Operation::Create("/dir/new")).await,
        Requests::from([
            (Resource::Policy, false),
            (Resource::NodeQuota, true),
            (Resource::Directory("".into()), false),
            (Resource::Name("".into(), "dir".into()), false),
            (Resource::Directory(dir.id.clone()), false),
            (Resource::Name(dir.id.clone(), "new".into()), true),
        ])
    );
    let mut removal = read;
    removal.insert(Resource::NodeQuota, true);
    removal.insert(Resource::Name(dir.id.clone(), "file".into()), true);
    removal.insert(Resource::Node(file.id), true);
    removal.insert(Resource::Content(content_key), true);
    assert_eq!(requests(&f, Operation::Remove("/dir/file")).await, removal);

    // The destination's shared ancestor cannot downgrade the exclusive source.
    // 目标路径的共享祖先请求不能降级源目录的排他请求。
    assert_eq!(
        requests(&f, Operation::Move("/dir", "/dir/new")).await,
        Requests::from([
            (Resource::Policy, false),
            (Resource::Directory("".into()), false),
            (Resource::Name("".into(), "dir".into()), true),
            (Resource::Directory(dir.id.clone()), true),
            (Resource::Node(dir.id.clone()), true),
            (Resource::Name(dir.id, "new".into()), true),
        ])
    );
}

#[tokio::test]
async fn root_and_node_lookup_do_not_take_namespace_write_locks() {
    let f = Fixture::new().await;
    let dir = f.fs.mkdir(&f.admin, "/dir").await.unwrap();
    for (operation, exclusive) in [(Operation::Read("/"), false), (Operation::List("/"), true)] {
        assert_eq!(
            requests(&f, operation).await,
            Requests::from([
                (Resource::Policy, false),
                (Resource::Directory("".into()), exclusive),
            ])
        );
    }
    assert_eq!(
        requests(&f, Operation::Node(&dir.id)).await,
        Requests::from([
            (Resource::Policy, false),
            (Resource::Node(dir.id.clone()), false),
            (Resource::Directory(dir.id), false),
        ])
    );
    assert_eq!(
        requests(&f, Operation::Node("absent")).await,
        Requests::from([
            (Resource::Policy, false),
            (Resource::Node("absent".into()), false),
        ])
    );
}

#[tokio::test]
async fn failed_discovery_keeps_resources_for_guarded_revalidation() {
    let f = Fixture::new().await;
    let planner = LockPlanner::new(&f.fs.repo, f.config.max_depth);
    let mut missing = LockPlan::default();
    let error = planner
        .discover(
            &f.admin.project,
            &Operation::Read("/missing/child"),
            &mut missing,
        )
        .await
        .unwrap_err();
    assert_eq!(error.code(), tonic::Code::NotFound);
    assert_eq!(error.message(), "Filesystem entry not found");
    assert_eq!(
        missing.requests,
        Requests::from([
            (Resource::Policy, false),
            (Resource::Directory("".into()), false),
            (Resource::Name("".into(), "missing".into()), false),
        ])
    );
    f.create("/file", b"data").await;
    for path in ["/file/", "/file/child"] {
        let mut plan = LockPlan::default();
        let error = planner
            .discover(&f.admin.project, &Operation::Read(path), &mut plan)
            .await
            .unwrap_err();
        assert_eq!(error.code(), tonic::Code::FailedPrecondition);
        assert_eq!(error.message(), "ENOTDIR");
    }
}
