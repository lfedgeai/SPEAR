use tonic::{Request, Response, Status};

use crate::proto::sms::{
    task_service_server::TaskService as TaskServiceTrait, CompleteTaskDeletionRequest,
    CompleteTaskDeletionResponse, DeleteTaskRequest, DeleteTaskResponse, GetTaskRequest,
    GetTaskResponse, ListTasksRequest, ListTasksResponse, RegisterTaskRequest,
    RegisterTaskResponse, ResolveEndpointRequest, ResolveEndpointResponse, UnregisterTaskRequest,
    UnregisterTaskResponse, UpdateTaskResultRequest, UpdateTaskResultResponse,
    UpdateTaskStatusRequest, UpdateTaskStatusResponse,
};
use crate::sms::service::SmsServiceImpl;
use crate::sms::tasks::query_filter::TaskListQuery;
use crate::sms::tasks::transport::{completion_response, deletion_response, query_status};
use crate::sms::tasks::{NewTask, RegistrationError, TaskObservation};

// Transport mapping owns no creation rules / 协议映射不包含创建规则。
impl From<RegisterTaskRequest> for NewTask {
    fn from(req: RegisterTaskRequest) -> Self {
        Self {
            project_id: req.project_id,
            name: req.name,
            description: req.description,
            priority: req.priority,
            endpoint: req.endpoint,
            version: req.version,
            capabilities: req.capabilities,
            metadata: req.metadata,
            config: req.config,
            executable: req.executable,
            desired_replicas: req.desired_replicas,
            scheduling_strategy: req.scheduling_strategy,
        }
    }
}

#[tonic::async_trait]
impl TaskServiceTrait for SmsServiceImpl {
    /// Register a new task / 注册新任务
    async fn register_task(
        &self,
        request: Request<RegisterTaskRequest>,
    ) -> Result<Response<RegisterTaskResponse>, Status> {
        match self
            .task_registration()
            .execute(request.into_inner().into())
            .await
        {
            Ok(task) => Ok(Response::new(RegisterTaskResponse {
                success: true,
                message: "Task registered successfully".to_string(),
                task_id: task.task_id.clone(),
                task: Some(task),
            })),
            Err(RegistrationError::Project(error)) => Err(error.into()),
            Err(error @ RegistrationError::Worker(_))
            | Err(error @ RegistrationError::Compensation { .. }) => {
                Err(Status::internal(error.to_string()))
            }
            Err(error) => Ok(Response::new(RegisterTaskResponse {
                success: false,
                message: error.to_string(),
                task_id: String::new(),
                task: None,
            })),
        }
    }

    /// List tasks with optional filtering / 列出任务（可选过滤）
    async fn list_tasks(
        &self,
        request: Request<ListTasksRequest>,
    ) -> Result<Response<ListTasksResponse>, Status> {
        let req = request.into_inner();
        let status_filter = if req.status_filter < 0 {
            None
        } else {
            Some(req.status_filter)
        };
        let priority_filter = if req.priority_filter < 0 {
            None
        } else {
            Some(req.priority_filter)
        };
        let limit = if req.limit <= 0 {
            None
        } else {
            Some(req.limit as usize)
        };
        let offset = if req.offset < 0 {
            None
        } else {
            Some(req.offset as usize)
        };
        let q = (!req.q.trim().is_empty()).then_some(req.q);
        let sort_by = (!req.sort_by.trim().is_empty()).then_some(req.sort_by);

        let page = self
            .task_queries()
            .list(&TaskListQuery {
                project_id: req.project_id,
                status_filter,
                priority_filter,
                limit,
                offset,
                q,
                sort_by,
                sort_desc: req.sort_desc,
            })
            .await
            .map_err(query_status)?;
        Ok(Response::new(ListTasksResponse {
            items: page.items,
            total_count: page.total_count as i32,
        }))
    }

    /// Get task details by ID / 根据ID获取任务详情
    async fn get_task(
        &self,
        request: Request<GetTaskRequest>,
    ) -> Result<Response<GetTaskResponse>, Status> {
        let req = request.into_inner();
        let item = self
            .task_queries()
            .get(&req.task_id)
            .await
            .map_err(query_status)?;
        Ok(Response::new(GetTaskResponse {
            found: item.is_some(),
            item,
        }))
    }

    /// Resolve task by endpoint / 通过 endpoint 解析任务
    async fn resolve_endpoint(
        &self,
        request: Request<ResolveEndpointRequest>,
    ) -> Result<Response<ResolveEndpointResponse>, Status> {
        let req = request.into_inner();
        let resolution = self
            .task_queries()
            .resolve(&req.endpoint)
            .await
            .map_err(query_status)?;
        Ok(Response::new(ResolveEndpointResponse {
            matched: resolution.is_some(),
            resolution,
        }))
    }

    /// Unregister a task / 注销任务
    async fn unregister_task(
        &self,
        request: Request<UnregisterTaskRequest>,
    ) -> Result<Response<UnregisterTaskResponse>, Status> {
        let req = request.into_inner();
        let outcome = self
            .task_lifecycle()
            .request_deletion(req.task_id.clone(), req.reason, false)
            .await
            .map_err(Status::from)?;
        let result = deletion_response(req.task_id, outcome);
        let complete = result.task.is_none();
        Ok(Response::new(UnregisterTaskResponse {
            success: complete,
            message: if complete {
                "Task unregistered successfully".into()
            } else {
                result.message
            },
            task_id: result.task_id,
        }))
    }

    /// Delete a task with runtime cleanup / 删除任务并回收运行态
    async fn delete_task(
        &self,
        request: Request<DeleteTaskRequest>,
    ) -> Result<Response<DeleteTaskResponse>, Status> {
        let req = request.into_inner();
        if req.task_id.is_empty() {
            return Err(Status::invalid_argument("task_id is required"));
        }

        let outcome = self
            .task_lifecycle()
            .request_deletion(req.task_id.clone(), req.reason, req.force)
            .await
            .map_err(Status::from)?;
        Ok(Response::new(deletion_response(req.task_id, outcome)))
    }

    /// Complete a pending task deletion / 完成待处理的任务删除
    async fn complete_task_deletion(
        &self,
        request: Request<CompleteTaskDeletionRequest>,
    ) -> Result<Response<CompleteTaskDeletionResponse>, Status> {
        let req = request.into_inner();
        if req.task_id.is_empty() {
            return Err(Status::invalid_argument("task_id is required"));
        }

        let outcome = self
            .task_lifecycle()
            .complete_deletion(req.task_id.clone())
            .await
            .map_err(Status::from)?;
        Ok(Response::new(completion_response(req.task_id, outcome)))
    }

    /// Update task status (observed state) / 更新任务状态（观测态）
    async fn update_task_status(
        &self,
        request: Request<UpdateTaskStatusRequest>,
    ) -> Result<Response<UpdateTaskStatusResponse>, Status> {
        let req = request.into_inner();
        if req.task_id.is_empty() {
            return Err(Status::invalid_argument("task_id is required"));
        }

        match self
            .task_lifecycle()
            .observe(
                req.task_id,
                TaskObservation::Status {
                    status: req.status,
                    updated_at: req.updated_at,
                },
            )
            .await
            .map_err(Status::from)?
        {
            Some(task) => Ok(Response::new(UpdateTaskStatusResponse {
                success: true,
                message: "Task status updated".to_string(),
                task: Some(task),
            })),
            None => Ok(Response::new(UpdateTaskStatusResponse {
                success: false,
                message: "Task not found".to_string(),
                task: None,
            })),
        }
    }

    /// Update task result fields / 更新任务结果字段
    async fn update_task_result(
        &self,
        request: Request<UpdateTaskResultRequest>,
    ) -> Result<Response<UpdateTaskResultResponse>, Status> {
        let req = request.into_inner();
        if req.task_id.is_empty() {
            return Err(Status::invalid_argument("task_id is required"));
        }

        match self
            .task_lifecycle()
            .observe(
                req.task_id,
                TaskObservation::Result {
                    uri: req.result_uri,
                    status: req.result_status,
                    completed_at: req.completed_at,
                    metadata: req.result_metadata,
                },
            )
            .await
            .map_err(Status::from)?
        {
            Some(task) => Ok(Response::new(UpdateTaskResultResponse {
                success: true,
                message: "Task result updated".to_string(),
                task: Some(task),
            })),
            None => Ok(Response::new(UpdateTaskResultResponse {
                success: false,
                message: "Task not found".to_string(),
                task: None,
            })),
        }
    }
}
