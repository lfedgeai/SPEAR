//! Serialization contracts remain independent of facade and type locations.
//! 序列化契约独立于门面与类型所在位置。
use super::{tests::*, *};
use crate::sms::project_fs::types::{DirectoryPage, FileInfo};
use serde_json::json;

#[test]
fn every_durable_state_retains_its_complete_json_shape() {
    let node = json!({
        "schema_version":1,"id":"node","parent_id":"","name":"file","revision":2,
        "created_at_ms":1,"updated_at_ms":2,
        "entry":{"kind":"file","content_key":"base","size":4,
            "content_type":"application/octet-stream","content_revision":7},
        "last_commit_id":""
    });
    let expected_states = [
        json!({"state":"open"}),
        json!({"state":"prepared","upload":{
            "size":4,"sha256":vec![7;32],"content_type":"application/octet-stream"
        }}),
        json!({"state":"committed","node":node,"path":"/published"}),
        json!({"state":"conflict"}),
        json!({"state":"aborted"}),
        json!({"state":"expired"}),
    ];
    for (state, expected_state) in states().into_iter().zip(expected_states) {
        let mut value = session(WriteMode::Append);
        value.state = state;
        let expected = json!({
            "schema_version":1,"id":"write",
            "access":{"project":"project","owner":"owner","task":"task"},
            "mode":"append","opened_path":"/file","expected_content_revision":7,
            "node":node,"base_content_revision":7,"write_epoch":9,
            "expires_at_ms":2000,"max_expires_at_ms":5000,"state":expected_state
        });
        assert_eq!(serde_json::to_value(&value).unwrap(), expected);
        assert_eq!(
            serde_json::from_value::<WriteSession>(expected).unwrap(),
            value
        );
    }
}

#[test]
fn identity_and_directory_results_keep_field_order_and_escaping() {
    let identity = FsAccessContext {
        project: "p".into(),
        owner: "quote\"\\\n".into(),
        task: None,
    };
    let encoded = serde_json::to_string(&identity).unwrap();
    assert_eq!(
        encoded,
        r#"{"project":"p","owner":"quote\"\\\n","task":null}"#
    );
    assert_eq!(
        serde_json::from_str::<FsAccessContext>(&encoded).unwrap(),
        identity
    );
    let page = DirectoryPage {
        entries: vec![FileInfo {
            id: "node".into(),
            path: "/file".into(),
            kind: "file",
            size: 4,
            revision: 2,
            content_revision: 7,
            content_type: "text/plain".into(),
        }],
        next_name: "file".into(),
    };
    assert_eq!(
        serde_json::to_string(&page).unwrap(),
        r#"{"entries":[{"id":"node","path":"/file","kind":"file","size":4,"revision":2,"content_revision":7,"content_type":"text/plain"}],"next_name":"file"}"#
    );
}

#[test]
fn moved_types_and_durable_records_still_reject_unknown_fields() {
    let mut identity = json!({"project":"p","owner":"o","task":null,"grant":true});
    assert!(serde_json::from_value::<FsAccessContext>(identity.clone()).is_err());
    identity.as_object_mut().unwrap().remove("grant");
    let mut record = serde_json::to_value(session(WriteMode::Create)).unwrap();
    record["extra"] = json!(true);
    assert!(serde_json::from_value::<WriteSession>(record.clone()).is_err());
    record.as_object_mut().unwrap().remove("extra");
    record["access"] = identity;
    record["state"] = json!({"state":"prepared","upload":{
        "size":4,"sha256":vec![7;32],"content_type":"text/plain","token":"not durable"
    }});
    assert!(serde_json::from_value::<WriteSession>(record).is_err());
}
