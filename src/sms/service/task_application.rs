//! Composition only: share existing state with narrowly scoped application services.
//! 仅负责装配：把既有状态共享给职责明确的应用服务。
use super::SmsServiceImpl;
use crate::sms::placement::planner::PlacementPlanner;
use crate::sms::task_operational_state::TaskOperationalStateService;
use crate::sms::tasks::{placement::TaskPlacement, RegisterTask, TaskLifecycle, TaskQueries};

impl SmsServiceImpl {
    pub(crate) fn task_queries(&self) -> TaskQueries {
        self.tasks.queries()
    }

    pub(crate) fn task_lifecycle(&self) -> TaskLifecycle {
        self.tasks.lifecycle(
            self.projects.clone(),
            self.instance_execution_index.clone(),
            self.task_placement(),
            self.mailbox_service.clone(),
        )
    }

    pub(crate) fn placement_planner(&self) -> PlacementPlanner {
        PlacementPlanner::new(
            self.node_service.clone(),
            self.resource_service.clone(),
            self.placement_state.clone(),
            self.instance_execution_index.clone(),
            self.config.heartbeat_timeout as i64,
        )
    }

    pub(crate) fn operational_state_service(&self) -> TaskOperationalStateService {
        self.tasks.operational_state()
    }

    pub(crate) fn task_placement(&self) -> TaskPlacement {
        TaskPlacement::new(
            self.placement_planner(),
            self.operational_state_service(),
            self.task_assignment_service.clone(),
            self.node_service.clone(),
        )
    }

    pub(crate) fn task_registration(&self) -> RegisterTask {
        self.tasks
            .registration(self.projects.clone(), self.task_placement())
    }
}
