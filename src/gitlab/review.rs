use std::collections::HashSet;
use std::num::NonZeroU64;

use log::debug;

use crate::git::CommitHash;
use crate::glab::GlabClient;

use super::client::GitLabReviewInput;
use super::commands::{self, ListCommitDiscussionsInput, MergeRequestInput};
use super::{GitLabError, Repository, mapping};

pub async fn review_input(
    glab: &GlabClient,
    repository: &Repository,
    number: NonZeroU64,
) -> Result<GitLabReviewInput, GitLabError> {
    debug!("loading GitLab review input: repository={repository} merge_request={number}");
    let input = MergeRequestInput { repository, number };
    let merge_request = commands::get_merge_request(glab, input).await?;
    let source = merge_request.source(number)?;
    let commits: Vec<_> = commands::list_mr_commits(glab, input)
        .await?
        .into_iter()
        .map(|commit| commit.id)
        .collect();
    let unique: HashSet<_> = commits.iter().map(CommitHash::as_ref).collect();
    if commits.is_empty()
        || unique.len() != commits.len()
        || !commits.contains(&source.diff_refs.head_sha)
    {
        return Err(GitLabError::IncompleteCommits);
    }
    let mut discussions = commands::list_mr_discussions(glab, input).await?;
    let source_project_id = source
        .source_project_id
        .filter(|project_id| *project_id != source.project_id);
    let mut source_project_accessible = true;
    let mut first_source_request = true;
    for commit in &commits {
        discussions.extend(
            commands::list_commit_discussions(
                glab,
                ListCommitDiscussionsInput {
                    project_id: source.project_id,
                    commit,
                    skip_inaccessible_project: false,
                },
            )
            .await?
            .items,
        );
        if let Some(project_id) = source_project_id
            && source_project_accessible
        {
            // A token scoped to the target may not be able to read the fork.
            // Only the first request can skip an inaccessible fork; later failures
            // must abort the review so partially loaded comments are never used.
            let comments = commands::list_commit_discussions(
                glab,
                ListCommitDiscussionsInput {
                    project_id,
                    commit,
                    skip_inaccessible_project: first_source_request,
                },
            )
            .await?;
            first_source_request = false;
            source_project_accessible = comments.project_accessible;
            discussions.extend(comments.items);
        }
    }
    let current = commands::get_merge_request(glab, input).await?;
    if current.source(number)? != source
        || current.source_branch != merge_request.source_branch
        || current.target_branch != merge_request.target_branch
    {
        return Err(GitLabError::MergeRequestChanged);
    }
    // GitLab's commit list order is not part of the API contract. The local
    // target resolver validates membership and orders this set using Git.
    let context = mapping::review_context(merge_request, discussions);
    debug!(
        "loaded GitLab review input: repository={repository} merge_request={number} commits={} threads={}",
        commits.len(),
        context.comments.len()
    );
    Ok(GitLabReviewInput {
        context,
        commits,
        source,
    })
}
