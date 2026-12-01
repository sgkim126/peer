mod client;
mod commands;
mod error;
mod mapping;
mod position;
mod publish;
mod repository;
mod review;

#[cfg(test)]
mod test_support;

pub use self::client::{DiffRefs, GitLabClient, GitLabReviewSource};
pub use self::error::GitLabError;
pub use self::publish::{PublishError, publish};
pub use self::repository::Repository;
pub use self::review::review_input;

pub const CONVERSATION_MARKER: &str = "<!-- peer-review:conversation:v1 -->";
