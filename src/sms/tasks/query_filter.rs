//! Task query helpers / Task 查询辅助
//!
//! This module holds task list query DTOs and pure filtering/sorting logic so
//! the in-memory registry does not also own snapshot query semantics.
//! 这个模块承载 task 列表查询 DTO 与纯过滤/排序逻辑，
//! 避免内存 registry 同时承担 snapshot 查询语义。

use std::cmp::Ordering;

use crate::proto::sms::Task;
use crate::sms::error::SmsResult;

/// Query options for task listing / 任务列表查询选项
#[derive(Debug, Clone, Default)]
pub(crate) struct TaskListQuery {
    pub project_id: String,
    pub status_filter: Option<i32>,
    pub priority_filter: Option<i32>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    pub q: Option<String>,
    pub sort_by: Option<String>,
    pub sort_desc: bool,
}

/// Paged task listing result / 分页任务列表结果
#[derive(Debug, Clone, Default)]
pub(crate) struct TaskListPage {
    pub tasks: Vec<Task>,
    pub total_count: usize,
}

/// Filter and sort task snapshots using the same semantics as the in-memory registry.
/// 使用与内存 registry 相同的语义过滤和排序 task 快照。
pub(crate) fn list_tasks_with_filters_from_snapshots(
    tasks: Vec<Task>,
    query: &TaskListQuery,
) -> SmsResult<TaskListPage> {
    let mut filtered_tasks: Vec<Task> = tasks
        .into_iter()
        .filter(|task| {
            // Scope before counting and pagination / 先限定项目，再计数和分页。
            if !query.project_id.is_empty() && task.project_id != query.project_id {
                return false;
            }
            if let Some(status) = query.status_filter {
                if task.status != status {
                    return false;
                }
            }

            if let Some(priority) = query.priority_filter {
                if task.priority != priority {
                    return false;
                }
            }

            if let Some(search_query) = query.q.as_deref() {
                if !task_matches_query(task, search_query) {
                    return false;
                }
            }

            true
        })
        .collect();

    sort_tasks(
        &mut filtered_tasks,
        query.sort_by.as_deref(),
        query.sort_desc,
    );

    let total_count = filtered_tasks.len();
    let offset = query.offset.unwrap_or(0);
    let limit = query.limit.unwrap_or(total_count.saturating_sub(offset));

    let tasks = if offset >= total_count {
        Vec::new()
    } else {
        filtered_tasks
            .into_iter()
            .skip(offset)
            .take(limit)
            .collect()
    };

    Ok(TaskListPage { tasks, total_count })
}

fn normalize_search_query(query: &str) -> Option<String> {
    let trimmed = query.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_ascii_lowercase())
}

fn string_matches_query(value: &str, query: &str) -> bool {
    value.to_ascii_lowercase().contains(query)
}

fn task_matches_query(task: &Task, query: &str) -> bool {
    let Some(query) = normalize_search_query(query) else {
        return true;
    };

    string_matches_query(&task.task_id, &query)
        || string_matches_query(&task.name, &query)
        || string_matches_query(&task.description, &query)
        || string_matches_query(&task.endpoint, &query)
        || string_matches_query(&task.version, &query)
        || task
            .capabilities
            .iter()
            .any(|capability| string_matches_query(capability, &query))
        || task.metadata.iter().any(|(key, value)| {
            string_matches_query(key, &query) || string_matches_query(value, &query)
        })
}

fn cmp_lowercase(lhs: &str, rhs: &str) -> Ordering {
    lhs.to_ascii_lowercase()
        .cmp(&rhs.to_ascii_lowercase())
        .then_with(|| lhs.cmp(rhs))
}

fn sort_tasks(tasks: &mut [Task], sort_by: Option<&str>, sort_desc: bool) {
    let normalized_sort = sort_by
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_lowercase);

    match normalized_sort.as_deref() {
        Some("name") => tasks.sort_by(|lhs, rhs| {
            cmp_lowercase(&lhs.name, &rhs.name).then_with(|| lhs.task_id.cmp(&rhs.task_id))
        }),
        Some("endpoint") => tasks.sort_by(|lhs, rhs| {
            cmp_lowercase(&lhs.endpoint, &rhs.endpoint).then_with(|| lhs.task_id.cmp(&rhs.task_id))
        }),
        Some("status") => tasks.sort_by(|lhs, rhs| {
            lhs.status
                .cmp(&rhs.status)
                .then_with(|| lhs.task_id.cmp(&rhs.task_id))
        }),
        Some("priority") => tasks.sort_by(|lhs, rhs| {
            lhs.priority
                .cmp(&rhs.priority)
                .then_with(|| lhs.task_id.cmp(&rhs.task_id))
        }),
        Some("last_heartbeat") => tasks.sort_by(|lhs, rhs| {
            lhs.last_heartbeat
                .cmp(&rhs.last_heartbeat)
                .then_with(|| lhs.task_id.cmp(&rhs.task_id))
        }),
        Some("registered_at") => tasks.sort_by(|lhs, rhs| {
            lhs.registered_at
                .cmp(&rhs.registered_at)
                .then_with(|| lhs.task_id.cmp(&rhs.task_id))
        }),
        _ => tasks.sort_by(|lhs, rhs| lhs.task_id.cmp(&rhs.task_id)),
    }

    if sort_desc {
        tasks.reverse();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::sms::TaskStatus;

    fn make_task(
        task_id: &str,
        name: &str,
        endpoint: &str,
        registered_at: i64,
        status: i32,
        priority: i32,
        metadata: &[(&str, &str)],
    ) -> Task {
        let mut task = Task::default();
        task.task_id = task_id.to_string();
        task.name = name.to_string();
        task.endpoint = endpoint.to_string();
        task.registered_at = registered_at;
        task.last_heartbeat = registered_at + 10;
        task.status = status;
        task.priority = priority;
        task.metadata = metadata
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        task
    }

    #[test]
    fn list_tasks_with_filters_applies_search_sort_and_total_count() {
        let page = list_tasks_with_filters_from_snapshots(
            vec![
                make_task(
                    "task-1",
                    "Alpha",
                    "alpha",
                    10,
                    TaskStatus::Active as i32,
                    1,
                    &[("team", "search")],
                ),
                make_task(
                    "task-2",
                    "Beta",
                    "beta",
                    30,
                    TaskStatus::Active as i32,
                    3,
                    &[("team", "search")],
                ),
                make_task(
                    "task-3",
                    "Gamma",
                    "gamma",
                    20,
                    TaskStatus::Inactive as i32,
                    2,
                    &[("team", "other")],
                ),
            ],
            &TaskListQuery {
                status_filter: Some(TaskStatus::Active as i32),
                q: Some("search".to_string()),
                sort_by: Some("registered_at".to_string()),
                sort_desc: true,
                limit: Some(1),
                offset: Some(0),
                ..TaskListQuery::default()
            },
        )
        .expect("task query should succeed");

        assert_eq!(page.total_count, 2);
        assert_eq!(page.tasks.len(), 1);
        assert_eq!(page.tasks[0].task_id, "task-2");
    }
}
