//! Git can stop during --no-commit without setting CHERRY_PICK_HEAD, and
//! --continue rejects a resolved index that already differs from HEAD.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde::{Deserialize, Serialize};

use super::diagnostics::Diagnostic;
use super::operation::git_command;
use super::undo_checkpoint::internal_ref_command;

const BASELINE: &str = "refs/worktree/gitthul/cherry-pick-index";
pub(super) const STATE_FILE: &str = "gitthul-no-commit-pick";

#[derive(Deserialize, Serialize)]
struct PickState {
    head: String,
    baseline: String,
    pending: Vec<String>,
    advance: bool,
    running: bool,
    native: Option<String>,
    mainline: Option<usize>,
    scope: BTreeSet<Vec<u8>>,
}

pub(super) struct Conflict {
    pub sha: String,
    pub count: usize,
    pub diagnostic: Diagnostic,
}

pub(super) struct CurrentPick {
    pub sha: String,
    pub pending_commit_count: Option<usize>,
}

pub(super) fn current(repo: &gix::Repository) -> Option<CurrentPick> {
    use gix::state::InProgress::{CherryPick, CherryPickSequence};

    let git_dir = repo.git_dir();
    match read_state(git_dir) {
        Ok(state) if repo.state().is_none() || owns_native(repo, &state) => {
            // The current pick is already applied when resume should advance
            // past it. A blocked pick is still pending, even if it is last.
            let pending_commit_count =
                (!state.running).then(|| state.pending.len() - usize::from(state.advance));
            Some(CurrentPick {
                sha: state.pending.into_iter().next()?,
                pending_commit_count,
            })
        }
        Err(_)
            if git_dir.join(STATE_FILE).exists()
                && matches!(repo.state(), None | Some(CherryPick | CherryPickSequence)) =>
        {
            // Unreadable recovery data must not route Abort to Git's native
            // reset, which cannot restore the staged changes from before -n.
            Some(CurrentPick {
                sha: git_current(git_dir).unwrap_or_else(|| "HEAD".to_owned()),
                pending_commit_count: None,
            })
        }
        _ => None,
    }
}

pub(super) fn start(
    repository: &Path,
    pending: Vec<String>,
    mainline: Option<usize>,
) -> Result<Option<Conflict>, Diagnostic> {
    let git_dir = git_dir(repository)?;
    let baseline = index_tree(repository)?;
    let head = read_oid(repository, &["rev-parse", "--verify", "HEAD"])?;
    let previous = execute(repository, &["rev-parse", "--verify", "--quiet", BASELINE])?;
    let previous = match previous.status.code() {
        Some(0) => oid(&previous.stdout).ok_or_else(invalid_recovery)?,
        Some(1) => String::new(),
        _ => {
            return Err(Diagnostic::new(
                "cherryPick.baseline",
                "Could not read the current baseline",
            ))
        }
    };
    update_baseline(
        repository,
        &["update-ref", "--no-deref", BASELINE, &baseline, &previous],
    )?;
    let state = PickState {
        head,
        baseline: baseline.clone(),
        pending,
        advance: false,
        running: false,
        native: None,
        mainline,
        scope: BTreeSet::new(),
    };
    write_state(&git_dir, &state)?;
    apply(repository, &git_dir, state, &baseline, true)
}

pub(super) fn resume(repository: &Path) -> Result<Option<Conflict>, Diagnostic> {
    let (git_dir, mut state) = recovery(repository, true)?;
    if state.advance && state.pending.len() == 1 {
        quit(repository, &git_dir, &state)?;
        return Ok(None);
    }
    let index = index_tree(repository)?;
    if state.advance {
        state.pending.remove(0);
        state.advance = false;
    }
    // Preserve the exact remaining commits even if quitting or restarting
    // Git fails. A retry must not skip the next unapplied pick.
    write_state(&git_dir, &state)?;
    checked(repository, &["cherry-pick", "--quit"])?;
    state.native = None;
    apply(repository, &git_dir, state, &index, false)
}

pub(super) fn pending_commits(
    repository: &Path,
) -> Result<(Vec<String>, Option<usize>), Diagnostic> {
    let (_, mut state) = recovery(repository, true)?;
    if state.advance {
        state.pending.remove(0);
    }
    Ok((state.pending, state.mainline))
}

pub(super) fn abort_paths(repository: &Path) -> Result<BTreeSet<Vec<u8>>, Diagnostic> {
    let (_, state) = recovery(repository, true)?;
    selected_abort_paths(repository, &state)
}

pub(super) fn abort(repository: &Path) -> Result<(), Diagnostic> {
    let (git_dir, state) = recovery(repository, true)?;
    let selected = selected_abort_paths(repository, &state)?;
    if !selected.is_empty() {
        let mut input = Vec::new();
        for path in &selected {
            // Restoring a file/directory swap by its ancestor also restores
            // its selected descendants. Listing both can fail in Git.
            if !has_ancestor(&selected, path) {
                input.extend_from_slice(path);
                input.push(0);
            }
        }
        let promoted = promote_unmerged_removals(repository, &state.baseline, &selected)?;
        if let Err(error) = restore(repository, &state.baseline, &input) {
            return Err(match rollback_promotions(repository, &promoted) {
                Ok(()) => error,
                Err(rollback) => error.with_context(rollback),
            });
        }
    }
    quit(repository, &git_dir, &state)
}

fn selected_abort_paths(
    repository: &Path,
    state: &PickState,
) -> Result<BTreeSet<Vec<u8>>, Diagnostic> {
    let changed = changed_paths(repository, &state.baseline)?;
    let selected: BTreeSet<_> = changed.intersection(&state.scope).cloned().collect();
    if !selected.is_empty() {
        let untracked = checked(repository, &["ls-files", "--others", "-z", "--"])?;
        let unstaged = checked(
            repository,
            &["diff", "--no-renames", "--name-only", "-z", "--"],
        )?;
        let unmerged = unmerged_paths(repository)?;
        if paths(&untracked.stdout)
            .chain(changed.difference(&state.scope).map(Vec::as_slice))
            .chain(paths(&unstaged.stdout).filter(|path| !unmerged.contains(*path)))
            .any(|path| overlaps(&selected, path))
        {
            return Err(Diagnostic::new(
                "cherryPick.abort",
                "Restoring the previous index would overwrite a path outside the cherry-pick",
            ));
        }
    }
    Ok(selected)
}

struct PromotedRemoval {
    path: Vec<u8>,
    stage_zero: Vec<u8>,
    previous: Vec<u8>,
}

fn promote_unmerged_removals(
    repository: &Path,
    baseline: &str,
    selected: &BTreeSet<Vec<u8>>,
) -> Result<Vec<PromotedRemoval>, Diagnostic> {
    let unmerged = checked(repository, &["ls-files", "--unmerged", "-z"])?;
    let mut selected_entries: BTreeMap<&[u8], Vec<&[u8]>> = BTreeMap::new();
    for entry in paths(&unmerged.stdout) {
        let path = index_row_path(entry).ok_or_else(invalid_recovery)?;
        if selected.contains(path) {
            selected_entries.entry(path).or_default().push(entry);
        }
    }
    if selected_entries.is_empty() {
        return Ok(Vec::new());
    }
    let original = checked(
        repository,
        &["ls-tree", "-r", "--name-only", "-z", baseline],
    )?;
    let present: BTreeSet<_> = paths(&original.stdout).collect();
    let mut input = Vec::new();
    let mut promoted = Vec::new();
    for (path, stages) in selected_entries {
        if present.contains(path) {
            continue;
        }
        // Git restore refuses to remove an unmerged path that does not exist
        // in its source tree. Temporarily select an existing stage, leaving
        // the working file untouched until the scoped restore.
        let position = stages.iter().try_fold(0, |_, entry| {
            unmerged_stage_position(entry, baseline.len()).ok_or_else(invalid_recovery)
        })?;
        let mut stage_zero = stages.last().ok_or_else(invalid_recovery)?.to_vec();
        stage_zero[position] = b'0';
        let mut clear = b"0 ".to_vec();
        clear.resize(clear.len() + baseline.len(), b'0');
        clear.push(b'\t');
        clear.extend_from_slice(path);
        clear.push(0);
        input.extend_from_slice(&clear);
        input.extend_from_slice(&stage_zero);
        input.push(0);
        for stage in stages {
            clear.extend_from_slice(stage);
            clear.push(0);
        }
        promoted.push(PromotedRemoval {
            path: path.to_vec(),
            stage_zero,
            previous: clear,
        });
    }
    update_index(repository, &input)?;
    Ok(promoted)
}

fn rollback_promotions(repository: &Path, promoted: &[PromotedRemoval]) -> Result<(), Diagnostic> {
    if promoted.is_empty() {
        return Ok(());
    }
    let current = checked(repository, &["ls-files", "--stage", "-z"])?;
    let stages: BTreeMap<_, _> = paths(&current.stdout)
        .filter_map(|entry| index_row_path(entry).map(|path| (path, entry)))
        .collect();
    let mut changed = false;
    let mut input = Vec::new();
    for removal in promoted {
        if stages
            .get(removal.path.as_slice())
            .is_some_and(|entry| *entry != removal.stage_zero)
        {
            changed = true;
            continue;
        }
        input.extend_from_slice(&removal.previous);
    }
    update_index(repository, &input)?;
    if changed {
        return Err(Diagnostic::new(
            "cherryPick.abortIndex",
            "The index changed while restoring conflict stages",
        ));
    }
    Ok(())
}

pub(super) fn quit_current(repository: &Path) -> Result<(), Diagnostic> {
    let (git_dir, state) = recovery(repository, false)?;
    quit(repository, &git_dir, &state)
}

fn apply(
    repository: &Path,
    git_dir: &Path,
    mut state: PickState,
    index: &str,
    initial: bool,
) -> Result<Option<Conflict>, Diagnostic> {
    // If Git has written the index but final bookkeeping was interrupted,
    // never infer what it applied or replay the same commits on a retry.
    state.running = true;
    write_state(git_dir, &state)?;
    let mut args = vec!["cherry-pick", "--no-edit", "--no-commit"];
    let parent = state.mainline.map(|parent| parent.to_string());
    if let Some(parent) = parent.as_deref() {
        args.extend(["-m", parent]);
    }
    // Force a native todo list even for a singleton. Plain -n <sha> provides
    // neither that list nor CHERRY_PICK_HEAD when it conflicts.
    let singleton;
    if let [sha] = state.pending.as_slice() {
        singleton = format!("{sha}^!");
        args.push(&singleton);
    } else {
        args.extend(state.pending.iter().map(String::as_str));
    }
    let output = execute(repository, &args)?;
    let changed = changed_paths(repository, index)?;
    state.running = false;
    if output.status.success() {
        // If cleanup fails, keep it retryable without replaying applied picks.
        state.scope.extend(changed);
        state.pending = state.pending.split_off(state.pending.len() - 1);
        state.advance = true;
        write_state(git_dir, &state)?;
        quit(repository, git_dir, &state)?;
        return Ok(None);
    }

    let diagnostic = Diagnostic::command("cherryPick.execute", &args, &output);
    let made_changes = !changed.is_empty();
    state.scope.extend(changed);
    if let Some(next) = git_current(git_dir)
        .and_then(|id| state.pending.iter().position(|sha| sha.starts_with(&id)))
    {
        state.pending.drain(..next);
        state.native = state.pending.first().cloned();
        // Git can stop with status 1 even after rerere staged a resolution.
        // Other failures can happen before the indicated pick was applied.
        state.advance = output.status.code() == Some(1);
    } else if made_changes {
        // Git changed the index without leaving a usable todo. Keep those
        // changes, but require an explicit Keep Staged instead of replaying.
        state.running = true;
    }
    if initial && !made_changes && output.status.code() != Some(1) {
        quit(repository, git_dir, &state)
            .map_err(|error| diagnostic.clone().with_context(error))?;
        return Err(diagnostic);
    }
    write_state(git_dir, &state)?;
    if state.advance {
        return Ok(Some(Conflict {
            sha: state.pending[0].chars().take(8).collect(),
            count: unmerged_paths(repository)?.len(),
            diagnostic,
        }));
    }
    Err(diagnostic)
}

fn recovery(repository: &Path, verify_head: bool) -> Result<(PathBuf, PickState), Diagnostic> {
    let repo = open(repository)?;
    let git_dir = repo.git_dir().to_owned();
    let state = read_state(&git_dir)?;
    if verify_head && state.head != read_oid(repository, &["rev-parse", "--verify", "HEAD"])? {
        return Err(Diagnostic::new(
            "cherryPick.recovery",
            "HEAD changed since the cherry-pick started",
        ));
    }
    if state.baseline != read_oid(repository, &["rev-parse", "--verify", BASELINE])? {
        return Err(invalid_recovery());
    }
    if verify_head && (state.running || !owns_native(&repo, &state)) {
        return Err(Diagnostic::new(
            "cherryPick.recovery",
            "Could not confirm the Git sequence state. Keep the staged changes or recover the previous state.",
        ));
    }
    Ok((git_dir, state))
}

fn git_current(git_dir: &Path) -> Option<String> {
    let todo = fs::read(git_dir.join("sequencer/todo")).ok()?;
    let line = todo
        .split(|byte| *byte == b'\n')
        .find(|line| !line.trim_ascii().is_empty())?;
    let mut words = line
        .split(|byte| byte.is_ascii_whitespace())
        .filter(|part| !part.is_empty());
    if words.next()? != b"pick" {
        return None;
    }
    let id = words.next()?;
    if !(4..=64).contains(&id.len()) || !id.iter().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    String::from_utf8(id.to_vec()).ok()
}

fn owns_native(repo: &gix::Repository, state: &PickState) -> bool {
    use gix::state::InProgress::{CherryPick, CherryPickSequence};

    let native = repo.state();
    if !matches!(native, None | Some(CherryPick | CherryPickSequence)) {
        return false;
    }
    let git_dir = repo.git_dir();
    if !git_dir.join("sequencer/todo").exists() {
        return native.is_none();
    }
    let no_commit = fs::read_to_string(git_dir.join("sequencer/opts")).is_ok_and(|options| {
        options.lines().any(|line| {
            line.split_once('=').is_some_and(|(name, value)| {
                name.trim().eq_ignore_ascii_case("no-commit")
                    && value.trim().eq_ignore_ascii_case("true")
            })
        })
    });
    no_commit
        && git_current(git_dir).is_some_and(|id| {
            state
                .native
                .as_ref()
                .is_some_and(|sha| sha.starts_with(&id))
                || (state.running && state.pending.iter().any(|sha| sha.starts_with(&id)))
        })
}

fn git_dir(repository: &Path) -> Result<PathBuf, Diagnostic> {
    open(repository).map(|repo| repo.git_dir().to_owned())
}

fn open(repository: &Path) -> Result<gix::Repository, Diagnostic> {
    gix::open(repository).map_err(|error| Diagnostic::cause("cherryPick.open", &error))
}

fn index_tree(repository: &Path) -> Result<String, Diagnostic> {
    read_oid(repository, &["write-tree"])
}

fn read_oid(repository: &Path, args: &[&str]) -> Result<String, Diagnostic> {
    let output = checked(repository, args)?;
    oid(&output.stdout).ok_or_else(invalid_recovery)
}

fn oid(raw: &[u8]) -> Option<String> {
    let raw = raw.trim_ascii();
    if matches!(raw.len(), 40 | 64) && raw.iter().all(|byte| byte.is_ascii_hexdigit()) {
        String::from_utf8(raw.to_vec()).ok()
    } else {
        None
    }
}

fn paths(raw: &[u8]) -> impl Iterator<Item = &[u8]> {
    raw.split(|byte| *byte == 0).filter(|path| !path.is_empty())
}

fn index_row_path(entry: &[u8]) -> Option<&[u8]> {
    entry
        .iter()
        .position(|byte| *byte == b'\t')
        .map(|at| &entry[at + 1..])
}

fn unmerged_stage_position(entry: &[u8], oid_len: usize) -> Option<usize> {
    let tab = entry.iter().position(|byte| *byte == b'\t')?;
    let mut fields = entry[..tab].split(|byte| *byte == b' ');
    let mode = fields.next()?;
    let oid = fields.next()?;
    let stage = fields.next()?;
    if !matches!(mode, b"100644" | b"100755" | b"120000" | b"160000")
        || oid.len() != oid_len
        || !oid.iter().all(|byte| byte.is_ascii_hexdigit())
        || !matches!(stage, b"1" | b"2" | b"3")
        || fields.next().is_some()
        || entry.len() == tab + 1
    {
        return None;
    }
    Some(tab - 1)
}

fn unmerged_paths(repository: &Path) -> Result<BTreeSet<Vec<u8>>, Diagnostic> {
    let unmerged = checked(repository, &["ls-files", "--unmerged", "-z"])?;
    Ok(paths(&unmerged.stdout)
        .filter_map(index_row_path)
        .map(<[u8]>::to_vec)
        .collect())
}

fn changed_paths(repository: &Path, tree: &str) -> Result<BTreeSet<Vec<u8>>, Diagnostic> {
    let output = checked(
        repository,
        &[
            "diff",
            "--cached",
            "--no-renames",
            "--name-only",
            "-z",
            tree,
            "--",
        ],
    )?;
    Ok(paths(&output.stdout).map(<[u8]>::to_vec).collect())
}

fn has_ancestor(paths: &BTreeSet<Vec<u8>>, path: &[u8]) -> bool {
    path.iter()
        .enumerate()
        .any(|(at, byte)| *byte == b'/' && paths.contains(&path[..at]))
}

fn overlaps(paths: &BTreeSet<Vec<u8>>, path: &[u8]) -> bool {
    let mut prefix = path.to_vec();
    prefix.push(b'/');
    paths.contains(path)
        || has_ancestor(paths, path)
        || paths
            .range(prefix.clone()..)
            .next()
            .is_some_and(|path| path.starts_with(&prefix))
}

fn read_state(git_dir: &Path) -> Result<PickState, Diagnostic> {
    let bytes = fs::read(git_dir.join(STATE_FILE))
        .map_err(|error| Diagnostic::io("cherryPick.readState", &error))?;
    let state: PickState = serde_json::from_slice(&bytes)
        .map_err(|error| Diagnostic::new("cherryPick.readState", error))?;
    if state.pending.is_empty()
        || state
            .pending
            .iter()
            .any(|sha| oid(sha.as_bytes()).as_ref() != Some(sha))
    {
        return Err(invalid_recovery());
    }
    Ok(state)
}

fn write_state(git_dir: &Path, state: &PickState) -> Result<(), Diagnostic> {
    let mut temporary = tempfile::NamedTempFile::new_in(git_dir)
        .map_err(|error| Diagnostic::io("cherryPick.writeState", &error))?;
    serde_json::to_writer(&mut temporary, state)
        .map_err(|error| Diagnostic::new("cherryPick.writeState", error))?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| Diagnostic::io("cherryPick.writeState", &error))?;
    temporary
        .persist(git_dir.join(STATE_FILE))
        .map_err(|error| Diagnostic::io("cherryPick.writeState", &error.error))?;
    Ok(())
}

fn quit(repository: &Path, git_dir: &Path, state: &PickState) -> Result<(), Diagnostic> {
    if owns_native(&open(repository)?, state) {
        checked(repository, &["cherry-pick", "--quit"])?;
    }
    fs::remove_file(git_dir.join(STATE_FILE))
        .map_err(|error| Diagnostic::io("cherryPick.clearState", &error))?;
    update_baseline(
        repository,
        &["update-ref", "--no-deref", "-d", BASELINE, &state.baseline],
    )
}

fn invalid_recovery() -> Diagnostic {
    Diagnostic::new(
        "cherryPick.recovery",
        "Incomplete cherry-pick recovery data",
    )
}

fn restore(repository: &Path, source: &str, input: &[u8]) -> Result<(), Diagnostic> {
    let args = [
        "--literal-pathspecs",
        "restore",
        "--source",
        source,
        "--staged",
        "--worktree",
        "--pathspec-from-file=-",
        "--pathspec-file-nul",
    ];
    write_git(git_command(repository), &args, input, "cherryPick.restore")
}

fn update_index(repository: &Path, input: &[u8]) -> Result<(), Diagnostic> {
    if input.is_empty() {
        return Ok(());
    }
    // Promotion is internal bookkeeping. The real restore retains its hooks.
    let (mut command, _hooks) = internal_ref_command(repository)
        .map_err(|error| Diagnostic::new("cherryPick.abortIndex", format!("{error:?}")))?;
    command.env("GIT_CONFIG_NOSYSTEM", "1");
    write_git(
        command,
        &["update-index", "-z", "--index-info"],
        input,
        "cherryPick.abortIndex",
    )
}

fn write_git(
    mut command: Command,
    args: &[&str],
    input: &[u8],
    stage: &str,
) -> Result<(), Diagnostic> {
    let mut child = command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| Diagnostic::command_io(stage, args, &error))?;
    let sent = child
        .stdin
        .take()
        .ok_or_else(invalid_recovery)
        .and_then(|mut pipe| {
            pipe.write_all(input)
                .map_err(|error| Diagnostic::io(stage, &error))
        });
    let output = child
        .wait_with_output()
        .map_err(|error| Diagnostic::command_io(stage, args, &error))?;
    if output.status.success() {
        sent
    } else {
        Err(Diagnostic::command(stage, args, &output))
    }
}

fn update_baseline(repository: &Path, args: &[&str]) -> Result<(), Diagnostic> {
    let (mut command, _hooks) = internal_ref_command(repository)
        .map_err(|error| Diagnostic::new("cherryPick.baseline", format!("{error:?}")))?;
    let output = command
        .args(args)
        .output()
        .map_err(|error| Diagnostic::command_io("cherryPick.baseline", args, &error))?;
    verify(args, output).map(|_| ())
}

fn execute(repository: &Path, args: &[&str]) -> Result<Output, Diagnostic> {
    git_command(repository)
        .args(args)
        .output()
        .map_err(|error| Diagnostic::command_io("cherryPick.execute", args, &error))
}

fn checked(repository: &Path, args: &[&str]) -> Result<Output, Diagnostic> {
    verify(args, execute(repository, args)?)
}

fn verify(args: &[&str], output: Output) -> Result<Output, Diagnostic> {
    if output.status.success() {
        Ok(output)
    } else {
        Err(Diagnostic::command("cherryPick.execute", args, &output))
    }
}
