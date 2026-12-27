//! Bounded archive deletion through the existing single-record path.
//! 通过现有单条记录链路执行有界的归档删除。
use axum::{extract::Path, http::StatusCode, Json};
use futures::{stream, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::sms::gateway::GatewayState;
use crate::sms::runtime_api::AdminExecutionMutationResponse;

const MAX_BATCH_SIZE: usize = 100;
const DELETE_CONCURRENCY: usize = 4;

#[derive(Deserialize)]
pub(super) struct BatchDeleteBody {
    pub execution_ids: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct BatchDeleteResponse {
    pub success: bool,
    pub results: Vec<AdminExecutionMutationResponse>,
}

impl BatchDeleteBody {
    // Validate the whole request before starting any destructive operation.
    // 在任何破坏性操作开始前校验整个请求。
    fn validate(&self) -> Result<(), &'static str> {
        if self.execution_ids.is_empty() || self.execution_ids.len() > MAX_BATCH_SIZE {
            return Err("execution_ids must contain between 1 and 100 entries");
        }
        let mut seen = HashSet::new();
        for id in &self.execution_ids {
            if id.is_empty() || id.trim() != id || id.len() > 256 {
                return Err(
                    "execution_ids must be non-empty, unpadded identifiers of at most 256 bytes",
                );
            }
            if !seen.insert(id) {
                return Err("execution_ids must be unique");
            }
        }
        Ok(())
    }
}

pub(super) async fn delete_batch(
    state: GatewayState,
    Json(body): Json<BatchDeleteBody>,
) -> Result<Json<BatchDeleteResponse>, (StatusCode, Json<serde_json::Value>)> {
    body.validate().map_err(|message| {
        (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "success": false, "message": message })),
        )
    })?;
    // Each item retains terminal-state checks and idempotent absence handling.
    // 各项沿用终态校验及已不存在时的幂等成功语义；失败不取消其他项。
    let results: Vec<_> = stream::iter(body.execution_ids)
        .map(|id| super::delete_execution_admin(state.clone(), Path(id)))
        .buffered(DELETE_CONCURRENCY)
        .map(|Json(result)| result)
        .collect()
        .await;
    Ok(Json(BatchDeleteResponse {
        success: results.iter().all(|result| result.success),
        results,
    }))
}

#[cfg(test)]
mod tests;
