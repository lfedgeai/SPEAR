use serde::Deserialize;

#[derive(Deserialize)]
pub(crate) struct ListQuery {
    /// Exact task project filter / task 项目精确过滤
    pub(crate) project_id: Option<String>,
    pub(crate) status: Option<String>,
    pub(crate) limit: Option<usize>,
    pub(crate) offset: Option<usize>,
    pub(crate) sort: Option<String>,
    pub(crate) sort_by: Option<String>,
    pub(crate) order: Option<String>,
    pub(crate) q: Option<String>,
}

impl ListQuery {
    /// Parse the supported sort syntax into a normalized field and direction.
    /// 将支持的排序语法解析为规范化后的字段和方向。
    pub(crate) fn normalized_sort(&self) -> (Option<String>, bool) {
        let (field, sort_desc) = if let Some(sort) = &self.sort {
            let mut parts = sort.split(':');
            let field = parts.next().unwrap_or("").trim().to_string();
            let order = parts.next().unwrap_or("asc").trim();
            (field, order.eq_ignore_ascii_case("desc"))
        } else if let Some(field) = &self.sort_by {
            (
                field.trim().to_string(),
                self.order
                    .as_deref()
                    .map(|order| order.eq_ignore_ascii_case("desc"))
                    .unwrap_or(false),
            )
        } else {
            (String::new(), false)
        };
        let field = (!field.is_empty()).then_some(field);
        (field, sort_desc)
    }
}

#[derive(Deserialize)]
pub(crate) struct AiBackendsQuery {
    pub(crate) limit: Option<i32>,
    pub(crate) offset: Option<i32>,
    pub(crate) q: Option<String>,
    pub(crate) hosting: Option<String>,
    pub(crate) desired_state: Option<String>,
    pub(crate) provider_name: Option<String>,
    pub(crate) model: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct AiModelViewsQuery {
    pub(crate) limit: Option<i32>,
    pub(crate) offset: Option<i32>,
    pub(crate) q: Option<String>,
    pub(crate) hosting: Option<String>,
    pub(crate) status: Option<String>,
    pub(crate) provider_name: Option<String>,
    pub(crate) model: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct PageTokenQuery {
    pub(crate) limit: Option<i32>,
    pub(crate) page_token: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct ExecutionHistoryQuery {
    pub(crate) task_id: Option<String>,
    pub(crate) status: Option<String>,
    pub(crate) limit: Option<i32>,
    pub(crate) page_token: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct StreamQuery {
    pub(crate) once: Option<bool>,
}
