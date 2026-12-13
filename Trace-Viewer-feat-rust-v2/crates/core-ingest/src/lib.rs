pub mod engine;
pub mod live;
pub mod parsers;
pub mod triage;

pub use engine::{run_incremental_ingest, IngestConfig, IngestError, IngestReport};
pub use triage::{
    classify_error_is_agent, classify_prompt_session, classify_workstream, clean_goal_text,
    clean_user_text, evaluate_session_triage, is_approval_message, is_automated_prompt,
    is_correction_message, is_hard_abandon_message, is_user_interrupt_text, TriageResult,
};
