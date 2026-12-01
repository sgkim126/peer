use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::num::NonZeroU64;

use log::warn;

use crate::feedback::Feedback;
use crate::gh::GhClient;
use crate::git::CommitHash;
use crate::render::RenderDocument;

use super::commands::{
    self, CreateConversationCommentInput, CreateReviewCommentInput, FeedbackComment,
    PublishedComment, PullRequestInput,
};
use super::feedback::{PreparedReview, fingerprints, marker};
use super::position::{ChangedFile, comment_position};
use super::review::pull_request_commits;
use super::{GitHubClient, GitHubError, Repository};

pub const CONVERSATION_MARKER: &str = "<!-- peer-review:conversation:v1 -->";

#[derive(Debug, Default)]
pub struct PublishReport {
    pub urls: Vec<String>,
    pub published: usize,
    pub skipped: usize,
    pub inline: usize,
    pub recovered: usize,
}

impl fmt::Display for PublishReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Published {} comment(s).", self.published)?;
        write!(
            f,
            " {} inline, {} conversation.",
            self.inline,
            self.published - self.inline
        )?;
        write!(f, " Skipped {} duplicate item(s) or summary.", self.skipped)?;
        if self.recovered != 0 {
            write!(
                f,
                " Confirmed {} comment(s) after an uncertain response.",
                self.recovered
            )?;
        }
        for url in &self.urls {
            write!(f, "\n{url}")?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct ExistingFeedback {
    fingerprints: HashSet<String>,
    urls: HashMap<String, String>,
}

struct PrCommentTarget<'a> {
    pull: PullRequestInput<'a>,
    head: &'a CommitHash,
    commits: &'a [CommitHash],
    files: &'a [ChangedFile],
}

impl GitHubClient {
    #[expect(dead_code)]
    pub async fn publish(
        &self,
        repository: &Repository,
        number: NonZeroU64,
        input: &RenderDocument,
    ) -> Result<PublishReport, GitHubError> {
        let pull = self.pull_request(repository, number).await?;
        let commits = self.pull_request_commits(repository, number, &pull).await?;
        let mut seen = self
            .existing_feedback(repository, number)
            .await?
            .fingerprints;
        let review = PreparedReview::new(input, repository);
        let mut report = PublishReport::default();
        let remaining = review
            .items
            .iter()
            .filter(|item| {
                if seen.insert(item.fingerprint.clone()) {
                    true
                } else {
                    report.skipped += 1;
                    false
                }
            })
            .collect::<Vec<_>>();
        let include_summary = review
            .summary_fingerprint
            .as_ref()
            .is_some_and(|fingerprint| {
                if seen.insert(fingerprint.clone()) {
                    true
                } else {
                    report.skipped += 1;
                    false
                }
            });
        let (files, files_loaded) = if remaining.iter().any(|item| item.location.is_some()) {
            match commands::list_pr_files(&self.gh, PullRequestInput { repository, number }).await {
                Ok(files) => (files, true),
                Err(error) => {
                    warn!(
                        "Could not load changed files; collecting feedback in a conversation comment: {error}"
                    );
                    (Vec::new(), false)
                }
            }
        } else {
            (Vec::new(), false)
        };
        if files_loaded {
            let current = self.pull_request(repository, number).await?;
            if current.base.sha != pull.base.sha || current.head.sha != pull.head.sha {
                return Err(GitHubError::PullRequestChanged);
            }
        }
        let mut fallback_fingerprints = HashSet::new();
        let target = PrCommentTarget {
            pull: PullRequestInput { repository, number },
            head: &pull.head.sha,
            commits: &commits,
            files: &files,
        };
        self.publish_pr_comments(
            &target,
            &remaining,
            false,
            &mut fallback_fingerprints,
            &mut report,
        )
        .await?;
        // Retry unresolved line locations as file comments after confirmation.
        self.publish_pr_comments(
            &target,
            &remaining,
            true,
            &mut fallback_fingerprints,
            &mut report,
        )
        .await?;
        let fallback = remaining
            .into_iter()
            .filter(|item| fallback_fingerprints.contains(&item.fingerprint))
            .collect::<Vec<_>>();
        let summary = review.aggregate(&[], include_summary);
        let feedback = fallback.iter().map(|item| {
            (
                format!("{}\n\n{}", item.body, marker(&item.fingerprint)),
                false,
            )
        });
        for (body, is_summary) in feedback.chain(std::iter::once((summary, true))) {
            if body.trim().is_empty() {
                continue;
            }
            let body = if is_summary {
                format!("{body}\n\n{CONVERSATION_MARKER}")
            } else {
                body
            };
            match commands::create_conversation_comment(
                &self.gh,
                CreateConversationCommentInput {
                    repository,
                    number,
                    body: &body,
                },
            )
            .await
            .map_err(GitHubError::from)
            {
                Ok(PublishedComment { url }) => {
                    report.urls.push(url);
                    report.published += 1;
                }
                Err(error) => {
                    if !error.may_have_published() {
                        return Err(error);
                    }
                    let expected = fingerprints(&body);
                    let confirmed = self.existing_feedback(repository, number).await?;
                    if !expected.is_subset(&confirmed.fingerprints) {
                        return Err(error);
                    }
                    report.urls.extend(
                        expected
                            .iter()
                            .filter_map(|fingerprint| confirmed.urls.get(fingerprint))
                            .cloned()
                            .collect::<BTreeSet<_>>(),
                    );
                    report.published += 1;
                    report.recovered += 1;
                }
            }
        }
        Ok(report)
    }

    async fn publish_pr_comments<'a>(
        &self,
        target: &PrCommentTarget<'_>,
        remaining: &[&'a Feedback],
        file_only: bool,
        fallback_fingerprints: &mut HashSet<&'a String>,
        report: &mut PublishReport,
    ) -> Result<(), GitHubError> {
        let mut uncertain = Vec::new();
        for &item in remaining {
            if file_only && !fallback_fingerprints.contains(&item.fingerprint) {
                continue;
            }
            let mut location = item.location.clone();
            if file_only {
                let Some(location) = location.as_mut().filter(|location| location.line.is_some())
                else {
                    continue;
                };
                location.line = None;
            }
            let position = resolve_commit(item.commit.as_ref(), target.commits)
                .filter(|commit| *commit == target.head)
                .and(location.as_ref())
                .and_then(|location| comment_position(target.files, location));
            let Some(position) = position else {
                fallback_fingerprints.insert(&item.fingerprint);
                continue;
            };
            let body = format!("{}\n\n{}", item.body, marker(&item.fingerprint));
            match commands::create_review_comment(
                &self.gh,
                CreateReviewCommentInput {
                    repository: target.pull.repository,
                    number: target.pull.number,
                    commit_id: target.head,
                    body: &body,
                    target: &position,
                },
            )
            .await
            .map_err(GitHubError::from)
            {
                Ok(PublishedComment { url }) => {
                    fallback_fingerprints.remove(&item.fingerprint);
                    report.urls.push(url);
                    report.published += 1;
                    report.inline += 1;
                }
                Err(error) => {
                    if error.may_have_published() {
                        uncertain.push((item, position.path().to_owned(), error));
                        continue;
                    }
                    warn!(
                        "Could not publish inline feedback at {}: {error}; trying the next comment target",
                        position.path()
                    );
                    fallback_fingerprints.insert(&item.fingerprint);
                }
            }
        }
        if !uncertain.is_empty() {
            let comments = commands::list_review_feedback(&self.gh, target.pull).await?;
            let confirmed = ExistingFeedback::from_comments(comments);
            for (item, path, error) in uncertain {
                if confirmed.fingerprints.contains(&item.fingerprint) {
                    fallback_fingerprints.remove(&item.fingerprint);
                    if let Some(url) = confirmed.urls.get(&item.fingerprint) {
                        report.urls.push(url.clone());
                    }
                    report.published += 1;
                    report.inline += 1;
                    report.recovered += 1;
                } else {
                    warn!(
                        "Could not publish inline feedback at {path}: {error}; trying the next comment target"
                    );
                    fallback_fingerprints.insert(&item.fingerprint);
                }
            }
        }
        Ok(())
    }

    async fn existing_feedback(
        &self,
        repository: &Repository,
        number: NonZeroU64,
    ) -> Result<ExistingFeedback, GitHubError> {
        let input = PullRequestInput { repository, number };
        let mut comments = commands::list_conversation_feedback(&self.gh, input).await?;
        comments.extend(commands::list_review_feedback(&self.gh, input).await?);
        Ok(ExistingFeedback::from_comments(comments))
    }
}

pub async fn publish(
    gh: &GhClient,
    repository: &Repository,
    number: NonZeroU64,
    input: &RenderDocument,
) -> Result<PublishReport, GitHubError> {
    let pr = PullRequestInput { repository, number };
    let pull = commands::get_pull_request(gh, pr).await?;
    let commits = pull_request_commits(gh, pr, &pull).await?;
    let mut seen = existing_feedback(gh, pr).await?.fingerprints;
    let review = PreparedReview::new(input, repository);
    let mut report = PublishReport::default();
    let remaining = review
        .items
        .iter()
        .filter(|item| {
            if seen.insert(item.fingerprint.clone()) {
                true
            } else {
                report.skipped += 1;
                false
            }
        })
        .collect::<Vec<_>>();
    let include_summary = review
        .summary_fingerprint
        .as_ref()
        .is_some_and(|fingerprint| {
            if seen.insert(fingerprint.clone()) {
                true
            } else {
                report.skipped += 1;
                false
            }
        });
    let (files, files_loaded) = if remaining.iter().any(|item| item.location.is_some()) {
        match commands::list_pr_files(gh, pr).await {
            Ok(files) => (files, true),
            Err(error) => {
                warn!(
                    "Could not load changed files; collecting feedback in a conversation comment: {error}"
                );
                (Vec::new(), false)
            }
        }
    } else {
        (Vec::new(), false)
    };
    if files_loaded {
        let current = commands::get_pull_request(gh, pr).await?;
        if current.base.sha != pull.base.sha || current.head.sha != pull.head.sha {
            return Err(GitHubError::PullRequestChanged);
        }
    }
    let mut fallback_fingerprints = HashSet::new();
    let target = PrCommentTarget {
        pull: pr,
        head: &pull.head.sha,
        commits: &commits,
        files: &files,
    };
    publish_pr_comments(
        gh,
        &target,
        &remaining,
        false,
        &mut fallback_fingerprints,
        &mut report,
    )
    .await?;
    // Retry unresolved line locations as file comments after confirmation.
    publish_pr_comments(
        gh,
        &target,
        &remaining,
        true,
        &mut fallback_fingerprints,
        &mut report,
    )
    .await?;
    let fallback = remaining
        .into_iter()
        .filter(|item| fallback_fingerprints.contains(&item.fingerprint))
        .collect::<Vec<_>>();
    let summary = review.aggregate(&[], include_summary);
    let feedback = fallback.iter().map(|item| {
        (
            format!("{}\n\n{}", item.body, marker(&item.fingerprint)),
            false,
        )
    });
    for (body, is_summary) in feedback.chain(std::iter::once((summary, true))) {
        if body.trim().is_empty() {
            continue;
        }
        let body = if is_summary {
            format!("{body}\n\n{CONVERSATION_MARKER}")
        } else {
            body
        };
        match commands::create_conversation_comment(
            gh,
            CreateConversationCommentInput {
                repository,
                number,
                body: &body,
            },
        )
        .await
        .map_err(GitHubError::from)
        {
            Ok(PublishedComment { url }) => {
                report.urls.push(url);
                report.published += 1;
            }
            Err(error) => {
                if !error.may_have_published() {
                    return Err(error);
                }
                let expected = fingerprints(&body);
                let confirmed = existing_feedback(gh, pr).await?;
                if !expected.is_subset(&confirmed.fingerprints) {
                    return Err(error);
                }
                report.urls.extend(
                    expected
                        .iter()
                        .filter_map(|fingerprint| confirmed.urls.get(fingerprint))
                        .cloned()
                        .collect::<BTreeSet<_>>(),
                );
                report.published += 1;
                report.recovered += 1;
            }
        }
    }
    Ok(report)
}

async fn publish_pr_comments<'a>(
    gh: &GhClient,
    target: &PrCommentTarget<'_>,
    remaining: &[&'a Feedback],
    file_only: bool,
    fallback_fingerprints: &mut HashSet<&'a String>,
    report: &mut PublishReport,
) -> Result<(), GitHubError> {
    let mut uncertain = Vec::new();
    for &item in remaining {
        if file_only && !fallback_fingerprints.contains(&item.fingerprint) {
            continue;
        }
        let mut location = item.location.clone();
        if file_only {
            let Some(location) = location.as_mut().filter(|location| location.line.is_some())
            else {
                continue;
            };
            location.line = None;
        }
        let position = resolve_commit(item.commit.as_ref(), target.commits)
            .filter(|commit| *commit == target.head)
            .and(location.as_ref())
            .and_then(|location| comment_position(target.files, location));
        let Some(position) = position else {
            fallback_fingerprints.insert(&item.fingerprint);
            continue;
        };
        let body = format!("{}\n\n{}", item.body, marker(&item.fingerprint));
        match commands::create_review_comment(
            gh,
            CreateReviewCommentInput {
                repository: target.pull.repository,
                number: target.pull.number,
                commit_id: target.head,
                body: &body,
                target: &position,
            },
        )
        .await
        .map_err(GitHubError::from)
        {
            Ok(PublishedComment { url }) => {
                fallback_fingerprints.remove(&item.fingerprint);
                report.urls.push(url);
                report.published += 1;
                report.inline += 1;
            }
            Err(error) => {
                if error.may_have_published() {
                    uncertain.push((item, position.path().to_owned(), error));
                    continue;
                }
                warn!(
                    "Could not publish inline feedback at {}: {error}; trying the next comment target",
                    position.path()
                );
                fallback_fingerprints.insert(&item.fingerprint);
            }
        }
    }
    if !uncertain.is_empty() {
        let comments = commands::list_review_feedback(gh, target.pull).await?;
        let confirmed = ExistingFeedback::from_comments(comments);
        for (item, path, error) in uncertain {
            if confirmed.fingerprints.contains(&item.fingerprint) {
                fallback_fingerprints.remove(&item.fingerprint);
                if let Some(url) = confirmed.urls.get(&item.fingerprint) {
                    report.urls.push(url.clone());
                }
                report.published += 1;
                report.inline += 1;
                report.recovered += 1;
            } else {
                warn!(
                    "Could not publish inline feedback at {path}: {error}; trying the next comment target"
                );
                fallback_fingerprints.insert(&item.fingerprint);
            }
        }
    }
    Ok(())
}

async fn existing_feedback(
    gh: &GhClient,
    input: PullRequestInput<'_>,
) -> Result<ExistingFeedback, GitHubError> {
    let mut comments = commands::list_conversation_feedback(gh, input).await?;
    comments.extend(commands::list_review_feedback(gh, input).await?);
    Ok(ExistingFeedback::from_comments(comments))
}

impl ExistingFeedback {
    fn from_comments(comments: Vec<FeedbackComment>) -> Self {
        let mut existing = ExistingFeedback::default();
        for comment in comments {
            for fingerprint in fingerprints(&comment.body) {
                if let Some(url) = &comment.url {
                    existing.urls.insert(fingerprint.clone(), url.clone());
                }
                existing.fingerprints.insert(fingerprint);
            }
        }
        existing
    }
}

/// Resolves a feedback target only when exactly one current PR commit matches.
fn resolve_commit<'a>(
    target: Option<&CommitHash>,
    commits: &'a [CommitHash],
) -> Option<&'a CommitHash> {
    let target = target?;
    let mut matches = commits.iter().filter(|commit| target.matches(commit));
    let commit = matches.next()?;
    matches.next().is_none().then_some(commit)
}
