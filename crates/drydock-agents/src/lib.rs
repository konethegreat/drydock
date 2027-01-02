//! Multi-agent Scout, Planner, Guardian, Executor, and Verifier orchestration for Drydock.

pub mod planner;
pub mod scout;

pub use planner::{parse_action_plan, strip_code_fence, PlannerAgent, PLANNER_SYSTEM_PROMPT};
pub use scout::{ScoutAgent, ScoutSnapshot};
