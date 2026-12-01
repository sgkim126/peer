use std::collections::{HashMap, HashSet};
use std::fmt;
use std::num::NonZeroU64;

use crate::feedback::{Feedback, PreparedReview, fingerprints, marker};
use crate::git::CommitHash;
use crate::glab::GlabClient;
use crate::render::RenderDocument;
use crate::stage::StageTarget;

use super::commands::{
    self, CommitInput, CommitRef, CreateCommitDiscussionInput, CreateMrDiscussionInput,
    CreateNoteInput, DiscussionTarget, MergeRequest, MergeRequestInput,
};
use super::position::comment_position;
use super::{
    CONVERSATION_MARKER, DiffRefs, GitLabClient, GitLabError, GitLabReviewSource, Repository,
};

const MAX_NOTE_CHARACTERS: usize = 1_000_000;

#[derive(Clone, Debug, Default)]
pub struct PublishReport {
    pub urls: Vec<String>,
    pub published: usize,
    pub skipped: usize,
    pub inline: usize,
    pub recovered: usize,
}

impl PublishReport {
    fn record(&mut self, url: String, inline: bool, recovered: bool) {
        self.urls.push(url);
        self.published += 1;
        self.inline += usize::from(inline);
        self.recovered += usize::from(recovered);
    }
}

impl fmt::Display for PublishReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Published {} comment(s). {} inline, {} conversation. Skipped {} duplicate item(s) or summary.",
            self.published,
            self.inline,
            self.published - self.inline,
            self.skipped,
        )?;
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

#[derive(Debug)]
pub struct PublishError {
    pub report: PublishReport,
    reason: Box<PublishFailure>,
}

impl fmt::Display for PublishError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}\n{}", self.reason, self.report)
    }
}

impl std::error::Error for PublishError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.reason.as_ref())
    }
}

impl From<GitLabError> for PublishError {
    fn from(error: GitLabError) -> Self {
        Self {
            report: PublishReport::default(),
            reason: Box::new(PublishFailure::Api(error)),
        }
    }
}

#[derive(Debug)]
enum PublishFailure {
    Api(GitLabError),
    SnapshotMismatch,
    InvalidReviewCommits,
    NoteTooLong,
    Unconfirmed {
        request: Option<GitLabError>,
        verification: Option<GitLabError>,
    },
}

impl fmt::Display for PublishFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Api(error) => error.fmt(f),
            Self::SnapshotMismatch => write!(
                f,
                "GitLab merge request differs from the reviewed snapshot; review its current diff before publishing"
            ),
            Self::InvalidReviewCommits => write!(
                f,
                "review commits do not identify the current GitLab merge request head and its commits"
            ),
            Self::NoteTooLong => write!(
                f,
                "GitLab feedback exceeds the 1,000,000-character note limit"
            ),
            Self::Unconfirmed {
                request,
                verification,
            } => {
                write!(
                    f,
                    "GitLab publication could not be confirmed; stopped without posting a duplicate fallback"
                )?;
                if let Some(error) = request {
                    write!(f, ": {error}")?;
                }
                if let Some(error) = verification {
                    write!(f, "; verification failed: {error}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for PublishFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Api(error) => Some(error),
            Self::Unconfirmed {
                request,
                verification,
            } => request
                .as_ref()
                .or(verification.as_ref())
                .map(|error| error as &(dyn std::error::Error + 'static)),
            _ => None,
        }
    }
}

impl From<GitLabError> for PublishFailure {
    fn from(error: GitLabError) -> Self {
        Self::Api(error)
    }
}

impl CommitRef {
    fn diff_refs(&self) -> Option<DiffRefs> {
        let parents = self.parent_ids.as_ref()?;
        // GitLab represents the parent of a root commit with its blank ref.
        let parent = parents.first().cloned().unwrap_or_else(|| {
            CommitHash::new(&"0".repeat(self.id.as_ref().len())).expect("valid blank commit ref")
        });
        Some(DiffRefs {
            base_sha: parent.clone(),
            start_sha: parent,
            head_sha: self.id.clone(),
        })
    }
}

#[derive(Default)]
struct ExistingFeedback {
    fingerprints: HashSet<String>,
    notes: Vec<(HashSet<String>, String)>,
}

impl GitLabClient {
    #[expect(dead_code)]
    pub async fn publish(
        &self,
        repository: &Repository,
        number: NonZeroU64,
        input: &RenderDocument,
    ) -> Result<PublishReport, PublishError> {
        let mut report = PublishReport::default();
        self.publish_review(repository, number, input, &mut report)
            .await
            .map_err(|reason| PublishError {
                report: report.clone(),
                reason: Box::new(reason),
            })?;
        Ok(report)
    }

    async fn publish_review(
        &self,
        repository: &Repository,
        number: NonZeroU64,
        input: &RenderDocument,
        report: &mut PublishReport,
    ) -> Result<(), PublishFailure> {
        let review = PreparedReview::for_gitlab(input, repository);
        if review.items.is_empty() && review.summary_fingerprint.is_none() {
            return Ok(());
        }
        let merge_request = self.merge_request(repository, number).await?;
        let source = merge_request.source(number)?;
        if input
            .source
            .as_ref()
            .is_some_and(|expected| expected != &source)
        {
            return Err(PublishFailure::SnapshotMismatch);
        }
        let merge_request_input = MergeRequestInput { repository, number };
        let commits = commands::list_mr_commits(&self.glab, merge_request_input)
            .await
            .map_err(GitLabError::from)?;
        validate_commits(input, &commits, &source)?;

        let mut seen = self
            .existing_feedback(repository, number, None)
            .await?
            .fingerprints;
        let remaining: Vec<_> = review
            .items
            .iter()
            .filter(|item| {
                let is_new = seen.insert(item.fingerprint.clone());
                report.skipped += usize::from(!is_new);
                is_new
            })
            .collect();
        let include_summary = review
            .summary_fingerprint
            .as_ref()
            .is_some_and(|fingerprint| {
                let is_new = seen.insert(fingerprint.clone());
                report.skipped += usize::from(!is_new);
                is_new
            });
        if remaining.is_empty() && !include_summary {
            return Ok(());
        }
        // Each feedback item and the summary are separate notes, including fallbacks.
        let body = summary_body(&review, include_summary);
        check_body(&body)?;
        for item in &remaining {
            check_body(&inline_body(item))?;
        }

        // Commit discussions are not returned by the MR discussions API.
        // Check every MR commit so a changed feedback target cannot hide a
        // previous publication. Summaries are only published on the MR itself.
        let mut commit_fingerprints = HashSet::new();
        if !remaining.is_empty() {
            for commit in &commits {
                match self
                    .existing_feedback(repository, number, Some(&commit.id))
                    .await
                {
                    Ok(existing) => commit_fingerprints.extend(existing.fingerprints),
                    Err(GitLabError::Api { status: 404, .. }) => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
        let mut files_by_commit = HashMap::new();
        let mut planned = Vec::new();
        for item in remaining {
            if commit_fingerprints.contains(&item.fingerprint) {
                report.skipped += 1;
                continue;
            }
            let commit = item_commit(item, &commits);
            if let Some(commit) = commit
                && item.location.is_some()
                && commit.diff_refs().is_some()
                && !files_by_commit.contains_key(commit.id.as_ref())
            {
                let files = commands::list_commit_diff(
                    &self.glab,
                    CommitInput {
                        repository,
                        commit: &commit.id,
                    },
                )
                .await
                .map_err(GitLabError::from)
                .or_else(|error| match error {
                    GitLabError::Api {
                        status: 404 | 413, ..
                    } => Ok(vec![]),
                    _ => Err(error),
                })?;
                files_by_commit.insert(commit.id.as_ref().to_string(), files);
            }
            let mut positions = Vec::new();
            if let Some(commit) = commit
                && let Some(refs) = commit.diff_refs()
                && let Some(location) = &item.location
                && let Some(files) = files_by_commit.get(commit.id.as_ref())
            {
                if location.line.is_some()
                    && let Some(position) = comment_position(files, location, &refs)
                {
                    positions.push(position);
                }
                let mut file_location = location.clone();
                file_location.line = None;
                if let Some(position) = comment_position(files, &file_location, &refs) {
                    positions.push(position);
                }
            }
            planned.push((item, commit, positions));
        }
        if planned.is_empty() && body.is_empty() {
            return Ok(());
        }
        self.assert_current(repository, number, &merge_request)
            .await?;
        for (item, commit, positions) in planned {
            let body = inline_body(item);
            let mut candidates = Vec::new();
            if let Some(commit) = commit {
                for position in &positions {
                    candidates.push((
                        Some(DiscussionTarget {
                            commit: &commit.id,
                            position,
                        }),
                        None,
                        true,
                    ));
                }
                candidates.push((None, Some(&commit.id), false));
            }
            candidates.push((None, None, false));
            for (target, commit_target, inline) in candidates {
                self.assert_current(repository, number, &merge_request)
                    .await?;
                let result = match commit_target {
                    Some(commit) => {
                        commands::create_commit_discussion(
                            &self.glab,
                            CreateCommitDiscussionInput {
                                commit: CommitInput { repository, commit },
                                body: &body,
                            },
                        )
                        .await
                    }
                    None => {
                        commands::create_mr_discussion(
                            &self.glab,
                            CreateMrDiscussionInput {
                                merge_request: merge_request_input,
                                body: &body,
                                target,
                            },
                        )
                        .await
                    }
                }
                .map_err(GitLabError::from);
                match result {
                    Ok(discussion) => match discussion.notes.first() {
                        Some(note) => report.record(
                            feedback_url(repository, number, commit_target, note.id),
                            inline,
                            false,
                        ),
                        None => {
                            let url = self
                                .confirm_publication(repository, number, commit_target, &body, None)
                                .await?;
                            report.record(url, inline, true);
                        }
                    },
                    Err(error) if error.may_have_published() => {
                        let url = self
                            .confirm_publication(
                                repository,
                                number,
                                commit_target,
                                &body,
                                Some(error),
                            )
                            .await?;
                        report.record(url, inline, true);
                    }
                    Err(GitLabError::Api {
                        status: 400 | 422,
                        position_invalid: true,
                        ..
                    }) if inline => continue,
                    Err(GitLabError::Api {
                        status: 400 | 422,
                        commit_invalid: true,
                        ..
                    }) if commit_target.is_some() || inline => continue,
                    Err(GitLabError::Api { status: 404, .. }) if commit_target.is_some() => {
                        continue;
                    }
                    Err(error) => return Err(error.into()),
                }
                break;
            }
        }
        if !body.is_empty() {
            self.assert_current(repository, number, &merge_request)
                .await?;
            match commands::create_note(
                &self.glab,
                CreateNoteInput {
                    merge_request: merge_request_input,
                    body: &body,
                },
            )
            .await
            .map_err(GitLabError::from)
            {
                Ok(note) => report.record(note_url(repository, number, note.id), false, false),
                Err(error) if error.may_have_published() => {
                    let url = self
                        .confirm_publication(repository, number, None, &body, Some(error))
                        .await?;
                    report.record(url, false, true);
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    async fn assert_current(
        &self,
        repository: &Repository,
        number: NonZeroU64,
        expected: &MergeRequest,
    ) -> Result<(), PublishFailure> {
        let current = self.merge_request(repository, number).await?;
        if current.source(number)? != expected.source(number)? {
            return Err(PublishFailure::SnapshotMismatch);
        }
        if current.source_branch != expected.source_branch {
            return Err(PublishFailure::SnapshotMismatch);
        }
        if current.target_branch != expected.target_branch {
            return Err(PublishFailure::SnapshotMismatch);
        }
        Ok(())
    }

    async fn existing_feedback(
        &self,
        repository: &Repository,
        number: NonZeroU64,
        commit: Option<&CommitHash>,
    ) -> Result<ExistingFeedback, GitLabError> {
        let mut result = ExistingFeedback::default();
        let discussions = match commit {
            Some(commit) => {
                commands::list_commit_feedback(&self.glab, CommitInput { repository, commit })
                    .await?
            }
            None => {
                commands::list_mr_feedback(&self.glab, MergeRequestInput { repository, number })
                    .await?
            }
        };
        for note in discussions
            .into_iter()
            .flat_map(|discussion| discussion.notes)
        {
            if note.system {
                continue;
            }
            if note.internal {
                continue;
            }
            if note.confidential {
                continue;
            }
            let markers = fingerprints(&note.body);
            if !markers.is_empty() {
                result.fingerprints.extend(markers.iter().cloned());
                result
                    .notes
                    .push((markers, feedback_url(repository, number, commit, note.id)));
            }
        }
        Ok(result)
    }

    async fn confirm_publication(
        &self,
        repository: &Repository,
        number: NonZeroU64,
        commit: Option<&CommitHash>,
        body: &str,
        request: Option<GitLabError>,
    ) -> Result<String, PublishFailure> {
        let expected = fingerprints(body);
        match self.existing_feedback(repository, number, commit).await {
            Ok(existing) => {
                if !expected.is_empty()
                    && let Some((_, url)) = existing
                        .notes
                        .into_iter()
                        .find(|(markers, _)| expected.is_subset(markers))
                {
                    return Ok(url);
                }
                Err(PublishFailure::Unconfirmed {
                    request,
                    verification: None,
                })
            }
            Err(error) => Err(PublishFailure::Unconfirmed {
                request,
                verification: Some(error),
            }),
        }
    }
}

pub async fn publish(
    glab: &GlabClient,
    repository: &Repository,
    number: NonZeroU64,
    input: &RenderDocument,
) -> Result<PublishReport, PublishError> {
    let mut report = PublishReport::default();
    publish_review(glab, repository, number, input, &mut report)
        .await
        .map_err(|reason| PublishError {
            report: report.clone(),
            reason: Box::new(reason),
        })?;
    Ok(report)
}

async fn publish_review(
    glab: &GlabClient,
    repository: &Repository,
    number: NonZeroU64,
    input: &RenderDocument,
    report: &mut PublishReport,
) -> Result<(), PublishFailure> {
    let review = PreparedReview::for_gitlab(input, repository);
    if review.items.is_empty() && review.summary_fingerprint.is_none() {
        return Ok(());
    }
    let mr = MergeRequestInput { repository, number };
    let merge_request = commands::get_merge_request(glab, mr)
        .await
        .map_err(GitLabError::from)?;
    let source = merge_request.source(number)?;
    if input
        .source
        .as_ref()
        .is_some_and(|expected| expected != &source)
    {
        return Err(PublishFailure::SnapshotMismatch);
    }
    let commits = commands::list_mr_commits(glab, mr)
        .await
        .map_err(GitLabError::from)?;
    validate_commits(input, &commits, &source)?;

    let mut seen = existing_feedback(glab, mr, None).await?.fingerprints;
    let remaining: Vec<_> = review
        .items
        .iter()
        .filter(|item| {
            let is_new = seen.insert(item.fingerprint.clone());
            report.skipped += usize::from(!is_new);
            is_new
        })
        .collect();
    let include_summary = review
        .summary_fingerprint
        .as_ref()
        .is_some_and(|fingerprint| {
            let is_new = seen.insert(fingerprint.clone());
            report.skipped += usize::from(!is_new);
            is_new
        });
    if remaining.is_empty() && !include_summary {
        return Ok(());
    }
    // Each feedback item and the summary are separate notes, including fallbacks.
    let body = summary_body(&review, include_summary);
    check_body(&body)?;
    for item in &remaining {
        check_body(&inline_body(item))?;
    }

    // Commit discussions are not returned by the MR discussions API.
    // Check every MR commit so a changed feedback target cannot hide a
    // previous publication. Summaries are only published on the MR itself.
    let mut commit_fingerprints = HashSet::new();
    if !remaining.is_empty() {
        for commit in &commits {
            match existing_feedback(glab, mr, Some(&commit.id)).await {
                Ok(existing) => commit_fingerprints.extend(existing.fingerprints),
                Err(GitLabError::Api { status: 404, .. }) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    let mut files_by_commit = HashMap::new();
    let mut planned = Vec::new();
    for item in remaining {
        if commit_fingerprints.contains(&item.fingerprint) {
            report.skipped += 1;
            continue;
        }
        let commit = item_commit(item, &commits);
        if let Some(commit) = commit
            && item.location.is_some()
            && commit.diff_refs().is_some()
            && !files_by_commit.contains_key(commit.id.as_ref())
        {
            let files = commands::list_commit_diff(
                glab,
                CommitInput {
                    repository,
                    commit: &commit.id,
                },
            )
            .await
            .map_err(GitLabError::from)
            .or_else(|error| match error {
                GitLabError::Api {
                    status: 404 | 413, ..
                } => Ok(vec![]),
                _ => Err(error),
            })?;
            files_by_commit.insert(commit.id.as_ref().to_string(), files);
        }
        let mut positions = Vec::new();
        if let Some(commit) = commit
            && let Some(refs) = commit.diff_refs()
            && let Some(location) = &item.location
            && let Some(files) = files_by_commit.get(commit.id.as_ref())
        {
            if location.line.is_some()
                && let Some(position) = comment_position(files, location, &refs)
            {
                positions.push(position);
            }
            let mut file_location = location.clone();
            file_location.line = None;
            if let Some(position) = comment_position(files, &file_location, &refs) {
                positions.push(position);
            }
        }
        planned.push((item, commit, positions));
    }
    if planned.is_empty() && body.is_empty() {
        return Ok(());
    }
    assert_current(glab, mr, &merge_request).await?;
    for (item, commit, positions) in planned {
        let body = inline_body(item);
        let mut candidates = Vec::new();
        if let Some(commit) = commit {
            for position in &positions {
                candidates.push((
                    Some(DiscussionTarget {
                        commit: &commit.id,
                        position,
                    }),
                    None,
                    true,
                ));
            }
            candidates.push((None, Some(&commit.id), false));
        }
        candidates.push((None, None, false));
        for (target, commit_target, inline) in candidates {
            assert_current(glab, mr, &merge_request).await?;
            let result = match commit_target {
                Some(commit) => {
                    commands::create_commit_discussion(
                        glab,
                        CreateCommitDiscussionInput {
                            commit: CommitInput { repository, commit },
                            body: &body,
                        },
                    )
                    .await
                }
                None => {
                    commands::create_mr_discussion(
                        glab,
                        CreateMrDiscussionInput {
                            merge_request: mr,
                            body: &body,
                            target,
                        },
                    )
                    .await
                }
            }
            .map_err(GitLabError::from);
            match result {
                Ok(discussion) => match discussion.notes.first() {
                    Some(note) => report.record(
                        feedback_url(repository, number, commit_target, note.id),
                        inline,
                        false,
                    ),
                    None => {
                        let url = confirm_publication(glab, mr, commit_target, &body, None).await?;
                        report.record(url, inline, true);
                    }
                },
                Err(error) if error.may_have_published() => {
                    let url =
                        confirm_publication(glab, mr, commit_target, &body, Some(error)).await?;
                    report.record(url, inline, true);
                }
                Err(GitLabError::Api {
                    status: 400 | 422,
                    position_invalid: true,
                    ..
                }) if inline => continue,
                Err(GitLabError::Api {
                    status: 400 | 422,
                    commit_invalid: true,
                    ..
                }) if commit_target.is_some() || inline => continue,
                Err(GitLabError::Api { status: 404, .. }) if commit_target.is_some() => {
                    continue;
                }
                Err(error) => return Err(error.into()),
            }
            break;
        }
    }
    if !body.is_empty() {
        assert_current(glab, mr, &merge_request).await?;
        match commands::create_note(
            glab,
            CreateNoteInput {
                merge_request: mr,
                body: &body,
            },
        )
        .await
        .map_err(GitLabError::from)
        {
            Ok(note) => report.record(note_url(repository, number, note.id), false, false),
            Err(error) if error.may_have_published() => {
                let url = confirm_publication(glab, mr, None, &body, Some(error)).await?;
                report.record(url, false, true);
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

async fn assert_current(
    glab: &GlabClient,
    mr: MergeRequestInput<'_>,
    expected: &MergeRequest,
) -> Result<(), PublishFailure> {
    let current = commands::get_merge_request(glab, mr)
        .await
        .map_err(GitLabError::from)?;
    if current.source(mr.number)? != expected.source(mr.number)? {
        return Err(PublishFailure::SnapshotMismatch);
    }
    if current.source_branch != expected.source_branch {
        return Err(PublishFailure::SnapshotMismatch);
    }
    if current.target_branch != expected.target_branch {
        return Err(PublishFailure::SnapshotMismatch);
    }
    Ok(())
}

async fn existing_feedback(
    glab: &GlabClient,
    mr: MergeRequestInput<'_>,
    commit: Option<&CommitHash>,
) -> Result<ExistingFeedback, GitLabError> {
    let mut result = ExistingFeedback::default();
    let discussions = match commit {
        Some(commit) => {
            commands::list_commit_feedback(
                glab,
                CommitInput {
                    repository: mr.repository,
                    commit,
                },
            )
            .await?
        }
        None => commands::list_mr_feedback(glab, mr).await?,
    };
    for note in discussions
        .into_iter()
        .flat_map(|discussion| discussion.notes)
    {
        if note.system {
            continue;
        }
        if note.internal {
            continue;
        }
        if note.confidential {
            continue;
        }
        let markers = fingerprints(&note.body);
        if !markers.is_empty() {
            result.fingerprints.extend(markers.iter().cloned());
            result.notes.push((
                markers,
                feedback_url(mr.repository, mr.number, commit, note.id),
            ));
        }
    }
    Ok(result)
}

async fn confirm_publication(
    glab: &GlabClient,
    mr: MergeRequestInput<'_>,
    commit: Option<&CommitHash>,
    body: &str,
    request: Option<GitLabError>,
) -> Result<String, PublishFailure> {
    let expected = fingerprints(body);
    match existing_feedback(glab, mr, commit).await {
        Ok(existing) => {
            if !expected.is_empty()
                && let Some((_, url)) = existing
                    .notes
                    .into_iter()
                    .find(|(markers, _)| expected.is_subset(markers))
            {
                return Ok(url);
            }
            Err(PublishFailure::Unconfirmed {
                request,
                verification: None,
            })
        }
        Err(error) => Err(PublishFailure::Unconfirmed {
            request,
            verification: Some(error),
        }),
    }
}

fn validate_commits(
    input: &RenderDocument,
    commits: &[CommitRef],
    source: &GitLabReviewSource,
) -> Result<(), PublishFailure> {
    let unique: HashSet<_> = commits.iter().map(|commit| commit.id.as_ref()).collect();
    if commits.is_empty() {
        return Err(GitLabError::IncompleteCommits.into());
    }
    if unique.len() != commits.len() {
        return Err(GitLabError::IncompleteCommits.into());
    }
    if !commits
        .iter()
        .any(|commit| commit.id == source.diff_refs.head_sha)
    {
        return Err(GitLabError::IncompleteCommits.into());
    }
    let mut referenced: Vec<_> = input
        .ordered_commits
        .iter()
        .chain(input.findings.iter().map(|finding| &finding.commit))
        .chain(
            input
                .questions
                .iter()
                .flat_map(|question| question.related_commits.iter()),
        )
        .chain(
            input
                .questions
                .iter()
                .filter_map(|question| question.location.as_ref().map(|location| &location.commit)),
        )
        .chain(
            input
                .recommendations
                .iter()
                .flat_map(|recommendation| recommendation.related_commits.iter()),
        )
        .collect();
    for stage in &input.stages {
        match &stage.target {
            StageTarget::Commit(commit) => referenced.push(commit),
            StageTarget::Range { from, to } => {
                if !from.matches(&source.diff_refs.base_sha)
                    && !from.matches(&source.diff_refs.start_sha)
                {
                    referenced.push(from);
                }
                referenced.push(to);
            }
        }
    }
    if referenced.iter().any(|hash| {
        commits
            .iter()
            .filter(|commit| hash.matches(&commit.id))
            .count()
            != 1
    }) {
        return Err(PublishFailure::InvalidReviewCommits);
    }
    if input.source.is_none() {
        let head = &source.diff_refs.head_sha;
        let has_head = input.ordered_commits.last().map_or_else(
            || referenced.iter().any(|commit| commit.matches(head)),
            |commit| commit.matches(head),
        );
        if !has_head {
            return Err(PublishFailure::InvalidReviewCommits);
        }
    }
    Ok(())
}

fn item_commit<'a>(item: &Feedback, commits: &'a [CommitRef]) -> Option<&'a CommitRef> {
    let hash = item.commit.as_ref()?;
    commits.iter().find(|commit| hash.matches(&commit.id))
}

fn inline_body(item: &Feedback) -> String {
    format!("{}\n\n{}", item.body, marker(&item.fingerprint))
}

fn summary_body(review: &PreparedReview, include_summary: bool) -> String {
    let body = review.aggregate(&[], include_summary);
    if body.trim().is_empty() {
        String::new()
    } else {
        format!("{body}\n\n{CONVERSATION_MARKER}")
    }
}

fn check_body(body: &str) -> Result<(), PublishFailure> {
    if body.chars().take(MAX_NOTE_CHARACTERS + 1).count() > MAX_NOTE_CHARACTERS {
        Err(PublishFailure::NoteTooLong)
    } else {
        Ok(())
    }
}

fn feedback_url(
    repository: &Repository,
    number: NonZeroU64,
    commit: Option<&CommitHash>,
    id: NonZeroU64,
) -> String {
    match commit {
        Some(commit) => format!("https://gitlab.com/{repository}/-/commit/{commit}#note_{id}"),
        None => note_url(repository, number, id),
    }
}

fn note_url(repository: &Repository, number: NonZeroU64, id: NonZeroU64) -> String {
    format!("https://gitlab.com/{repository}/-/merge_requests/{number}#note_{id}")
}

#[cfg(test)]
mod tests;
