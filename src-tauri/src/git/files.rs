//! Contenido, árbol e historial de archivos reales.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::process::Output;

use serde::Serialize;

use super::{diagnostics::Diagnostic, diff, encoding, history};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileContents {
    path: String,
    text: Option<String>,
    binary: bool,
    size: usize,
    media_type: &'static str,
    encoding: &'static str,
    detected_encoding: &'static str,
    decoding_errors: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeEntry {
    path: String,
    kind: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileHistoryEntry {
    commit: history::Commit,
    path: String,
    kind: FileHistoryKind,
    parent_connections: Vec<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    merged_from: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum FileHistoryKind {
    Change,
    Merge,
    Fork,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadFileError {
    Diagnostic(Diagnostic),
    WithDiagnostic(Box<Self>, Diagnostic),
    UnsupportedEncoding(String),
    PathEncoding,
    CommitEncoding,
    PathNotFound,
    RevisionNotFound(String),
    GitFailed,
    MalformedOutput,
}

#[cfg(test)]
pub fn read_file(
    repository: &Path,
    path: String,
    at: Option<&str>,
) -> Result<FileContents, ReadFileError> {
    read_file_encoded(repository, path, at, None)
}

pub fn read_file_encoded(
    repository: &Path,
    path: String,
    at: Option<&str>,
    requested: Option<&str>,
) -> Result<FileContents, ReadFileError> {
    diff::validate_path(&path).map_err(|_| ReadFileError::PathNotFound)?;
    let bytes = if let Some(revision) = at {
        let revision = resolve_commit(repository, revision)?;
        let listed = git(repository, &["ls-tree", "-z", &revision, "--", &path])?;
        if listed.stdout.is_empty() {
            return Err(ReadFileError::WithDiagnostic(
                Box::new(ReadFileError::PathNotFound),
                Diagnostic::new(
                    "file.findPathInTree",
                    "Requested path does not exist in the commit tree",
                ),
            ));
        }
        let object = format!("{revision}:{path}");
        git(repository, &["cat-file", "blob", &object])?.stdout
    } else {
        let absolute = repository.join(&path);
        let read = || -> std::io::Result<Vec<u8>> {
            if fs::symlink_metadata(&absolute)?.file_type().is_symlink() {
                let target = fs::read_link(&absolute)?;
                #[cfg(unix)]
                {
                    use std::os::unix::ffi::OsStrExt;
                    return Ok(target.as_os_str().as_bytes().to_vec());
                }
                #[cfg(not(unix))]
                {
                    return target
                        .to_str()
                        .map(|text| text.as_bytes().to_vec())
                        .ok_or_else(|| {
                            std::io::Error::new(
                                std::io::ErrorKind::InvalidData,
                                "Symlink target is not UTF-8",
                            )
                        });
                }
            }
            fs::read(&absolute)
        };
        read().map_err(|error| {
            let diagnostic = Diagnostic::io("file.readWorktree", &error);
            if error.kind() == std::io::ErrorKind::NotFound {
                ReadFileError::WithDiagnostic(Box::new(ReadFileError::PathNotFound), diagnostic)
            } else {
                ReadFileError::Diagnostic(diagnostic)
            }
        })?
    };
    decode_file(path, &bytes, requested)
}

pub fn read_blob_encoded(
    repository: &Path,
    path: String,
    blob: &str,
    requested: Option<&str>,
) -> Result<FileContents, ReadFileError> {
    diff::validate_path(&path).map_err(|_| ReadFileError::PathNotFound)?;
    gix::ObjectId::from_hex(blob.as_bytes()).map_err(|error| {
        ReadFileError::WithDiagnostic(
            Box::new(ReadFileError::MalformedOutput),
            Diagnostic::new("file.validateBlobId", error),
        )
    })?;
    let output = git(repository, &["cat-file", "blob", blob])?;
    decode_file(path, &output.stdout, requested)
}

fn decode_file(
    path: String,
    bytes: &[u8],
    requested: Option<&str>,
) -> Result<FileContents, ReadFileError> {
    let size = bytes.len();
    let decoded = encoding::decode(bytes, requested).map_err(ReadFileError::UnsupportedEncoding)?;
    let binary = encoding::is_binary(bytes);
    let encoding = if binary { "binary" } else { decoded.encoding };
    let detected_encoding = decoded.detected;
    let decoding_errors = !binary && decoded.errors;
    let text = if binary { None } else { Some(decoded.text) };
    let binary = text.is_none();
    Ok(FileContents {
        path: path.clone(),
        text,
        binary,
        size,
        media_type: if binary {
            diff::media_type(&path)
        } else {
            "text/plain"
        },
        encoding,
        detected_encoding,
        decoding_errors,
    })
}

pub fn read_tree(repository: &Path, at: Option<&str>) -> Result<Vec<TreeEntry>, ReadFileError> {
    let revision = match at {
        Some(revision) => resolve_commit(repository, revision)?,
        None => match resolve_commit(repository, "HEAD") {
            Ok(revision) => revision,
            Err(error) => {
                let repo = gix::open(repository).map_err(|cause| {
                    ReadFileError::Diagnostic(Diagnostic::cause("tree.openRepository", &cause))
                })?;
                let head = repo.head().map_err(|cause| {
                    ReadFileError::Diagnostic(Diagnostic::cause("tree.readHead", &cause))
                })?;
                if head.is_unborn() {
                    return Ok(Vec::new());
                }
                return Err(error);
            }
        },
    };
    let output = git(
        repository,
        &["ls-tree", "-r", "-z", "--name-only", &revision, "--"],
    )?;
    let mut directories = BTreeSet::new();
    let mut files = BTreeSet::new();
    for bytes in nul_fields(&output.stdout) {
        let path = strict_path(bytes)?.to_owned();
        files.insert(path.clone());
        let mut current = Path::new(&path).parent();
        while let Some(parent) = current {
            if parent.as_os_str().is_empty() {
                break;
            }
            directories.insert(
                parent
                    .to_str()
                    .ok_or(ReadFileError::PathEncoding)?
                    .to_owned(),
            );
            current = parent.parent();
        }
    }
    Ok(directories
        .into_iter()
        .map(|path| TreeEntry {
            path,
            kind: "directory",
        })
        .chain(
            files
                .into_iter()
                .map(|path| TreeEntry { path, kind: "file" }),
        )
        .collect())
}

pub fn read_history(repository: &Path, path: &str) -> Result<Vec<FileHistoryEntry>, ReadFileError> {
    diff::validate_path(path).map_err(|_| ReadFileError::PathNotFound)?;
    let repo = gix::open(repository).map_err(|error| {
        ReadFileError::Diagnostic(Diagnostic::cause("fileHistory.openRepository", &error))
    })?;
    let head = repo.head().map_err(|error| {
        ReadFileError::Diagnostic(Diagnostic::cause("fileHistory.readHead", &error))
    })?;
    if head.is_unborn() {
        return Ok(Vec::new());
    }
    let head = head.id().ok_or(ReadFileError::MalformedOutput)?.to_string();
    let log = |extra: &[&str]| {
        let mut args = vec![
            "log",
            "--follow",
            "--no-show-signature",
            "--no-notes",
            "--name-status",
            "--format=%x00%H",
            "-z",
        ];
        args.extend_from_slice(extra);
        args.extend_from_slice(&[&head, "--", path]);
        git(repository, &args)
    };
    let output = log(&[])?;
    let mut changed_paths = read_history_paths(&output.stdout)?;
    // A rename at the integration can make --follow switch to the old name
    // before it visits the commit that renamed the file on the incoming side.
    // Read merge diffs separately and preserve the original path history.
    // Filtering Git's walk with --merges would stop it from following earlier
    // path names across ordinary rename commits.
    let merges = log(&["--diff-merges=first-parent"])?;
    let mut merge_paths = read_history_paths(&merges.stdout)?;
    if changed_paths.is_empty() && merge_paths.is_empty() {
        return Ok(Vec::new());
    }
    let output = git(
        repository,
        &["rev-list", "--topo-order", "--parents", &head],
    )?;
    let (nodes, indices) = read_history_dag(&output.stdout)?;
    for node in nodes.iter().filter(|node| node.parents.len() > 1) {
        if let Some(change) = merge_paths.remove(&node.id) {
            changed_paths.entry(node.id).or_insert(change);
        }
    }
    let projection = project_history(&nodes, &changed_paths, path);
    nodes
        .iter()
        .enumerate()
        .rev()
        .filter_map(|(index, node)| projection.kinds[index].map(|kind| (index, node, kind)))
        .map(|(index, node, kind)| {
            let commit = history::read_commit(&repo, node.id).map_err(map_history_error)?;
            let path = projection.paths[index].unwrap_or(path);
            let merged_from = if kind == FileHistoryKind::Change {
                matching_incoming_parent(&repo, &nodes, node, path)?
            } else {
                None
            };
            // Git may leave parents beyond a shallow boundary out of rev-list.
            // Keep one slot per actual commit parent, in the actual order.
            let parent_connections = commit
                .parents
                .iter()
                .map(|parent| {
                    let parent = parse_history_id(parent.as_bytes())?;
                    Ok(indices
                        .get(&parent)
                        .and_then(|&index| projection.nearest[index])
                        .map(|index| nodes[index].id.to_string())
                        .into_iter()
                        .collect())
                })
                .collect::<Result<_, ReadFileError>>()?;
            Ok(FileHistoryEntry {
                commit,
                path: path.to_owned(),
                kind,
                parent_connections,
                merged_from,
            })
        })
        .collect()
}

struct HistoryPath<'a> {
    path: &'a str,
    previous: Option<&'a str>,
}

fn parse_history_id(id: &[u8]) -> Result<gix::ObjectId, ReadFileError> {
    gix::ObjectId::from_hex(id).map_err(|error| {
        ReadFileError::Diagnostic(Diagnostic::new("fileHistory.parseCommitId", error))
    })
}

fn read_history_paths(
    bytes: &[u8],
) -> Result<HashMap<gix::ObjectId, HistoryPath<'_>>, ReadFileError> {
    let mut fields = bytes.split(|&byte| byte == 0).peekable();
    let mut paths = HashMap::new();
    while let Some(field) = fields.next() {
        if field.is_empty() {
            continue;
        }
        let commit = parse_history_id(field)?;
        while let Some(&status) = fields.peek().filter(|field| !field.is_empty()) {
            fields.next();
            let status = status.strip_prefix(b"\n").unwrap_or(status);
            let from = fields.next().ok_or(ReadFileError::MalformedOutput)?;
            let from = strict_path(from)?;
            let (path, previous) = match status.first() {
                Some(b'R' | b'C') => {
                    let to = fields.next().ok_or(ReadFileError::MalformedOutput)?;
                    let previous = (status.first() == Some(&b'R')).then_some(from);
                    (strict_path(to)?, previous)
                }
                Some(b'A' | b'D' | b'M' | b'T' | b'U' | b'X' | b'B') => (from, None),
                _ => return Err(ReadFileError::MalformedOutput),
            };
            paths.insert(commit, HistoryPath { path, previous });
        }
    }
    Ok(paths)
}

struct HistoryNode {
    id: gix::ObjectId,
    parents: Vec<usize>,
}

fn matching_incoming_parent(
    repo: &gix::Repository,
    nodes: &[HistoryNode],
    node: &HistoryNode,
    path: &str,
) -> Result<Option<String>, ReadFileError> {
    // The pinned walk omits parent slots at a shallow boundary. Without the
    // receiving tree we cannot tell whether the file was adopted here.
    if node.parents.len() < 2 {
        return Ok(None);
    }
    let Some(result) = file_identity_at(repo, node.id, path)? else {
        return Ok(None);
    };
    let first = nodes[node.parents[0]].id;
    // Compare the exact destination path. A parent with the same object under
    // a different name does not already contain the result of this rename.
    if file_identity_at(repo, first, path)? == Some(result) {
        return Ok(None);
    }
    for &parent in &node.parents[1..] {
        let candidate = nodes[parent].id;
        if file_identity_at(repo, candidate, path)? == Some(result) {
            return Ok(Some(candidate.to_string()));
        }
    }
    Ok(None)
}

fn file_identity_at(
    repo: &gix::Repository,
    id: gix::ObjectId,
    path: &str,
) -> Result<Option<(gix::ObjectId, u16)>, ReadFileError> {
    let commit = repo.find_commit(id).map_err(|error| {
        ReadFileError::Diagnostic(Diagnostic::cause("fileHistory.findMergeCommit", &error))
    })?;
    let tree = commit.tree().map_err(|error| {
        ReadFileError::Diagnostic(Diagnostic::cause("fileHistory.readMergeTree", &error))
    })?;
    let entry = tree
        .lookup_entry(path.split('/').map(str::as_bytes))
        .map_err(|error| {
            ReadFileError::Diagnostic(Diagnostic::cause("fileHistory.findMergePath", &error))
        })?;
    Ok(entry
        .filter(|entry| !entry.mode().is_tree())
        .map(|entry| (entry.object_id(), entry.mode().value())))
}

type HistoryIndices = HashMap<gix::ObjectId, usize>;

fn read_history_dag(bytes: &[u8]) -> Result<(Vec<HistoryNode>, HistoryIndices), ReadFileError> {
    let mut nodes = Vec::new();
    let mut indices = HashMap::new();
    for line in bytes
        .rsplit(|&byte| byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let mut fields = line.split(|&byte| byte == b' ');
        let id = parse_history_id(fields.next().ok_or(ReadFileError::MalformedOutput)?)?;
        let parents = fields
            .map(|parent| {
                let parent = parse_history_id(parent)?;
                indices
                    .get(&parent)
                    .copied()
                    .ok_or(ReadFileError::MalformedOutput)
            })
            .collect::<Result<_, _>>()?;
        indices.insert(id, nodes.len());
        nodes.push(HistoryNode { id, parents });
    }
    Ok((nodes, indices))
}

struct HistoryProjection<'a> {
    kinds: Vec<Option<FileHistoryKind>>,
    nearest: Vec<Option<usize>>,
    paths: Vec<Option<&'a str>>,
}

fn project_history<'a>(
    nodes: &[HistoryNode],
    changed: &HashMap<gix::ObjectId, HistoryPath<'a>>,
    path: &'a str,
) -> HistoryProjection<'a> {
    let mut kinds = vec![None; nodes.len()];
    let mut nearest = vec![None; nodes.len()];
    let mut paths = vec![None; nodes.len()];
    let mut continuation = vec![None; nodes.len()];
    let mut connections = HashMap::new();
    let mut ancestry = HashMap::new();
    for (index, node) in nodes.iter().enumerate() {
        let anchors = node.parents.iter().filter_map(|&parent| nearest[parent]);
        let first = node.parents.first().and_then(|&parent| nearest[parent]);
        let changed_path = changed.get(&node.id);
        if let Some(changed_path) = changed_path {
            paths[index] = Some(changed_path.path);
        }
        kinds[index] = if changed_path.is_some() {
            Some(FileHistoryKind::Change)
        } else if node
            .parents
            .iter()
            .skip(1)
            .filter_map(|&parent| nearest[parent])
            .any(|incoming| {
                first.is_none_or(|base| {
                    incoming != base
                        && adds_file_changes(incoming, base, &kinds, &connections, &mut ancestry)
                })
            })
        {
            Some(FileHistoryKind::Merge)
        } else {
            None
        };
        if kinds[index].is_some() {
            connections.insert(index, anchors.collect::<Vec<_>>());
            nearest[index] = Some(index);
        } else if first.is_some() {
            // An omitted merge introduces no file history beyond its first parent.
            continuation[index] = node.parents.first().copied();
            nearest[index] = first;
        }
    }

    // Walk back along the projected history from HEAD. Seed all changes as
    // well: structural rows are useful only where they connect this history.
    let mut children = vec![0u8; nodes.len()];
    for (index, node) in nodes.iter().enumerate().rev() {
        if children[index] == 0
            && index + 1 != nodes.len()
            && kinds[index] != Some(FileHistoryKind::Change)
        {
            kinds[index] = None;
            continue;
        }
        let child_path = paths[index].unwrap_or(path);
        let previous_path = changed.get(&node.id).and_then(|change| change.previous);
        if kinds[index].is_some() {
            for (slot, &parent) in node.parents.iter().enumerate() {
                children[parent] = children[parent].saturating_add(1);
                let parent_path = if slot == 0 {
                    previous_path.unwrap_or(child_path)
                } else {
                    child_path
                };
                paths[parent].get_or_insert(parent_path);
            }
        } else {
            // Independent additions can meet before this path existed. Keep
            // the shared junction without walking absent-file prehistory.
            if children[index] > 1 {
                kinds[index] = Some(FileHistoryKind::Fork);
            }
            if let Some(parent) = continuation[index] {
                children[parent] = children[parent].saturating_add(1);
                paths[parent].get_or_insert(child_path);
            }
        }
    }

    for index in 0..nodes.len() {
        nearest[index] = if kinds[index].is_some() {
            Some(index)
        } else {
            continuation[index].and_then(|parent| nearest[parent])
        };
    }
    HistoryProjection {
        kinds,
        nearest,
        paths,
    }
}

/// A distinct integration can reach exactly the file changes already in the
/// receiving history. Compare the underlying changes, not the connector IDs.
fn adds_file_changes(
    incoming: usize,
    base: usize,
    kinds: &[Option<FileHistoryKind>],
    connections: &HashMap<usize, Vec<usize>>,
    ancestry: &mut HashMap<(usize, usize), bool>,
) -> bool {
    let mut pending = vec![incoming];
    let mut visited = HashSet::new();
    while let Some(next) = pending.pop() {
        if !visited.insert(next) || projected_ancestor(next, base, connections, ancestry) {
            continue;
        }
        if kinds[next] == Some(FileHistoryKind::Change) {
            return true;
        }
        pending.extend(connections[&next].iter().copied());
    }
    false
}

fn projected_ancestor(
    ancestor: usize,
    descendant: usize,
    connections: &HashMap<usize, Vec<usize>>,
    cache: &mut HashMap<(usize, usize), bool>,
) -> bool {
    if ancestor == descendant {
        return true;
    }
    if ancestor > descendant {
        return false;
    }
    if let Some(&result) = cache.get(&(ancestor, descendant)) {
        return result;
    }
    let mut pending = vec![descendant];
    let mut visited = HashSet::new();
    let mut found = false;
    while let Some(next) = pending.pop() {
        if next == ancestor || cache.get(&(ancestor, next)) == Some(&true) {
            found = true;
            break;
        }
        if next > ancestor && visited.insert(next) && !cache.contains_key(&(ancestor, next)) {
            pending.extend(connections[&next].iter().copied());
        }
    }
    cache.insert((ancestor, descendant), found);
    found
}

fn map_history_error(error: history::ReadHistoryError) -> ReadFileError {
    match error {
        history::ReadHistoryError::InvalidEncoding => ReadFileError::CommitEncoding,
        history::ReadHistoryError::Diagnostic(diagnostic) => ReadFileError::Diagnostic(diagnostic),
        history::ReadHistoryError::WithDiagnostic(error, diagnostic) => {
            ReadFileError::WithDiagnostic(Box::new(map_history_error(*error)), diagnostic)
        }
        history::ReadHistoryError::Cancelled | history::ReadHistoryError::StartNotFound => {
            ReadFileError::GitFailed
        }
    }
}

fn resolve_commit(repository: &Path, revision: &str) -> Result<String, ReadFileError> {
    let commit = format!("{revision}^{{commit}}");
    let output =
        git(repository, &["rev-parse", "--verify", &commit]).map_err(|error| match error {
            ReadFileError::Diagnostic(diagnostic) => ReadFileError::WithDiagnostic(
                Box::new(ReadFileError::RevisionNotFound(revision.to_owned())),
                diagnostic,
            ),
            error => error,
        })?;
    let value = std::str::from_utf8(&output.stdout)
        .map(str::trim)
        .map_err(|error| {
            ReadFileError::WithDiagnostic(
                Box::new(ReadFileError::MalformedOutput),
                Diagnostic::new("file.resolveCommitOutput", error),
            )
        })?;
    if value.is_empty() {
        Err(ReadFileError::WithDiagnostic(
            Box::new(ReadFileError::MalformedOutput),
            Diagnostic::new(
                "file.resolveCommitOutput",
                "Git returned an empty object identifier",
            ),
        ))
    } else {
        Ok(value.to_owned())
    }
}

fn strict_path(bytes: &[u8]) -> Result<&str, ReadFileError> {
    std::str::from_utf8(bytes).map_err(|_| ReadFileError::PathEncoding)
}

fn nul_fields(bytes: &[u8]) -> Vec<&[u8]> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty())
        .collect()
}

fn git(repository: &Path, args: &[&str]) -> Result<Output, ReadFileError> {
    let output = git_allow_unborn(repository, args)?;
    if output.status.success() {
        Ok(output)
    } else {
        Err(ReadFileError::Diagnostic(Diagnostic::command(
            "file.command",
            args,
            &output,
        )))
    }
}

fn git_allow_unborn(repository: &Path, args: &[&str]) -> Result<Output, ReadFileError> {
    crate::process::command("git")
        .args(args)
        .current_dir(repository)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .output()
        .map_err(|error| {
            ReadFileError::Diagnostic(Diagnostic::command_io("file.command", args, &error))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn git_ok(path: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(path)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Autora")
            .env("GIT_AUTHOR_EMAIL", "autora@example.com")
            .env("GIT_COMMITTER_NAME", "Comitter")
            .env("GIT_COMMITTER_EMAIL", "committer@example.com")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn repository() -> tempfile::TempDir {
        let temporary = tempfile::tempdir().unwrap();
        git_ok(
            temporary.path(),
            &["init", "--quiet", "--initial-branch=main"],
        );
        temporary
    }

    fn commit(path: &Path, message: &str) -> String {
        git_ok(path, &["add", "--all"]);
        git_ok(path, &["commit", "--quiet", "-m", message]);
        git_ok(path, &["rev-parse", "HEAD"])
    }

    #[cfg(unix)]
    #[test]
    fn symlink_file_view_reads_the_link_identity_instead_of_its_target() {
        use std::os::unix::fs::symlink;
        let temporary = repository();
        let root = temporary.path();
        fs::write(root.join("target.txt"), "different destination contents\n").unwrap();
        symlink("target.txt", root.join("link.txt")).unwrap();
        let head = commit(root, "link");
        for revision in [None, Some(head.as_str())] {
            let contents = read_file(root, "link.txt".to_owned(), revision).unwrap();
            assert_eq!(contents.text.as_deref(), Some("target.txt"));
            assert_eq!(contents.size, "target.txt".len());
        }
        fs::remove_file(root.join("target.txt")).unwrap();
        assert_eq!(
            read_file(root, "link.txt".to_owned(), None)
                .unwrap()
                .text
                .as_deref(),
            Some("target.txt")
        );
    }

    #[test]
    fn lee_texto_binario_revision_y_arbol_anidado() {
        let temporary = repository();
        let path = temporary.path();
        fs::create_dir(path.join("src")).unwrap();
        fs::write(path.join("src/app.txt"), "primero\n").unwrap();
        fs::write(path.join("asset.bin"), [0, 1, 2]).unwrap();
        let first = commit(path, "inicial");
        fs::write(path.join("src/app.txt"), "segundo\n").unwrap();

        assert_eq!(
            read_file(path, "src/app.txt".into(), None)
                .unwrap()
                .text
                .as_deref(),
            Some("segundo\n")
        );
        assert_eq!(
            read_file(path, "src/app.txt".into(), Some(&first))
                .unwrap()
                .text
                .as_deref(),
            Some("primero\n")
        );
        assert!(
            read_file(path, "asset.bin".into(), Some(&first))
                .unwrap()
                .binary
        );
        let tree = read_tree(path, Some(&first)).unwrap();
        assert!(tree.contains(&TreeEntry {
            path: "src".into(),
            kind: "directory"
        }));
        assert!(tree.contains(&TreeEntry {
            path: "src/app.txt".into(),
            kind: "file"
        }));
    }

    #[test]
    fn reads_the_observed_index_blob_even_after_index_and_worktree_change() {
        let temporary = repository();
        let root = temporary.path();
        fs::write(root.join("mixed.txt"), "a\nb\nc\n").unwrap();
        commit(root, "base");
        fs::write(root.join("mixed.txt"), "a\nB\nc\n").unwrap();
        git_ok(root, &["add", "mixed.txt"]);
        let blob = git_ok(root, &["rev-parse", ":mixed.txt"]);
        fs::write(root.join("mixed.txt"), "a\nB\nC\n").unwrap();
        git_ok(root, &["add", "mixed.txt"]);
        fs::remove_file(root.join("mixed.txt")).unwrap();
        let file = read_blob_encoded(root, "mixed.txt".into(), &blob, None).unwrap();
        assert_eq!(file.text.as_deref(), Some("a\nB\nc\n"));
        assert_eq!(file.size, 6);
        let invalid = read_blob_encoded(root, "mixed.txt".into(), "HEAD:secret", None).unwrap_err();
        let ReadFileError::WithDiagnostic(classification, diagnostic) = invalid else {
            panic!("expected classified diagnostic")
        };
        assert_eq!(*classification, ReadFileError::MalformedOutput);
        let value = serde_json::to_value(diagnostic).unwrap();
        assert_eq!(value["stage"], "file.validateBlobId");
        assert!(!value.to_string().contains("HEAD:secret"));
    }

    #[test]
    fn explicit_decoding_exposes_invalid_bytes_without_rewriting_the_file() {
        let temporary = repository();
        let bytes = b"caf\xe9 \x80\n";
        fs::write(temporary.path().join("legacy.txt"), bytes).unwrap();
        let file =
            super::read_file_encoded(temporary.path(), "legacy.txt".into(), None, Some("utf-8"))
                .unwrap();
        assert_eq!(file.encoding, "utf-8");
        assert!(file.decoding_errors);
        assert_eq!(file.text.as_deref(), Some("caf� �\n"));
        assert_eq!(
            fs::read(temporary.path().join("legacy.txt")).unwrap(),
            bytes
        );
    }

    #[test]
    fn lee_latin1_como_texto_y_reporta_su_codificacion() {
        let temporary = repository();
        let path = temporary.path();
        fs::write(
            path.join("antiguo.java"),
            b"// Espa\xf1a\nclass Antiguo {}\n",
        )
        .unwrap();

        let contents = read_file(path, "antiguo.java".into(), None).unwrap();

        assert!(!contents.binary);
        assert_eq!(contents.encoding, "windows-1252");
        assert_eq!(
            contents.text.as_deref(),
            Some("// España\nclass Antiguo {}\n")
        );
        assert_eq!(contents.media_type, "text/plain");
    }

    #[test]
    fn historial_sigue_un_renombre_y_unborn_devuelve_arbol_vacio() {
        let unborn = repository();
        assert!(read_tree(unborn.path(), None).unwrap().is_empty());

        let temporary = repository();
        let path = temporary.path();
        fs::write(path.join("anterior.txt"), "uno\n").unwrap();
        let first = commit(path, "inicial");
        git_ok(path, &["mv", "anterior.txt", "nuevo.txt"]);
        let second = commit(path, "renombra");
        fs::write(path.join("nuevo.txt"), "dos\n").unwrap();
        let third = commit(path, "modifica");
        let history = read_history(path, "nuevo.txt").unwrap();
        assert_eq!(
            history
                .iter()
                .map(|entry| &entry.commit.sha)
                .collect::<Vec<_>>(),
            vec![&third, &second, &first]
        );
        assert_eq!(
            history
                .iter()
                .map(|entry| entry.path.as_str())
                .collect::<Vec<_>>(),
            ["nuevo.txt", "nuevo.txt", "anterior.txt"]
        );
    }

    #[test]
    fn file_history_keeps_parallel_edits_and_their_merges_without_unrelated_commits() {
        let temporary = repository();
        let repo = temporary.path();
        let file = repo.join("rules.txt");
        fs::write(&file, "before\n").unwrap();
        let initial = commit(repo, "create rules");
        fs::write(repo.join("README"), "readme\n").unwrap();
        let fork = commit(repo, "shared fork point");
        fs::write(repo.join("README"), "more readme\n").unwrap();
        let hidden_base = commit(repo, "update docs");

        git_ok(repo, &["switch", "-qc", "edit-a", &fork]);
        fs::write(&file, "after\n").unwrap();
        let edit_a = commit(repo, "first edit");
        git_ok(repo, &["switch", "-qc", "edit-b", &fork]);
        fs::write(&file, "after\n").unwrap();
        let edit_b = commit(repo, "parallel edit");
        git_ok(repo, &["switch", "-q", "edit-a"]);
        git_ok(
            repo,
            &["merge", "-q", "--no-ff", "-m", "join edits", "edit-b"],
        );
        let join = git_ok(repo, &["rev-parse", "HEAD"]);

        git_ok(repo, &["switch", "-qc", "unrelated", &initial]);
        fs::write(repo.join("notes.txt"), "unrelated\n").unwrap();
        let unrelated = commit(repo, "add notes");
        git_ok(repo, &["switch", "-q", "main"]);
        git_ok(
            repo,
            &["merge", "-q", "--no-ff", "-m", "integrate edits", "edit-a"],
        );
        let integration = git_ok(repo, &["rev-parse", "HEAD"]);
        git_ok(
            repo,
            &[
                "merge",
                "-q",
                "--no-ff",
                "-m",
                "integrate notes",
                "unrelated",
            ],
        );
        let unrelated_merge = git_ok(repo, &["rev-parse", "HEAD"]);

        let rows = read_history(repo, "rules.txt").unwrap();
        let by_sha: HashMap<_, _> = rows
            .iter()
            .map(|row| (row.commit.sha.as_str(), row))
            .collect();
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0].commit.sha, integration);
        assert_eq!(rows[0].kind, FileHistoryKind::Change);
        assert_eq!(rows[0].merged_from.as_deref(), Some(join.as_str()));
        assert_eq!(rows[0].commit.parents, [hidden_base.clone(), join.clone()]);
        assert_eq!(
            rows[0].parent_connections,
            [vec![fork.clone()], vec![join.clone()]]
        );
        assert_eq!(by_sha[join.as_str()].kind, FileHistoryKind::Merge);
        assert!(by_sha[join.as_str()].merged_from.is_none());
        assert_eq!(
            by_sha[join.as_str()].parent_connections,
            [vec![edit_a.clone()], vec![edit_b.clone()]]
        );
        for edit in [&edit_a, &edit_b] {
            assert_eq!(by_sha[edit.as_str()].kind, FileHistoryKind::Change);
            assert_eq!(
                by_sha[edit.as_str()].parent_connections,
                [vec![fork.clone()]]
            );
        }
        assert_eq!(by_sha[fork.as_str()].kind, FileHistoryKind::Fork);
        assert_eq!(by_sha[fork.as_str()].parent_connections, [vec![initial]]);
        for omitted in [&hidden_base, &unrelated, &unrelated_merge] {
            assert!(!by_sha.contains_key(omitted.as_str()));
        }
    }

    #[test]
    fn file_history_keeps_merge_which_leaves_the_receiving_version_unchanged() {
        let temporary = repository();
        let repo = temporary.path();
        let file = repo.join("rules.txt");
        fs::write(&file, "keep\n").unwrap();
        let initial = commit(repo, "create rules");
        git_ok(repo, &["switch", "-qc", "feature"]);
        fs::write(&file, "replace\n").unwrap();
        let other = commit(repo, "edit rules");
        git_ok(repo, &["switch", "-q", "main"]);
        git_ok(
            repo,
            &["merge", "-q", "-s", "ours", "-m", "keep rules", "feature"],
        );
        let merge = git_ok(repo, &["rev-parse", "HEAD"]);

        let rows = read_history(repo, "rules.txt").unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].commit.sha, merge);
        assert_eq!(rows[0].kind, FileHistoryKind::Merge);
        assert!(rows[0].merged_from.is_none());
        assert_eq!(rows[0].parent_connections, [vec![initial], vec![other]]);
        assert_eq!(fs::read_to_string(file).unwrap(), "keep\n");
    }

    #[test]
    fn file_history_keeps_the_shared_parent_of_parallel_additions() {
        let temporary = repository();
        let repo = temporary.path();
        let file = repo.join("rules.txt");
        let readme = repo.join("README");
        fs::write(&readme, "before\n").unwrap();
        let earlier = commit(repo, "create readme");
        fs::write(&readme, "after\n").unwrap();
        let fork = commit(repo, "shared start");

        git_ok(repo, &["switch", "-qc", "add-a"]);
        fs::write(&file, "added independently\n").unwrap();
        let add_a = commit(repo, "first addition");
        git_ok(repo, &["switch", "-qc", "add-b", &fork]);
        fs::write(&file, "added independently\n").unwrap();
        let add_b = commit(repo, "second addition");
        git_ok(repo, &["switch", "-q", "add-a"]);
        git_ok(
            repo,
            &["merge", "-q", "--no-ff", "-m", "join additions", "add-b"],
        );

        let rows = read_history(repo, "rules.txt").unwrap();
        let by_sha: HashMap<_, _> = rows
            .iter()
            .map(|row| (row.commit.sha.as_str(), row))
            .collect();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].kind, FileHistoryKind::Merge);
        assert_eq!(by_sha[fork.as_str()].kind, FileHistoryKind::Fork);
        assert_eq!(
            by_sha[fork.as_str()].parent_connections,
            [Vec::<String>::new()]
        );
        for addition in [&add_a, &add_b] {
            let row = by_sha[addition.as_str()];
            assert_eq!(row.kind, FileHistoryKind::Change);
            assert_eq!(row.commit.parents, [fork.clone()]);
            assert_eq!(row.parent_connections, [vec![fork.clone()]]);
        }
        assert!(!by_sha.contains_key(earlier.as_str()));
    }

    #[test]
    fn file_history_collapses_repeated_merges_with_the_same_changes() {
        let temporary = repository();
        let repo = temporary.path();
        let file = repo.join("rules.txt");
        fs::write(&file, "before\n").unwrap();
        let initial = commit(repo, "create rules");
        git_ok(repo, &["switch", "-qc", "edit-a"]);
        fs::write(&file, "after\n").unwrap();
        let edit_a = commit(repo, "first edit");
        git_ok(repo, &["switch", "-qc", "edit-b", &initial]);
        fs::write(&file, "after\n").unwrap();
        let edit_b = commit(repo, "parallel edit");

        git_ok(repo, &["switch", "-qc", "integrate-a", &edit_a]);
        git_ok(repo, &["merge", "-q", "--no-ff", "-m", "join A", "edit-b"]);
        let join_a = git_ok(repo, &["rev-parse", "HEAD"]);
        git_ok(repo, &["switch", "-qc", "integrate-b", &edit_b]);
        git_ok(repo, &["merge", "-q", "--no-ff", "-m", "join B", "edit-a"]);
        git_ok(repo, &["switch", "-q", "integrate-a"]);
        git_ok(
            repo,
            &[
                "merge",
                "-q",
                "--no-ff",
                "-m",
                "join both integrations",
                "integrate-b",
            ],
        );

        let rows = read_history(repo, "rules.txt").unwrap();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].commit.sha, join_a);
        assert_eq!(rows[0].kind, FileHistoryKind::Merge);
        assert_eq!(
            rows[0].parent_connections,
            [vec![edit_a.clone()], vec![edit_b.clone()]]
        );
        assert_eq!(
            rows[1..]
                .iter()
                .map(|row| row.commit.sha.as_str())
                .collect::<HashSet<_>>(),
            HashSet::from([edit_a.as_str(), edit_b.as_str(), initial.as_str()])
        );
        assert!(rows[1..]
            .iter()
            .all(|row| row.kind == FileHistoryKind::Change));
    }

    #[test]
    fn file_history_follows_literal_paths_with_spaces_and_brackets() {
        let temporary = repository();
        let repo = temporary.path();
        fs::write(repo.join("old name.txt"), "tracked\n").unwrap();
        let initial = commit(repo, "create file with spaces");
        git_ok(repo, &["mv", "old name.txt", "[rules] current.txt"]);
        let rename = commit(repo, "rename file");
        fs::write(repo.join("r current.txt"), "unrelated\n").unwrap();
        commit(repo, "add neighboring file");

        let rows = read_history(repo, "[rules] current.txt").unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].commit.sha, rename);
        assert_eq!(rows[0].path, "[rules] current.txt");
        assert_eq!(rows[1].commit.sha, initial);
        assert_eq!(rows[1].path, "old name.txt");
    }

    #[test]
    fn file_history_keeps_the_target_path_when_a_merge_integrates_a_rename() {
        let temporary = repository();
        let repo = temporary.path();
        fs::write(repo.join("old.txt"), "original\n").unwrap();
        let initial = commit(repo, "create original");
        git_ok(repo, &["switch", "-qc", "feature"]);
        git_ok(repo, &["mv", "old.txt", "new.txt"]);
        let rename = commit(repo, "rename on feature");
        git_ok(repo, &["switch", "-q", "main"]);
        fs::write(repo.join("README"), "readme\n").unwrap();
        let receiving = commit(repo, "update docs");
        git_ok(
            repo,
            &[
                "merge",
                "-q",
                "--no-ff",
                "-m",
                "integrate rename",
                "feature",
            ],
        );
        let merge = git_ok(repo, &["rev-parse", "HEAD"]);

        let rows = read_history(repo, "new.txt").unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].commit.sha, merge);
        assert_eq!(rows[0].commit.parents, [receiving, rename.clone()]);
        assert_eq!(rows[0].path, "new.txt");
        assert_eq!(rows[0].kind, FileHistoryKind::Change);
        assert_eq!(rows[0].merged_from.as_deref(), Some(rename.as_str()));
        assert_eq!(rows[1].commit.sha, rename);
        assert_eq!(rows[1].path, "new.txt");
        assert_eq!(rows[2].commit.sha, initial);
        assert_eq!(rows[2].path, "old.txt");
    }

    #[test]
    fn file_history_keeps_a_merge_edit_before_an_ordinary_rename() {
        let temporary = repository();
        let repo = temporary.path();
        fs::write(repo.join("old.txt"), "original\n").unwrap();
        let initial = commit(repo, "create original");
        git_ok(repo, &["switch", "-qc", "feature"]);
        fs::write(repo.join("notes.txt"), "notes\n").unwrap();
        commit(repo, "write notes");
        git_ok(repo, &["switch", "-q", "main"]);
        fs::write(repo.join("README"), "readme\n").unwrap();
        commit(repo, "update docs");
        git_ok(repo, &["merge", "-q", "--no-ff", "--no-commit", "feature"]);
        fs::write(repo.join("old.txt"), "edited during merge\n").unwrap();
        let merge = commit(repo, "edit file during merge");
        git_ok(repo, &["mv", "old.txt", "new.txt"]);
        let rename = commit(repo, "rename edited file");

        let rows = read_history(repo, "new.txt").unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].commit.sha, rename);
        assert_eq!(rows[0].path, "new.txt");
        assert_eq!(rows[1].commit.sha, merge);
        assert_eq!(rows[1].kind, FileHistoryKind::Change);
        assert_eq!(rows[1].path, "old.txt");
        assert!(rows[1].merged_from.is_none());
        assert_eq!(rows[2].commit.sha, initial);
    }

    #[test]
    fn file_history_matches_incoming_mode_and_uses_the_first_exact_match() {
        let temporary = repository();
        let repo = temporary.path();
        fs::create_dir(repo.join("src")).unwrap();
        let file = repo.join("src/rules.txt");
        fs::write(&file, "base\n").unwrap();
        let base = commit(repo, "create rules");
        fs::write(&file, "incoming\n").unwrap();
        let regular = commit(repo, "text change");
        git_ok(repo, &["update-index", "--chmod=+x", "--", "src/rules.txt"]);
        git_ok(repo, &["commit", "-qm", "mark executable"]);
        let executable = git_ok(repo, &["rev-parse", "HEAD"]);
        let tree = git_ok(repo, &["rev-parse", "HEAD^{tree}"]);
        let duplicate = git_ok(
            repo,
            &["commit-tree", &tree, "-p", &base, "-m", "same executable"],
        );
        let merge = git_ok(
            repo,
            &[
                "commit-tree",
                &tree,
                "-p",
                &base,
                "-p",
                &regular,
                "-p",
                &executable,
                "-p",
                &duplicate,
                "-m",
                "combine rules",
            ],
        );
        git_ok(repo, &["reset", "--hard", &merge]);

        let rows = read_history(repo, "src/rules.txt").unwrap();
        assert_eq!(rows[0].commit.sha, merge);
        assert_eq!(rows[0].kind, FileHistoryKind::Change);
        assert_eq!(rows[0].merged_from.as_deref(), Some(executable.as_str()));
        let serialized = serde_json::to_value(&rows[0]).unwrap();
        assert_eq!(serialized["mergedFrom"], executable);

        fs::write(repo.join(".git/shallow"), format!("{merge}\n")).unwrap();
        let rows = read_history(repo, "src/rules.txt").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].commit.parents.len(), 4);
        assert!(rows[0].parent_connections.iter().all(Vec::is_empty));
        assert!(rows[0].merged_from.is_none());
    }

    #[test]
    fn file_history_does_not_treat_an_absent_result_as_an_imported_file() {
        let temporary = repository();
        let repo = temporary.path();
        let file = repo.join("rules.txt");
        fs::write(&file, "keep\n").unwrap();
        commit(repo, "create rules");
        git_ok(repo, &["switch", "-qc", "remove-rules"]);
        fs::remove_file(file).unwrap();
        commit(repo, "remove rules");
        git_ok(repo, &["switch", "-q", "main"]);
        git_ok(
            repo,
            &[
                "merge",
                "-q",
                "--no-ff",
                "-m",
                "integrate deletion",
                "remove-rules",
            ],
        );
        let merge = git_ok(repo, &["rev-parse", "HEAD"]);

        let rows = read_history(repo, "rules.txt").unwrap();
        assert_eq!(rows[0].commit.sha, merge);
        assert_eq!(rows[0].kind, FileHistoryKind::Change);
        assert!(rows[0].merged_from.is_none());
        assert!(serde_json::to_value(&rows[0])
            .unwrap()
            .get("mergedFrom")
            .is_none());
    }

    #[test]
    fn distingue_ruta_y_revision_ausentes() {
        let temporary = repository();
        let path = temporary.path();
        fs::write(path.join("archivo.txt"), "uno\n").unwrap();
        commit(path, "inicial");
        assert!(matches!(
            read_file(path, "ausente.txt".into(), None).unwrap_err(),
            ReadFileError::WithDiagnostic(error, _) if *error == ReadFileError::PathNotFound
        ));
        assert!(matches!(
            read_tree(path, Some("no-existe")).unwrap_err(),
            ReadFileError::WithDiagnostic(error, _) if *error == ReadFileError::RevisionNotFound("no-existe".to_owned())
        ));
    }
    #[test]
    fn corrupt_history_is_reported_with_git_evidence_instead_of_an_empty_list() {
        let temporary = repository();
        let path = temporary.path();
        fs::write(
            path.join("archivo.txt"),
            "private file contents
",
        )
        .unwrap();
        let sha = commit(path, "private commit message");
        fs::remove_file(path.join(".git/objects").join(&sha[..2]).join(&sha[2..])).unwrap();
        let error = read_history(path, "archivo.txt").unwrap_err();
        let ReadFileError::Diagnostic(diagnostic) = error else {
            panic!("expected diagnostic, got {error:?}")
        };
        let value = serde_json::to_value(&diagnostic).unwrap();
        assert_eq!(value["stage"], "file.command");
        assert_eq!(value["command"]["args"][0], "log");
        assert_ne!(value["exitCode"], 0);
        assert!(value["stderr"].as_str().unwrap().contains("bad object"));
        let text = value.to_string();
        assert!(!text.contains("private file contents"));
        assert!(!text.contains("private commit message"));
        assert!(!text.contains("stdout"));
        let unborn = repository();
        assert!(read_history(unborn.path(), "archivo.txt")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_missing_blob_preserves_cat_file_failure_instead_of_claiming_the_path_is_absent() {
        let temporary = repository();
        let path = temporary.path();
        fs::write(
            path.join("archivo.txt"),
            "private blob contents
",
        )
        .unwrap();
        let sha = commit(path, "initial");
        let blob = git_ok(path, &["rev-parse", "HEAD:archivo.txt"]);
        fs::remove_file(path.join(".git/objects").join(&blob[..2]).join(&blob[2..])).unwrap();
        let error = read_file(path, "archivo.txt".into(), Some(&sha)).unwrap_err();
        let ReadFileError::Diagnostic(diagnostic) = error else {
            panic!("expected diagnostic, got {error:?}")
        };
        let value = serde_json::to_value(diagnostic).unwrap();
        assert_eq!(value["command"]["args"][0], "cat-file");
        assert_ne!(value["exitCode"], 0);
        assert!(!value["stderr"].as_str().unwrap().is_empty());
        assert!(!value.to_string().contains("private blob contents"));
    }
}
