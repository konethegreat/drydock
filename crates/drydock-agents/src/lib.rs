//! Multi-agent Scout, Planner, Guardian, Executor, and Verifier orchestration for Drydock.

pub mod guardian;
pub mod orchestrator;
pub mod planner;
pub mod scout;
pub mod verifier;

pub use guardian::{parse_guardian_verdict, GuardianAgent, GUARDIAN_SYSTEM_PROMPT};
pub use orchestrator::{DrydockPipeline, ExecutionOptions, PipelineExecutionOutcome, PreparedPlan};
pub use planner::{parse_action_plan, strip_code_fence, PlannerAgent, PLANNER_SYSTEM_PROMPT};
pub use scout::{ScoutAgent, ScoutSnapshot};
pub use verifier::{VerifierAgent, DISK_NOISE_TOLERANCE_BYTES, MAX_RAM_REGRESSION_RATIO};
