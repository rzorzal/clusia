//! Clúsia's state on disk. Every write is atomic; unreadable files are quarantined, never deleted.

pub mod activity;
pub mod agent;
pub mod atomic;
pub mod cache;
pub mod calls;
pub mod checks;
pub mod config;
pub mod diagrams;
pub mod hidden;
pub mod local;
pub mod review_history;
pub mod reviews;
pub mod stories;
pub mod tabs;
pub mod test_runs;
pub mod usage;

pub use activity::{append_activity, read_activity};
pub use agent::{load_agent_state, save_agent_state};
pub use cache::{delete_review_cache, load_review_cache, review_cache_parses, save_review_cache};
pub use calls::{delete_calls, load_index, save_index};
pub use checks::{delete_checks, load_checks, save_checks};
pub use config::{ConfigKeyError, Loaded, get_value, load_config, save_config, set_value};
pub use diagrams::{
    delete_diagrams, load_diagram_version, load_diagram_versions, load_latest_diagram_version,
    next_diagram_number, save_diagram_version,
};
pub use hidden::{delete_hidden, load_hidden, save_hidden};
pub use local::{load_local_reviews, save_local_reviews};
pub use review_history::{load_review_history, save_review_history};
pub use reviews::{ReviewLoad, delete_review, list_reviews, load_review, save_review};
pub use stories::{
    delete_stories, load_latest_story_version, load_read_marks, load_story_version,
    load_story_versions, next_story_number, save_read_marks, save_story_version,
};
pub use tabs::{load_open_tabs, save_open_tabs};
pub use test_runs::{delete_tests, load_tests, save_tests};
pub use usage::{append_usage, read_usage};

/// Seconds since the Unix epoch, for quarantine suffixes.
pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
