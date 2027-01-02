//! Project management over the trusted SMS transport / 通过可信 SMS 传输管理 Project

use tonic::{Request, Response, Status};

use crate::proto::sms::{
    project_service_server::ProjectService, CreateProjectRequest, DeleteProjectRequest,
    DeleteProjectResponse, GetProjectRequest, ListProjectsRequest, ListProjectsResponse, Project,
    UpdateProjectRequest,
};
use crate::sms::service::SmsServiceImpl;

#[tonic::async_trait]
impl ProjectService for SmsServiceImpl {
    async fn list_project_files(
        &self,
        request: Request<GetProjectRequest>,
    ) -> Result<Response<crate::proto::sms::ProjectFiles>, Status> {
        Ok(Response::new(
            self.projects
                .files(&request.into_inner().project_id)
                .await?,
        ))
    }

    async fn remove_project_file(
        &self,
        request: Request<crate::proto::sms::RemoveProjectFileRequest>,
    ) -> Result<Response<DeleteProjectResponse>, Status> {
        self.remove_file_binding(request.into_inner()).await?;
        Ok(Response::new(DeleteProjectResponse { success: true }))
    }

    async fn create_project(
        &self,
        request: Request<CreateProjectRequest>,
    ) -> Result<Response<Project>, Status> {
        let req = request.into_inner();
        Ok(Response::new(
            self.projects
                .create(&req.name, &req.description, &req.parent_project_id)
                .await?,
        ))
    }

    async fn get_project(
        &self,
        request: Request<GetProjectRequest>,
    ) -> Result<Response<Project>, Status> {
        Ok(Response::new(
            self.projects.get(&request.into_inner().project_id).await?,
        ))
    }

    async fn list_projects(
        &self,
        request: Request<ListProjectsRequest>,
    ) -> Result<Response<ListProjectsResponse>, Status> {
        let req = request.into_inner();
        if req.offset < 0 || req.limit < 0 || req.limit > 200 {
            return Err(Status::invalid_argument(
                "limit must be 0-200 and offset must be nonnegative",
            ));
        }
        let projects = self.projects.list().await?;
        let total_count = projects.len() as i32;
        let limit = if req.limit == 0 { 100 } else { req.limit } as usize;
        Ok(Response::new(ListProjectsResponse {
            projects: projects
                .into_iter()
                .skip(req.offset as usize)
                .take(limit)
                .collect(),
            total_count,
            max_depth: crate::sms::projects::MAX_PROJECT_DEPTH,
        }))
    }

    async fn update_project(
        &self,
        request: Request<UpdateProjectRequest>,
    ) -> Result<Response<Project>, Status> {
        let req = request.into_inner();
        Ok(Response::new(
            self.projects
                .update(&req.project_id, &req.name, &req.description)
                .await?,
        ))
    }

    async fn delete_project(
        &self,
        request: Request<DeleteProjectRequest>,
    ) -> Result<Response<DeleteProjectResponse>, Status> {
        let id = request.into_inner().project_id;
        // The same lock covers task registration and child creation through persistence.
        // 同一锁覆盖 task 注册与子项目创建直到持久化完成。
        let guard = self.projects.membership.clone().write_owned().await;
        self.projects.get(&id).await?;
        let tasks = self
            .task_queries()
            .snapshots()
            .await
            .map_err(Status::from)?;
        if tasks.iter().any(|task| task.project_id == id) {
            return Err(Status::failed_precondition("Project still contains tasks"));
        }
        if self
            .projects
            .list()
            .await?
            .iter()
            .any(|p| p.parent_project_id == id)
        {
            return Err(Status::failed_precondition(
                "Project still contains subprojects",
            ));
        }
        self.project_fs.ensure_empty(&id).await?;
        self.projects.delete_unreferenced(&id, guard).await?;
        Ok(Response::new(DeleteProjectResponse { success: true }))
    }
}
