//! Inicio de merge y rebase contra las puntas exactas mostradas en la vista previa.

use std::path::Path;
use std::process::Output;

use serde::Deserialize;

use super::diagnostics::Diagnostic;
use super::history;
use super::no_commit_pick;
use super::repository::{self, RepoOperation, Repository};
use super::{stash, status};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationPrecondition {
    source_ref: String,
    target_ref: String,
    source_oid: String,
    target_oid: String,
}

impl IntegrationPrecondition {
    pub(super) fn source_oid(&self) -> &str {
        &self.source_oid
    }

    pub(super) fn target_oid(&self) -> &str {
        &self.target_oid
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitSequencePrecondition {
    target_ref: String,
    target_oid: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeOptions {
    no_fast_forward: bool,
    #[serde(default)]
    pub(super) checkout_target: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum IntegrationError {
    Stale(String),
    InProgress {
        kind: String,
        source: String,
        target: String,
    },
    MergeConflict {
        source: String,
        target: String,
        count: usize,
    },
    RebaseConflict {
        source: String,
        target: String,
        sha: String,
        count: usize,
    },
    CherryPickConflict {
        sha: String,
        target: String,
        count: usize,
    },
    RevertConflict {
        sha: String,
        target: String,
        count: usize,
    },
    MainlineRequired(String),
    MainlineInvalid {
        sha: String,
        parent: usize,
        count: usize,
    },
    Stash(stash::StashError),
    Diagnostic(Diagnostic),
    WithDiagnostic(Box<IntegrationError>, Diagnostic),
}

impl IntegrationError {
    fn with_diagnostic(self, diagnostic: Diagnostic) -> Self {
        Self::WithDiagnostic(Box::new(self), diagnostic)
    }

    #[cfg(test)]
    fn into_classification(self) -> Self {
        match self {
            Self::WithDiagnostic(error, _) => error.into_classification(),
            _ => self,
        }
    }

    #[cfg(test)]
    fn classification(&self) -> &Self {
        match self {
            Self::WithDiagnostic(error, _) => error.classification(),
            _ => self,
        }
    }
}

pub fn merge(
    repository: &Path,
    source: &str,
    options: &MergeOptions,
    precondition: &IntegrationPrecondition,
) -> Result<Repository, IntegrationError> {
    verify(repository, source, precondition, true)?;
    let mut args = vec!["merge", "--no-edit"];
    if options.no_fast_forward {
        args.push("--no-ff");
    }
    args.push(&precondition.source_oid);
    let autostash =
        stash::AutostashObservation::capture(repository).map_err(IntegrationError::Stash)?;
    let output = command(repository, &args)?;
    let diagnostic = Diagnostic::command("integration.execute", &args, &output);
    if autostash
        .recover_if_conflicted(repository)
        .map_err(IntegrationError::Stash)?
    {
        return Err(IntegrationError::Stash(stash::StashError::AutoConflict {
            count: conflict_count(repository)?,
            diagnostic,
        }));
    }
    if output.status.success() {
        return rediscover(repository);
    }
    let count = conflict_count(repository).map_err(|error| {
        IntegrationError::Diagnostic(
            diagnostic
                .clone()
                .with_context(format!("Reading conflict state also failed: {error:?}")),
        )
    })?;
    if count > 0 {
        return Err(IntegrationError::MergeConflict {
            source: display_ref(&precondition.source_ref).to_owned(),
            target: display_ref(&precondition.target_ref).to_owned(),
            count,
        }
        .with_diagnostic(diagnostic));
    }
    Err(IntegrationError::Diagnostic(diagnostic))
}

/// Decide whether the explicitly selected local target requires a switch.
/// Both refs must resolve exactly as previewed before a switch is allowed.
pub(super) fn merge_checkout_target<'a>(
    repository: &Path,
    source: &str,
    precondition: &'a IntegrationPrecondition,
) -> Result<Option<&'a str>, IntegrationError> {
    let target = precondition
        .target_ref
        .strip_prefix("refs/heads/")
        .filter(|branch| !branch.is_empty())
        .ok_or_else(|| IntegrationError::Stale(precondition.target_ref.clone()))?;
    if !source.starts_with("refs/heads/") && !source.starts_with("refs/remotes/") {
        return Err(IntegrationError::Stale(source.to_owned()));
    }
    let current = verify(repository, source, precondition, false)?;
    if !current && stash::recovery_kind(repository).is_some() {
        return Err(IntegrationError::Stash(stash::StashError::Stale(
            "stash recovery".to_owned(),
        )));
    }
    Ok((!current).then_some(target))
}

pub fn rebase(
    repository: &Path,
    onto: &str,
    precondition: &IntegrationPrecondition,
) -> Result<Repository, IntegrationError> {
    verify(repository, onto, precondition, true)?;
    let args = ["rebase", &precondition.source_oid];
    let autostash =
        stash::AutostashObservation::capture(repository).map_err(IntegrationError::Stash)?;
    let output = command(repository, &args)?;
    let diagnostic = Diagnostic::command("integration.execute", &args, &output);
    if autostash
        .recover_if_conflicted(repository)
        .map_err(IntegrationError::Stash)?
    {
        return Err(IntegrationError::Stash(stash::StashError::AutoConflict {
            count: conflict_count(repository)?,
            diagnostic,
        }));
    }
    if output.status.success() {
        return rediscover(repository);
    }
    let count = conflict_count(repository).map_err(|error| {
        IntegrationError::Diagnostic(
            diagnostic
                .clone()
                .with_context(format!("Reading conflict state also failed: {error:?}")),
        )
    })?;
    if count > 0 {
        return Err(IntegrationError::RebaseConflict {
            source: display_ref(&precondition.target_ref).to_owned(),
            target: display_ref(&precondition.source_ref).to_owned(),
            sha: read_short(repository, "REBASE_HEAD").unwrap_or_else(|| "HEAD".to_owned()),
            count,
        }
        .with_diagnostic(diagnostic));
    }
    Err(IntegrationError::Diagnostic(diagnostic))
}

pub fn cherry_pick(
    repository: &Path,
    shas: &[String],
    precondition: &CommitSequencePrecondition,
    mainline: Option<usize>,
    no_commit: bool,
) -> Result<Repository, IntegrationError> {
    let shas = verify_sequence(repository, shas, precondition, mainline)?;
    if no_commit {
        return cherry_pick_staged(repository, shas, precondition, mainline);
    }
    let mut args = vec!["cherry-pick", "--no-edit"];
    let mainline_value = mainline.map(|parent| parent.to_string());
    if let Some(value) = mainline_value.as_deref() {
        args.extend(["-m", value]);
    }
    args.extend(shas.iter().map(String::as_str));
    let output = command(repository, &args)?;
    if output.status.success() {
        return rediscover(repository);
    }
    let diagnostic = Diagnostic::command("integration.execute", &args, &output);
    let count = conflict_count(repository).map_err(|error| {
        IntegrationError::Diagnostic(
            diagnostic
                .clone()
                .with_context(format!("Reading conflict state also failed: {error:?}")),
        )
    })?;
    if count > 0 {
        return Err(IntegrationError::CherryPickConflict {
            sha: read_short(repository, "CHERRY_PICK_HEAD").unwrap_or_else(|| "HEAD".to_owned()),
            target: precondition.target_ref.clone(),
            count,
        }
        .with_diagnostic(diagnostic));
    }
    Err(IntegrationError::Diagnostic(diagnostic))
}

pub(super) fn cherry_pick_staged(
    repository: &Path,
    shas: Vec<String>,
    precondition: &CommitSequencePrecondition,
    mainline: Option<usize>,
) -> Result<Repository, IntegrationError> {
    match no_commit_pick::start(repository, shas, mainline).map_err(IntegrationError::Diagnostic)? {
        Some(conflict) => Err(IntegrationError::CherryPickConflict {
            sha: conflict.sha,
            target: precondition.target_ref.clone(),
            count: conflict.count,
        }
        .with_diagnostic(conflict.diagnostic)),
        None => rediscover(repository),
    }
}

pub fn revert(
    repository: &Path,
    shas: &[String],
    precondition: &CommitSequencePrecondition,
    mainline: Option<usize>,
) -> Result<Repository, IntegrationError> {
    let shas = verify_sequence(repository, shas, precondition, mainline)?;
    let mut args = vec!["revert", "--no-edit"];
    let mainline_value = mainline.map(|parent| parent.to_string());
    if let Some(value) = mainline_value.as_deref() {
        args.extend(["-m", value]);
    }
    args.extend(shas.iter().map(String::as_str));
    let output = command(repository, &args)?;
    if output.status.success() {
        return rediscover(repository);
    }
    let diagnostic = Diagnostic::command("integration.execute", &args, &output);
    let count = conflict_count(repository).map_err(|error| {
        IntegrationError::Diagnostic(
            diagnostic
                .clone()
                .with_context(format!("Reading conflict state also failed: {error:?}")),
        )
    })?;
    if count > 0 {
        return Err(IntegrationError::RevertConflict {
            sha: read_short(repository, "REVERT_HEAD").unwrap_or_else(|| "HEAD".to_owned()),
            target: precondition.target_ref.clone(),
            count,
        }
        .with_diagnostic(diagnostic));
    }
    Err(IntegrationError::Diagnostic(diagnostic))
}

fn verify(
    repository: &Path,
    source: &str,
    precondition: &IntegrationPrecondition,
    require_current_target: bool,
) -> Result<bool, IntegrationError> {
    if source != precondition.source_ref {
        return Err(IntegrationError::Stale(source.to_owned()));
    }
    let current = repository::discover(repository).map_err(IntegrationError::Diagnostic)?;
    if let Some((kind, operation_source, operation_target)) = operation_parts(current.operation()) {
        return Err(IntegrationError::InProgress {
            kind,
            source: operation_source,
            target: operation_target,
        });
    }
    let repo = gix::open(repository).map_err(|error| {
        IntegrationError::Diagnostic(Diagnostic::cause("integration.open", &error))
    })?;
    let current_target = if precondition.target_ref.starts_with("refs/") {
        repo.head_name()
            .map_err(|error| {
                IntegrationError::Diagnostic(Diagnostic::cause("integration.readHead", &error))
            })?
            .is_some_and(|name| name.as_bstr() == precondition.target_ref.as_bytes())
    } else {
        current.head == precondition.target_ref
    };
    if require_current_target && !current_target {
        return Err(IntegrationError::Stale(precondition.target_ref.clone()));
    }
    let source_oid = resolve_integration_commit(&repo, &precondition.source_ref)?;
    let target_oid = resolve_integration_commit(&repo, &precondition.target_ref)?;
    if source_oid.to_string() != precondition.source_oid {
        return Err(IntegrationError::Stale(precondition.source_ref.clone()));
    }
    if target_oid.to_string() != precondition.target_oid {
        return Err(IntegrationError::Stale(precondition.target_ref.clone()));
    }
    Ok(current_target)
}

fn resolve_integration_commit(
    repo: &gix::Repository,
    reference: &str,
) -> Result<gix::ObjectId, IntegrationError> {
    let stale = || IntegrationError::Stale(reference.to_owned());
    if !reference.starts_with("refs/") {
        return history::resolve_commit(repo, reference)
            .map_err(|error| stale().with_diagnostic(history_diagnostic(error)));
    }
    let mut found = repo.find_reference(reference).map_err(|error| {
        stale().with_diagnostic(Diagnostic::cause("integration.findRef", &error))
    })?;
    if found.name().as_bstr() != reference.as_bytes() {
        return Err(stale());
    }
    found
        .peel_to_commit()
        .map(|commit| commit.id)
        .map_err(|error| {
            stale().with_diagnostic(Diagnostic::cause("integration.resolveRef", &error))
        })
}

fn display_ref(reference: &str) -> &str {
    reference
        .strip_prefix("refs/heads/")
        .or_else(|| reference.strip_prefix("refs/remotes/"))
        .unwrap_or(reference)
}

pub(super) fn verify_sequence(
    repository: &Path,
    shas: &[String],
    precondition: &CommitSequencePrecondition,
    mainline: Option<usize>,
) -> Result<Vec<String>, IntegrationError> {
    if shas.is_empty() {
        return Err(IntegrationError::Diagnostic(Diagnostic::new(
            "integration.validateSequence",
            "No commits selected",
        )));
    }
    let (_, repo) = sequence_target(repository, precondition)?;
    let mut selected = Vec::with_capacity(shas.len());
    for sha in shas {
        let id = history::resolve_commit(&repo, sha).map_err(|error| {
            IntegrationError::Stale(sha.clone()).with_diagnostic(history_diagnostic(error))
        })?;
        let parent_count = repo
            .find_commit(id)
            .map_err(|error| {
                IntegrationError::Stale(sha.clone())
                    .with_diagnostic(Diagnostic::cause("integration.findCommit", &error))
            })?
            .decode()
            .map_err(|error| {
                IntegrationError::Diagnostic(Diagnostic::cause("integration.decodeCommit", &error))
            })?
            .parents()
            .count();
        if parent_count > 1 {
            let Some(parent) = mainline.filter(|_| shas.len() == 1) else {
                return Err(IntegrationError::MainlineRequired(sha.clone()));
            };
            if parent == 0 || parent > parent_count {
                return Err(IntegrationError::MainlineInvalid {
                    sha: sha.clone(),
                    parent,
                    count: parent_count,
                });
            }
        } else if let Some(parent) = mainline {
            return Err(IntegrationError::MainlineInvalid {
                sha: sha.clone(),
                parent,
                count: parent_count,
            });
        }
        selected.push(id.to_string());
    }
    Ok(selected)
}

pub(super) fn sequence_target(
    repository: &Path,
    precondition: &CommitSequencePrecondition,
) -> Result<(Repository, gix::Repository), IntegrationError> {
    let current = repository::discover(repository).map_err(IntegrationError::Diagnostic)?;
    if let Some((kind, operation_source, operation_target)) = operation_parts(current.operation()) {
        return Err(IntegrationError::InProgress {
            kind,
            source: operation_source,
            target: operation_target,
        });
    }
    if current.head != precondition.target_ref {
        return Err(IntegrationError::Stale(precondition.target_ref.clone()));
    }
    let repo = gix::open(repository).map_err(|error| {
        IntegrationError::Diagnostic(Diagnostic::cause("integration.open", &error))
    })?;
    let target_oid = history::resolve_commit(&repo, &precondition.target_ref).map_err(|error| {
        IntegrationError::Stale(precondition.target_ref.clone())
            .with_diagnostic(history_diagnostic(error))
    })?;
    if target_oid.to_string() != precondition.target_oid {
        return Err(IntegrationError::Stale(precondition.target_ref.clone()));
    }
    Ok((current, repo))
}

fn history_diagnostic(error: history::ReadHistoryError) -> Diagnostic {
    match error {
        history::ReadHistoryError::Diagnostic(diagnostic)
        | history::ReadHistoryError::WithDiagnostic(_, diagnostic) => diagnostic,
        error => Diagnostic::new("integration.resolvePrecondition", format!("{error:?}")),
    }
}

fn operation_parts(operation: &RepoOperation) -> Option<(String, String, String)> {
    match operation {
        RepoOperation::Merge { source, target, .. } => {
            Some(("merge".to_owned(), source.clone(), target.clone()))
        }
        RepoOperation::Rebase { source, target, .. } => {
            Some(("rebase".to_owned(), source.clone(), target.clone()))
        }
        RepoOperation::CherryPick { source, target, .. } => {
            Some(("cherryPick".to_owned(), source.clone(), target.clone()))
        }
        RepoOperation::Revert { source, target, .. } => {
            Some(("revert".to_owned(), source.clone(), target.clone()))
        }
        RepoOperation::Bisect => Some(("bisect".to_owned(), "HEAD".to_owned(), "HEAD".to_owned())),
        RepoOperation::None => None,
    }
}

fn conflict_count(repository: &Path) -> Result<usize, IntegrationError> {
    status::read(repository)
        .map(|status| status.conflicted_count())
        .map_err(|error| {
            IntegrationError::Diagnostic(match error {
                status::ReadStatusError::Diagnostic(diagnostic) => diagnostic,
                error => Diagnostic::new("integration.conflictStatus", format!("{error:?}")),
            })
        })
}

fn rediscover(repository: &Path) -> Result<Repository, IntegrationError> {
    repository::discover(repository).map_err(IntegrationError::Diagnostic)
}

fn read_short(repository: &Path, revision: &str) -> Option<String> {
    let output = command(repository, &["rev-parse", "--verify", revision]).ok()?;
    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .trim()
            .chars()
            .take(8)
            .collect()
    })
}

fn command(repository: &Path, args: &[&str]) -> Result<Output, IntegrationError> {
    crate::process::command("git")
        .args(args)
        .current_dir(repository)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .env("GIT_SEQUENCE_EDITOR", "true")
        .env("LC_ALL", "C")
        .output()
        .map_err(|error| {
            IntegrationError::Diagnostic(Diagnostic::command_io("integration.spawn", args, &error))
        })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    use tempfile::TempDir;

    use super::*;

    fn git(repository: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(repository)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "GitThul Tests")
            .env("GIT_AUTHOR_EMAIL", "tests@gitthul.invalid")
            .env("GIT_COMMITTER_NAME", "GitThul Tests")
            .env("GIT_COMMITTER_EMAIL", "tests@gitthul.invalid")
            .output()
            .expect("Git CLI disponible");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn commit(repository: &Path, file: &str, contents: &str) -> String {
        fs::write(repository.join(file), contents).unwrap();
        git(repository, &["add", file]);
        git(repository, &["commit", "-m", contents.trim()]);
        git(repository, &["rev-parse", "HEAD"])
    }

    fn repository() -> TempDir {
        let temporary = TempDir::new().unwrap();
        git(temporary.path(), &["init", "-b", "main"]);
        git(temporary.path(), &["config", "user.name", "GitThul Tests"]);
        git(
            temporary.path(),
            &["config", "user.email", "tests@gitthul.invalid"],
        );
        commit(temporary.path(), "base.txt", "base\n");
        temporary
    }

    fn precondition(repository: &Path, source: &str, target: &str) -> IntegrationPrecondition {
        IntegrationPrecondition {
            source_ref: source.to_owned(),
            target_ref: target.to_owned(),
            source_oid: git(repository, &["rev-parse", source]),
            target_oid: git(repository, &["rev-parse", target]),
        }
    }

    fn sequence_precondition(repository: &Path, target: &str) -> CommitSequencePrecondition {
        CommitSequencePrecondition {
            target_ref: target.to_owned(),
            target_oid: git(repository, &["rev-parse", target]),
        }
    }

    #[test]
    fn merge_checkout_switches_and_merges_with_one_undo_step_preserving_wip() {
        use super::super::{merge_with_checkpoint, undo::UndoStacks};

        let temporary = repository();
        let path = temporary.path();
        let old_head = git(path, &["rev-parse", "HEAD"]);
        git(path, &["branch", "target"]);
        git(path, &["switch", "-qc", "source"]);
        let incoming = commit(path, "incoming.txt", "incoming\n");
        git(path, &["switch", "-q", "main"]);
        fs::write(path.join("base.txt"), "staged change\n").unwrap();
        git(path, &["add", "base.txt"]);
        fs::write(path.join("base.txt"), "unstaged change\n").unwrap();
        let status = git(path, &["status", "--porcelain=v2"]);
        let source = "refs/heads/source";
        let target = "refs/heads/target";
        let expected = precondition(path, source, target);
        let options = MergeOptions {
            checkout_target: true,
            ..Default::default()
        };
        let undo = UndoStacks::default();

        let merged =
            merge_with_checkpoint("repo", path, &undo, source, &options, &expected).unwrap();
        assert_eq!(merged.head, "target");
        assert_eq!(git(path, &["rev-parse", "HEAD"]), incoming);
        assert_eq!(git(path, &["rev-parse", "main"]), old_head);
        assert_eq!(git(path, &["show", ":base.txt"]), "staged change");
        assert_eq!(
            fs::read_to_string(path.join("base.txt")).unwrap(),
            "unstaged change\n"
        );
        assert!(git(path, &["stash", "list"]).is_empty());
        assert_eq!(
            serde_json::to_value(undo.read("repo")).unwrap()["undo"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        undo.undo("repo", path).unwrap();
        assert_eq!(git(path, &["symbolic-ref", "HEAD"]), "refs/heads/main");
        assert_eq!(git(path, &["rev-parse", target]), old_head);
        assert_eq!(git(path, &["status", "--porcelain=v2"]), status);
        assert!(!path.join("incoming.txt").exists());
        undo.redo("repo", path).unwrap();
        assert_eq!(git(path, &["symbolic-ref", "HEAD"]), target);
        assert_eq!(git(path, &["rev-parse", target]), incoming);
    }

    #[test]
    fn merge_checkout_leaves_native_merge_conflict_on_selected_branch() {
        use super::super::{merge_with_checkpoint, undo::UndoStacks};

        let temporary = repository();
        let path = temporary.path();
        git(path, &["branch", "target"]);
        git(path, &["switch", "-qc", "source"]);
        let source_oid = commit(path, "base.txt", "source edit\n");
        git(path, &["switch", "-q", "target"]);
        let target_oid = commit(path, "base.txt", "target edit\n");
        git(path, &["switch", "-q", "main"]);
        let source = "refs/heads/source";
        let target = "refs/heads/target";
        let expected = precondition(path, source, target);
        let options = MergeOptions {
            checkout_target: true,
            ..Default::default()
        };
        let undo = UndoStacks::default();

        let error =
            merge_with_checkpoint("repo", path, &undo, source, &options, &expected).unwrap_err();
        assert_eq!(error.code, "merge.conflict");
        assert_eq!(
            error.params,
            serde_json::json!({ "source": "source", "target": "target", "count": 1 })
        );
        assert!(matches!(
            rediscover(path).unwrap().operation(),
            RepoOperation::Merge { .. }
        ));
        assert_eq!(git(path, &["symbolic-ref", "HEAD"]), target);
        assert_eq!(git(path, &["rev-parse", "HEAD"]), target_oid);
        assert_eq!(git(path, &["rev-parse", "MERGE_HEAD"]), source_oid);
        undo.undo("repo", path).unwrap();
        assert_eq!(git(path, &["symbolic-ref", "HEAD"]), "refs/heads/main");
        assert!(git(path, &["status", "--porcelain"]).is_empty());
    }

    #[test]
    fn merge_checkout_refuses_stale_refs_and_a_target_occupied_in_another_worktree() {
        use super::super::{merge_with_checkpoint, undo::UndoStacks};

        let temporary = repository();
        let path = temporary.path();
        git(path, &["branch", "target"]);
        git(path, &["switch", "-qc", "source"]);
        commit(path, "incoming.txt", "incoming\n");
        git(path, &["switch", "-q", "main"]);
        let source = "refs/heads/source";
        let target = "refs/heads/target";
        let options = MergeOptions {
            checkout_target: true,
            ..Default::default()
        };
        let undo = UndoStacks::default();
        let expected = precondition(path, source, target);
        git(path, &["branch", "-f", "target", "source"]);

        let stale =
            merge_with_checkpoint("repo", path, &undo, source, &options, &expected).unwrap_err();
        assert_eq!(stale.code, "ref.stale");
        assert_eq!(git(path, &["symbolic-ref", "HEAD"]), "refs/heads/main");

        let worktrees = tempfile::tempdir().unwrap();
        let linked = worktrees.path().join("linked");
        git(
            path,
            &["worktree", "add", "-q", linked.to_str().unwrap(), "target"],
        );
        let expected = precondition(path, source, target);
        let occupied =
            merge_with_checkpoint("repo", path, &undo, source, &options, &expected).unwrap_err();
        assert_eq!(occupied.code, "worktree.branchInUse");
        assert_eq!(occupied.params["branch"], "target");
        assert_eq!(git(path, &["symbolic-ref", "HEAD"]), "refs/heads/main");
        assert_eq!(git(&linked, &["symbolic-ref", "HEAD"]), target);
    }

    #[test]
    fn merge_checkout_stops_if_restoring_wip_conflicts_before_the_merge() {
        use super::super::{merge_with_checkpoint, undo::UndoStacks};

        let temporary = repository();
        let path = temporary.path();
        git(path, &["branch", "target"]);
        git(path, &["switch", "-qc", "source"]);
        commit(path, "source.txt", "source file\n");
        git(path, &["switch", "-q", "target"]);
        let target_oid = commit(path, "base.txt", "target edit\n");
        git(path, &["switch", "-q", "main"]);
        fs::write(path.join("base.txt"), "local work\n").unwrap();
        let source = "refs/heads/source";
        let target = "refs/heads/target";
        let expected = precondition(path, source, target);
        let options = MergeOptions {
            checkout_target: true,
            ..Default::default()
        };
        let undo = UndoStacks::default();

        let error =
            merge_with_checkpoint("repo", path, &undo, source, &options, &expected).unwrap_err();
        assert_eq!(error.code, "checkout.restoreFailed");
        assert_eq!(git(path, &["symbolic-ref", "HEAD"]), target);
        assert_eq!(git(path, &["rev-parse", "HEAD"]), target_oid);
        assert!(!path.join("source.txt").exists());
        assert!(matches!(
            rediscover(path).unwrap().operation(),
            RepoOperation::None
        ));
        assert_eq!(
            stash::recovery_kind(path),
            Some(stash::StashRecoveryKind::AutoStash)
        );
        assert_eq!(git(path, &["show", "refs/stash:base.txt"]), "local work");
        undo.undo("repo", path).unwrap();
        assert_eq!(git(path, &["symbolic-ref", "HEAD"]), "refs/heads/main");
        assert_eq!(
            fs::read_to_string(path.join("base.txt")).unwrap(),
            "local work\n"
        );
        assert!(git(path, &["stash", "list"]).is_empty());
    }

    #[test]
    fn merge_current_branch_uses_the_full_source_when_names_are_ambiguous() {
        let temporary = repository();
        let path = temporary.path();
        git(path, &["switch", "-qc", "source"]);
        let remote = commit(path, "remote.txt", "selected remote\n");
        git(path, &["update-ref", "refs/remotes/origin/topic", &remote]);
        git(path, &["switch", "-q", "main"]);
        git(path, &["switch", "-qc", "origin/topic"]);
        commit(path, "local.txt", "other local branch\n");
        git(path, &["switch", "-q", "main"]);
        let source = "refs/remotes/origin/topic";
        let expected = precondition(path, source, "refs/heads/main");

        merge(path, source, &MergeOptions::default(), &expected).unwrap();
        assert_eq!(git(path, &["rev-parse", "HEAD"]), remote);
        assert!(path.join("remote.txt").is_file());
        assert!(!path.join("local.txt").exists());
    }

    fn merged_repository() -> (TempDir, String, String) {
        let temporary = repository();
        let path = temporary.path();
        let base = git(path, &["rev-parse", "HEAD"]);
        git(path, &["checkout", "-b", "side"]);
        commit(path, "side.txt", "side\n");
        git(path, &["checkout", "main"]);
        commit(path, "main.txt", "main\n");
        git(path, &["merge", "--no-edit", "side"]);
        let merged = git(path, &["rev-parse", "HEAD"]);
        (temporary, base, merged)
    }

    #[test]
    fn merge_hace_avance_rapido_o_commit_de_dos_padres() {
        let temporary = repository();
        let path = temporary.path();
        git(path, &["checkout", "-b", "feature"]);
        let feature = commit(path, "feature.txt", "feature\n");
        git(path, &["checkout", "main"]);
        let first = precondition(path, "feature", "main");
        merge(path, "feature", &MergeOptions::default(), &first).unwrap();
        assert_eq!(git(path, &["rev-parse", "HEAD"]), feature);

        git(path, &["checkout", "-b", "other"]);
        commit(path, "other.txt", "other\n");
        git(path, &["checkout", "main"]);
        commit(path, "main.txt", "main\n");
        let second = precondition(path, "other", "main");
        merge(path, "other", &MergeOptions::default(), &second).unwrap();
        assert_eq!(
            git(path, &["rev-list", "--parents", "-n", "1", "HEAD"])
                .split_whitespace()
                .count(),
            3
        );
    }

    #[test]
    fn rebase_reescribe_la_rama_activa_sobre_el_origen() {
        let temporary = repository();
        let path = temporary.path();
        git(path, &["checkout", "-b", "feature"]);
        let feature = commit(path, "feature.txt", "feature\n");
        git(path, &["checkout", "main"]);
        commit(path, "main.txt", "main\n");
        let expected = precondition(path, "feature", "main");

        rebase(path, "feature", &expected).unwrap();

        assert_eq!(git(path, &["merge-base", "HEAD", "feature"]), feature);
        assert_eq!(git(path, &["rev-parse", "--abbrev-ref", "HEAD"]), "main");
    }

    #[test]
    fn autostash_conflictivo_permite_abortar_o_terminar_sin_revertir_la_integracion() {
        for kind in ["merge", "rebase"] {
            for abort in [true, false] {
                let temporary = repository();
                let path = temporary.path();
                git(path, &["config", "core.autocrlf", "false"]);
                fs::write(path.join("base.txt"), "older stash\n").unwrap();
                git(path, &["stash", "push", "-m", "previous stash"]);
                let previous = git(path, &["rev-parse", "refs/stash"]);
                git(path, &["switch", "-c", "feature"]);
                let incoming = commit(path, "base.txt", "incoming\n");
                git(path, &["switch", "main"]);
                commit(path, "local.txt", "local commit\n");
                let original_head = git(path, &["rev-parse", "HEAD"]);
                fs::write(path.join("base.txt"), "staged work\n").unwrap();
                git(path, &["add", "base.txt"]);
                fs::write(path.join("base.txt"), "unstaged work\n").unwrap();
                fs::write(path.join("untracked.txt"), "keep me\n").unwrap();
                git(path, &["config", &format!("{kind}.autostash"), "true"]);
                let expected = precondition(path, "feature", "main");

                let error = if kind == "merge" {
                    merge(path, "feature", &MergeOptions::default(), &expected)
                } else {
                    rebase(path, "feature", &expected)
                }
                .unwrap_err();

                let IntegrationError::Stash(stash::StashError::AutoConflict {
                    count: 1,
                    diagnostic,
                }) = error
                else {
                    panic!("expected auto-stash conflict: {error:?}");
                };
                let captured_diagnostic = serde_json::to_value(&diagnostic).unwrap();
                let evidence = serde_json::to_value(super::super::map_integration_error(
                    IntegrationError::Stash(stash::StashError::AutoConflict {
                        count: 1,
                        diagnostic,
                    }),
                ))
                .unwrap();
                assert_eq!(evidence["code"], "stash.autoConflict");
                assert_eq!(evidence["params"]["count"], 1);
                assert_eq!(evidence["diagnostic"], captured_diagnostic);
                assert_eq!(evidence["diagnostic"]["kind"], "gitCommand");
                assert_eq!(evidence["diagnostic"]["stage"], "integration.execute");
                assert_eq!(evidence["diagnostic"]["command"]["program"], "git");
                assert_eq!(
                    evidence["diagnostic"]["command"]["args"],
                    if kind == "merge" {
                        serde_json::json!(["merge", "--no-edit", expected.source_oid])
                    } else {
                        serde_json::json!(["rebase", expected.source_oid])
                    }
                );
                assert_eq!(evidence["diagnostic"]["exitCode"], 0);
                // Git's explanation changed in 2.55; keep its evidence without
                // requiring one version's human-facing advice.
                assert!(evidence["diagnostic"]["stderr"]
                    .as_str()
                    .unwrap()
                    .contains("conflicts"));
                let unmerged = git(path, &["ls-files", "-u"]);
                assert_eq!(unmerged.lines().count(), 3);
                assert!(unmerged.lines().all(|line| line.ends_with("\tbase.txt")));
                assert!(matches!(
                    repository::discover(path).unwrap().operation(),
                    RepoOperation::None
                ));
                assert_eq!(
                    stash::recovery_kind(path),
                    Some(stash::StashRecoveryKind::AutoStash)
                );
                let integrated_head = git(path, &["rev-parse", "HEAD"]);
                assert_ne!(integrated_head, original_head);
                assert_eq!(git(path, &["merge-base", "HEAD", "feature"]), incoming);
                let auto = git(path, &["rev-parse", "refs/stash"]);
                assert_ne!(auto, previous);
                assert_eq!(git(path, &["show", "stash@{0}:base.txt"]), "unstaged work");
                assert_eq!(git(path, &["show", "stash@{0}^2:base.txt"]), "staged work");
                assert_eq!(git(path, &["rev-parse", "stash@{1}"]), previous);

                if abort {
                    stash::abort_recovery(path).unwrap();
                    assert_eq!(git(path, &["rev-parse", "refs/stash"]), auto);
                    assert_eq!(
                        fs::read_to_string(path.join("base.txt")).unwrap(),
                        "incoming\n"
                    );
                } else {
                    fs::write(path.join("base.txt"), "resolved work\n").unwrap();
                    git(path, &["add", "base.txt"]);
                    stash::finish_recovery(path).unwrap();
                    assert_eq!(git(path, &["rev-parse", "refs/stash"]), previous);
                    assert_eq!(
                        fs::read_to_string(path.join("base.txt")).unwrap(),
                        "resolved work\n"
                    );
                }
                assert_eq!(git(path, &["rev-parse", "HEAD"]), integrated_head);
                assert!(git(path, &["ls-files", "-u"]).is_empty());
                assert_eq!(
                    fs::read_to_string(path.join("untracked.txt")).unwrap(),
                    "keep me\n"
                );
                assert_eq!(stash::recovery_kind(path), None);
            }
        }
    }

    #[test]
    fn autostash_compatible_no_adopta_un_stash_anterior_ni_crea_recuperacion() {
        for kind in ["merge", "rebase"] {
            let temporary = repository();
            let path = temporary.path();
            commit(path, "work.txt", "base work\n");
            fs::write(path.join("work.txt"), "previous work\n").unwrap();
            git(path, &["stash", "push", "-m", "autostash"]);
            let previous = git(path, &["rev-parse", "refs/stash"]);
            git(path, &["switch", "-c", "feature"]);
            commit(path, "incoming.txt", "incoming\n");
            git(path, &["switch", "main"]);
            commit(path, "local.txt", "local\n");
            fs::write(path.join("work.txt"), "compatible WIP\n").unwrap();
            git(path, &["config", &format!("{kind}.autostash"), "true"]);
            let expected = precondition(path, "feature", "main");

            if kind == "merge" {
                merge(path, "feature", &MergeOptions::default(), &expected)
            } else {
                rebase(path, "feature", &expected)
            }
            .unwrap();

            assert_eq!(git(path, &["rev-parse", "refs/stash"]), previous);
            assert_eq!(stash::recovery_kind(path), None);
            assert_eq!(
                fs::read_to_string(path.join("work.txt")).unwrap(),
                "compatible WIP\n"
            );
            assert!(git(path, &["ls-files", "-u"]).is_empty());
        }
    }

    #[test]
    fn conserva_conflictos_reales_para_resolver() {
        for kind in ["merge", "rebase"] {
            let temporary = repository();
            let path = temporary.path();
            fs::write(path.join("base.txt"), "feature\n").unwrap();
            git(path, &["checkout", "-b", "feature"]);
            fs::write(path.join("base.txt"), "feature\n").unwrap();
            git(path, &["add", "base.txt"]);
            git(path, &["commit", "-m", "feature"]);
            git(path, &["checkout", "main"]);
            fs::write(path.join("base.txt"), "main\n").unwrap();
            git(path, &["add", "base.txt"]);
            git(path, &["commit", "-m", "main"]);
            let expected = precondition(path, "feature", "main");

            let result = if kind == "merge" {
                merge(path, "feature", &MergeOptions::default(), &expected)
            } else {
                rebase(path, "feature", &expected)
            };
            assert!(matches!(
                result.as_ref().err().map(IntegrationError::classification),
                Some(IntegrationError::MergeConflict { count: 1, .. })
                    | Some(IntegrationError::RebaseConflict { count: 1, .. })
            ));
            assert_eq!(conflict_count(path).unwrap(), 1);
            assert_eq!(stash::recovery_kind(path), None);
            let current = repository::discover(path).unwrap();
            assert!(matches!(
                (kind, current.operation()),
                ("merge", RepoOperation::Merge { .. }) | ("rebase", RepoOperation::Rebase { .. })
            ));
        }
    }

    #[test]
    fn rechaza_la_vista_previa_si_alguna_punta_cambio() {
        let temporary = repository();
        let path = temporary.path();
        git(path, &["branch", "feature"]);
        let expected = precondition(path, "feature", "main");
        git(path, &["checkout", "feature"]);
        commit(path, "feature.txt", "nuevo\n");
        git(path, &["checkout", "main"]);
        let before = git(path, &["rev-parse", "HEAD"]);

        assert!(matches!(
            merge(path, "feature", &MergeOptions::default(), &expected).map_err(IntegrationError::into_classification),
            Err(IntegrationError::Stale(reference)) if reference == "feature"
        ));
        assert_eq!(git(path, &["rev-parse", "HEAD"]), before);
    }

    #[test]
    fn cherry_pick_y_revert_respetan_el_orden_recibido() {
        let picked = repository();
        let path = picked.path();
        git(path, &["checkout", "-b", "source"]);
        let first = commit(path, "first.txt", "primero\n");
        let second = commit(path, "second.txt", "segundo\n");
        git(path, &["checkout", "main"]);
        let expected = sequence_precondition(path, "main");

        cherry_pick(path, &[first, second], &expected, None, false).unwrap();

        assert_eq!(git(path, &["log", "-2", "--format=%s"]), "segundo\nprimero");

        let reverted = repository();
        let path = reverted.path();
        let first = commit(path, "first.txt", "primero\n");
        let second = commit(path, "second.txt", "segundo\n");
        let expected = sequence_precondition(path, "main");

        revert(path, &[second, first], &expected, None).unwrap();

        assert!(!path.join("first.txt").exists());
        assert!(!path.join("second.txt").exists());
        assert_eq!(
            git(path, &["log", "-2", "--format=%s"]),
            "Revert \"primero\"\nRevert \"segundo\""
        );
    }

    #[test]
    fn cherry_pick_no_commit_accumulates_in_order_in_the_index() {
        let temporary = repository();
        let path = temporary.path();
        git(path, &["switch", "-qc", "source"]);
        let first = commit(path, "selected.txt", "first\n");
        let second = commit(path, "selected.txt", "second\n");
        git(path, &["switch", "main"]);
        let expected = sequence_precondition(path, "main");
        fs::write(path.join("base.txt"), "already staged\n").unwrap();
        git(path, &["add", "base.txt"]);
        fs::write(path.join("base.txt"), "separate unstaged edit\n").unwrap();

        let result = cherry_pick(path, &[first, second.clone()], &expected, None, true).unwrap();
        assert!(matches!(result.operation(), RepoOperation::None));
        assert_eq!(git(path, &["rev-parse", "HEAD"]), expected.target_oid);
        assert_eq!(git(path, &["show", ":selected.txt"]), "second");
        assert_eq!(git(path, &["show", ":base.txt"]), "already staged");
        assert_eq!(
            fs::read_to_string(path.join("base.txt")).unwrap(),
            "separate unstaged edit\n"
        );
        // Reapplying the already staged change is a no-op.
        let index = git(path, &["write-tree"]);
        cherry_pick(path, &[second], &expected, None, true).unwrap();
        assert_eq!(git(path, &["write-tree"]), index);
        assert_eq!(git(path, &["rev-parse", "HEAD"]), expected.target_oid);
        assert!(git(path, &["for-each-ref", "refs/worktree/gitthul/"]).is_empty());
    }

    #[cfg(not(windows))]
    #[test]
    fn cherry_pick_no_commit_skips_an_empty_and_already_applied_selection() {
        use super::super::{cherry_pick_with_checkpoint, undo, undo_checkpoint::Checkpoint};

        let temporary = repository();
        let path = temporary.path();
        git(path, &["config", "core.ignorecase", "false"]);
        git(path, &["switch", "-qc", "source"]);
        git(path, &["commit", "--allow-empty", "-qm", "empty"]);
        let empty = git(path, &["rev-parse", "HEAD"]);
        let applied = commit(path, "base.txt", "incoming\n");
        git(path, &["switch", "main"]);
        commit(path, "unrelated.txt", "other branch content\n");
        fs::write(path.join("base.txt"), "incoming\n").unwrap();
        git(path, &["add", "base.txt"]);
        fs::write(path.join("base.txt"), "unstaged edit on the same path\n").unwrap();

        let expected = sequence_precondition(path, "main");
        let shas = [empty, applied];
        assert!(Checkpoint::prepare_cherry_pick(path, &shas, None, true)
            .unwrap()
            .is_none());
        let undo = undo::UndoStacks::default();
        let index = git(path, &["ls-files", "--stage", "-z"]);
        let result =
            cherry_pick_with_checkpoint("repo", path, &undo, &shas, &expected, None, true).unwrap();
        assert!(matches!(result.operation(), RepoOperation::None));
        assert_eq!(
            serde_json::to_value(undo.read("repo")).unwrap()["undo"],
            serde_json::json!([])
        );
        assert_eq!(git(path, &["ls-files", "--stage", "-z"]), index);
        assert_eq!(git(path, &["rev-parse", "HEAD"]), expected.target_oid);
        assert_eq!(
            fs::read_to_string(path.join("base.txt")).unwrap(),
            "unstaged edit on the same path\n"
        );
    }

    #[test]
    fn cherry_pick_no_commit_keeps_the_sequence_when_individual_picks_have_changes() {
        use super::super::undo_checkpoint::Checkpoint;

        let temporary = repository();
        let path = temporary.path();
        git(path, &["config", "core.ignorecase", "false"]);
        git(path, &["switch", "-qc", "source"]);
        let first = commit(path, "base.txt", "first applied version\n");
        let reverts_first = commit(path, "base.txt", "base\n");
        git(path, &["switch", "main"]);
        assert!(
            Checkpoint::prepare_cherry_pick(path, &[first, reverts_first], None, true)
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn cherry_pick_no_commit_continues_through_successive_conflicts_without_committing() {
        use super::super::operation::{continue_operation, OperationError};

        let temporary = repository();
        let path = temporary.path();
        commit(path, "other.txt", "other base\n");
        git(path, &["switch", "-qc", "source"]);
        let prefix = commit(path, "prefix.txt", "first clean pick\n");
        let first = commit(path, "base.txt", "first incoming conflict\n");
        let second = commit(path, "other.txt", "second incoming conflict\n");
        let last = commit(path, "last.txt", "last clean pick\n");
        git(path, &["switch", "main"]);
        commit(path, "base.txt", "first local conflict\n");
        commit(path, "other.txt", "second local conflict\n");
        let expected = sequence_precondition(path, "main");

        let error = cherry_pick(
            path,
            &[prefix, first.clone(), second.clone(), last],
            &expected,
            None,
            true,
        )
        .unwrap_err()
        .into_classification();
        assert!(
            matches!(error, IntegrationError::CherryPickConflict { sha, count: 1, .. } if first.starts_with(&sha))
        );
        assert!(matches!(
            continue_operation(path),
            Err(OperationError::StillConflicted(1))
        ));
        let state = serde_json::to_value(rediscover(path).unwrap().operation()).unwrap();
        assert_eq!(state["kind"], "cherryPick");
        assert_eq!(state["noCommit"], true);
        assert_eq!(state["pendingCommitCount"], 2);
        assert_eq!(git(path, &["show", ":prefix.txt"]), "first clean pick");

        fs::write(path.join("base.txt"), "first resolution\n").unwrap();
        git(path, &["add", "base.txt"]);
        assert!(matches!(
            continue_operation(path),
            Err(OperationError::CherryPickConflict { ref sha, count: 1, .. }) if second.starts_with(sha)
        ));
        let state = serde_json::to_value(rediscover(path).unwrap().operation()).unwrap();
        assert_eq!(state["pendingCommitCount"], 1);
        assert_eq!(git(path, &["rev-parse", "HEAD"]), expected.target_oid);
        fs::write(path.join("other.txt"), "second resolution\n").unwrap();
        git(path, &["add", "other.txt"]);
        assert!(matches!(
            continue_operation(path).unwrap().operation(),
            RepoOperation::None
        ));
        assert_eq!(git(path, &["rev-parse", "HEAD"]), expected.target_oid);
        assert_eq!(git(path, &["show", ":base.txt"]), "first resolution");
        assert_eq!(git(path, &["show", ":other.txt"]), "second resolution");
        assert_eq!(git(path, &["show", ":last.txt"]), "last clean pick");
    }

    #[test]
    fn cherry_pick_no_commit_retries_a_blocked_pending_commit_after_a_partial_resume() {
        use super::super::operation::{abort_operation, continue_operation, OperationError};

        let temporary = repository();
        let path = temporary.path();
        commit(path, "blocked.txt", "base blocked\n");
        git(path, &["switch", "-qc", "source"]);
        let conflicted = commit(path, "base.txt", "incoming conflict\n");
        let prefix = commit(path, "prefix.txt", "clean before the blocked pick\n");
        let blocked = commit(path, "blocked.txt", "incoming blocked\n");
        git(path, &["switch", "main"]);
        commit(path, "base.txt", "existing conflict\n");
        let expected = sequence_precondition(path, "main");
        assert!(cherry_pick(
            path,
            &[conflicted, prefix, blocked.clone()],
            &expected,
            None,
            true
        )
        .is_err());
        fs::write(path.join("base.txt"), "resolved content\n").unwrap();
        git(path, &["add", "base.txt"]);
        fs::write(path.join("blocked.txt"), "unstaged blocker\n").unwrap();

        assert!(matches!(
            continue_operation(path),
            Err(OperationError::Diagnostic(_))
        ));
        assert_eq!(
            git(path, &["show", ":prefix.txt"]),
            "clean before the blocked pick"
        );
        assert!(matches!(
            rediscover(path).unwrap().operation(),
            RepoOperation::CherryPick { sha: Some(sha), no_commit: true, pending_commit_count: Some(1), .. } if blocked.starts_with(sha)
        ));
        assert_eq!(
            fs::read_to_string(path.join("blocked.txt")).unwrap(),
            "unstaged blocker\n"
        );
        fs::write(path.join("prefix.txt"), "edit after the pause\n").unwrap();
        assert!(matches!(
            abort_operation(path),
            Err(OperationError::Diagnostic(_))
        ));
        assert_eq!(
            fs::read_to_string(path.join("prefix.txt")).unwrap(),
            "edit after the pause\n"
        );
        git(path, &["restore", "--worktree", "--", "prefix.txt"]);
        git(path, &["restore", "--worktree", "--", "blocked.txt"]);
        assert!(matches!(
            continue_operation(path).unwrap().operation(),
            RepoOperation::None
        ));
        assert_eq!(git(path, &["show", ":blocked.txt"]), "incoming blocked");
        assert_eq!(git(path, &["show", ":base.txt"]), "resolved content");
        assert_eq!(git(path, &["rev-parse", "HEAD"]), expected.target_oid);
    }

    #[test]
    fn cherry_pick_no_commit_aborts_a_singleton_preserving_older_and_unrelated_work() {
        use super::super::operation::abort_operation;

        let temporary = repository();
        let path = temporary.path();
        commit(path, "wip.txt", "original separate file\n");
        git(path, &["switch", "-qc", "source"]);
        let picked = commit(path, "base.txt", "incoming conflict\n");
        git(path, &["switch", "main"]);
        commit(path, "base.txt", "already committed\n");
        let expected = sequence_precondition(path, "main");
        fs::write(path.join("base.txt"), "staged on the same path\n").unwrap();
        fs::write(path.join("wip.txt"), "pre-existing stage\n").unwrap();
        git(path, &["add", "base.txt", "wip.txt"]);
        fs::write(path.join("wip.txt"), "pre-existing unstaged\n").unwrap();

        let error = cherry_pick(path, &[picked.clone()], &expected, None, true)
            .unwrap_err()
            .into_classification();
        assert!(
            matches!(error, IntegrationError::CherryPickConflict { sha, count: 1, .. } if picked.starts_with(&sha))
        );
        fs::write(path.join("unrelated.txt"), "staged during resolution\n").unwrap();
        git(path, &["add", "unrelated.txt"]);

        assert!(matches!(
            abort_operation(path).unwrap().operation(),
            RepoOperation::None
        ));
        assert_eq!(git(path, &["rev-parse", "HEAD"]), expected.target_oid);
        assert_eq!(git(path, &["show", ":base.txt"]), "staged on the same path");
        assert_eq!(git(path, &["show", ":wip.txt"]), "pre-existing stage");
        assert_eq!(
            fs::read_to_string(path.join("wip.txt")).unwrap(),
            "pre-existing unstaged\n"
        );
        assert_eq!(
            git(path, &["show", ":unrelated.txt"]),
            "staged during resolution"
        );
        assert!(git(path, &["ls-files", "-u"]).is_empty());
    }

    #[test]
    fn cherry_pick_no_commit_abort_removes_unmerged_file_directory_aliases() {
        use super::super::operation::abort_operation;

        for incoming_directory in [false, true] {
            let temporary = repository();
            let path = temporary.path();
            git(path, &["switch", "-qc", "source"]);
            if incoming_directory {
                git(path, &["rm", "--", "base.txt"]);
                fs::create_dir(path.join("base.txt")).unwrap();
                fs::write(path.join("base.txt/incoming"), "incoming directory\n").unwrap();
                git(path, &["add", "--", "base.txt/incoming"]);
            } else {
                fs::write(path.join("base.txt"), "incoming file\n").unwrap();
                git(path, &["add", "--", "base.txt"]);
            }
            git(path, &["commit", "-qm", "incoming"]);
            let picked = git(path, &["rev-parse", "HEAD"]);
            git(path, &["switch", "main"]);
            if incoming_directory {
                fs::write(path.join("base.txt"), "target file\n").unwrap();
                git(path, &["add", "--", "base.txt"]);
            } else {
                git(path, &["rm", "--", "base.txt"]);
                fs::create_dir(path.join("base.txt")).unwrap();
                fs::write(path.join("base.txt/target"), "target directory\n").unwrap();
                git(path, &["add", "--", "base.txt/target"]);
            }
            git(path, &["commit", "-qm", "target"]);
            let expected = sequence_precondition(path, "main");
            fs::write(path.join("prior.txt"), "already staged\n").unwrap();
            git(path, &["add", "--", "prior.txt"]);
            fs::write(path.join("prior.txt"), "separate worktree contents\n").unwrap();
            let baseline = git(path, &["status", "--porcelain=v2", "-z"]);
            let index = git(path, &["write-tree"]);

            assert!(matches!(
                cherry_pick(path, &[picked], &expected, None, true)
                    .unwrap_err()
                    .into_classification(),
                IntegrationError::CherryPickConflict { count: 1, .. }
            ));
            assert!(git(path, &["ls-files", "--unmerged"]).contains("base.txt~"));
            let result = abort_operation(path).unwrap();
            assert!(matches!(result.operation(), RepoOperation::None));
            assert_eq!(git(path, &["write-tree"]), index);
            assert_eq!(git(path, &["status", "--porcelain=v2", "-z"]), baseline);
            assert_eq!(git(path, &["show", ":prior.txt"]), "already staged");
            assert_eq!(
                fs::read_to_string(path.join("prior.txt")).unwrap(),
                "separate worktree contents\n"
            );
            assert_eq!(git(path, &["rev-parse", "HEAD"]), expected.target_oid);
        }
    }

    #[test]
    fn cherry_pick_no_commit_linked_worktree_recovery_survives_undo_redo() {
        use super::super::{
            cherry_pick_with_checkpoint, operation_with_recovery, undo, OperationAction,
        };

        let temporary = repository();
        let main = temporary.path();
        let worktrees = tempfile::tempdir().unwrap();
        let linked = worktrees.path().join("linked");
        git(
            main,
            &["worktree", "add", "-qb", "linked", linked.to_str().unwrap()],
        );
        let picked = commit(main, "base.txt", "incoming\n");
        commit(&linked, "base.txt", "already on the branch\n");
        fs::write(linked.join("base.txt"), "pre-existing stage\n").unwrap();
        git(&linked, &["add", "base.txt"]);
        let expected = sequence_precondition(&linked, "linked");
        let undo = undo::UndoStacks::default();
        let shas = [picked];

        let error =
            cherry_pick_with_checkpoint("linked", &linked, &undo, &shas, &expected, None, true)
                .unwrap_err();
        assert_eq!(error.code, "cherryPick.conflict");
        assert!(matches!(
            rediscover(main).unwrap().operation(),
            RepoOperation::None
        ));
        assert!(git(main, &["for-each-ref", "refs/worktree/gitthul/"]).is_empty());
        assert!(!git(&linked, &["for-each-ref", "refs/worktree/gitthul/"]).is_empty());

        undo.undo("linked", &linked).unwrap();
        assert!(matches!(
            rediscover(&linked).unwrap().operation(),
            RepoOperation::None
        ));
        assert_eq!(git(&linked, &["show", ":base.txt"]), "pre-existing stage");
        git(main, &["gc", "--prune=now"]);
        undo.redo("linked", &linked).unwrap();
        let state = serde_json::to_value(rediscover(&linked).unwrap().operation()).unwrap();
        assert_eq!(state["kind"], "cherryPick");
        assert_eq!(state["noCommit"], true);
        assert_eq!(state["pendingCommitCount"], 0);
        let aborted =
            operation_with_recovery("linked", &linked, &undo, OperationAction::Abort).unwrap();
        assert!(matches!(aborted.operation(), RepoOperation::None));
        assert_eq!(git(&linked, &["show", ":base.txt"]), "pre-existing stage");
        assert_eq!(git(&linked, &["rev-parse", "HEAD"]), expected.target_oid);
        assert_eq!(git(main, &["rev-parse", "HEAD"]), shas[0]);
    }

    #[test]
    fn cherry_pick_y_revert_conservan_su_conflicto_real() {
        for kind in ["cherryPick", "revert"] {
            let temporary = repository();
            let path = temporary.path();
            let selected = if kind == "cherryPick" {
                git(path, &["checkout", "-b", "source"]);
                let selected = commit(path, "base.txt", "source\n");
                git(path, &["checkout", "main"]);
                commit(path, "base.txt", "target\n");
                selected
            } else {
                let selected = commit(path, "base.txt", "selected\n");
                commit(path, "base.txt", "later\n");
                selected
            };
            let expected = sequence_precondition(path, "main");
            let result = if kind == "cherryPick" {
                cherry_pick(path, &[selected], &expected, None, false)
            } else {
                revert(path, &[selected], &expected, None)
            };

            assert!(matches!(
                result.as_ref().err().map(IntegrationError::classification),
                Some(IntegrationError::CherryPickConflict { count: 1, .. })
                    | Some(IntegrationError::RevertConflict { count: 1, .. })
            ));
            assert_eq!(conflict_count(path).unwrap(), 1);
        }
    }

    #[test]
    fn valida_toda_la_secuencia_y_head_antes_de_escribir() {
        let temporary = repository();
        let path = temporary.path();
        git(path, &["checkout", "-b", "source"]);
        let valid = commit(path, "source.txt", "source\n");
        git(path, &["checkout", "main"]);
        let expected = sequence_precondition(path, "main");
        let before = git(path, &["rev-parse", "HEAD"]);

        assert!(matches!(
            cherry_pick(
                path,
                &[valid.clone(), "no-existe".to_owned()],
                &expected,
                None,
                false,
            ).map_err(IntegrationError::into_classification),
            Err(IntegrationError::Stale(reference)) if reference == "no-existe"
        ));
        assert_eq!(git(path, &["rev-parse", "HEAD"]), before);

        commit(path, "later.txt", "later\n");
        let changed = git(path, &["rev-parse", "HEAD"]);
        assert!(matches!(
            revert(path, &[valid], &expected, None).map_err(IntegrationError::into_classification),
            Err(IntegrationError::Stale(reference)) if reference == "main"
        ));
        assert_eq!(git(path, &["rev-parse", "HEAD"]), changed);

        git(path, &["checkout", "-b", "side"]);
        commit(path, "side.txt", "side\n");
        git(path, &["checkout", "main"]);
        commit(path, "main.txt", "main\n");
        git(path, &["merge", "--no-edit", "side"]);
        let merge_commit = git(path, &["rev-parse", "HEAD"]);
        let merge_expected = sequence_precondition(path, "main");

        assert!(matches!(
            revert(path, &[merge_commit.clone()], &merge_expected, None),
            Err(IntegrationError::MainlineRequired(sha)) if sha == merge_commit
        ));
        assert_eq!(git(path, &["rev-parse", "HEAD"]), merge_commit);
    }

    #[test]
    fn cherry_pick_de_merge_respeta_cual_padre_es_la_linea_principal() {
        for (parent, no_commit) in [(1, false), (2, false), (1, true), (2, true)] {
            let (temporary, base, merged) = merged_repository();
            let path = temporary.path();
            git(path, &["checkout", "-b", "target", &base]);
            let expected = sequence_precondition(path, "target");

            cherry_pick(path, &[merged], &expected, Some(parent), no_commit).unwrap();

            assert_eq!(path.join("side.txt").exists(), parent == 1);
            assert_eq!(path.join("main.txt").exists(), parent == 2);
            if no_commit {
                assert_eq!(git(path, &["rev-parse", "HEAD"]), expected.target_oid);
                let staged = if parent == 1 { "side.txt" } else { "main.txt" };
                assert_eq!(git(path, &["diff", "--cached", "--name-only"]), staged);
            }
        }
    }

    #[test]
    fn revert_de_merge_respeta_cual_padre_es_la_linea_principal() {
        for parent in [1, 2] {
            let (temporary, _, merged) = merged_repository();
            let path = temporary.path();
            let expected = sequence_precondition(path, "main");

            revert(path, &[merged], &expected, Some(parent)).unwrap();

            assert_eq!(path.join("side.txt").exists(), parent == 2);
            assert_eq!(path.join("main.txt").exists(), parent == 1);
        }
    }

    #[test]
    fn rechaza_mainline_ausente_o_invalida_antes_de_escribir() {
        let (temporary, _, merged) = merged_repository();
        let path = temporary.path();
        let expected = sequence_precondition(path, "main");
        let before = git(path, &["rev-parse", "HEAD"]);

        assert!(matches!(
            revert(path, &[merged.clone()], &expected, Some(3)),
            Err(IntegrationError::MainlineInvalid {
                parent: 3,
                count: 2,
                ..
            })
        ));
        assert_eq!(git(path, &["rev-parse", "HEAD"]), before);

        let ordinary = commit(path, "ordinary.txt", "ordinary\n");
        let changed = sequence_precondition(path, "main");
        assert!(matches!(
            revert(path, &[ordinary.clone()], &changed, Some(1)),
            Err(IntegrationError::MainlineInvalid {
                parent: 1,
                count: 1,
                ..
            })
        ));
        assert_eq!(git(path, &["rev-parse", "HEAD"]), ordinary);
    }
    #[test]
    fn merge_index_lock_reports_original_git_failure() {
        let temporary = repository();
        let root = temporary.path();
        git(root, &["switch", "-c", "feature"]);
        commit(root, "feature.txt", "feature\n");
        git(root, &["switch", "main"]);
        let expected = precondition(root, "feature", "main");
        fs::write(root.join(".git/index.lock"), "held").unwrap();
        let error = merge(root, "feature", &MergeOptions::default(), &expected).unwrap_err();
        let IntegrationError::Diagnostic(diagnostic) = error else {
            panic!("Unexpected classification: {error:?}");
        };
        let value = serde_json::to_value(diagnostic).unwrap();
        assert_eq!(value["stage"], "integration.execute");
        assert_eq!(value["command"]["args"][0], "merge");
        assert_eq!(value["exitCode"], 1);
        assert!(value["stderr"].as_str().unwrap().contains("index.lock"));
        assert_eq!(git(root, &["branch", "--show-current"]), "main");
    }
}
