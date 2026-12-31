//! `fs.*` handlers (SPEC §7, §12A). Each keeps its target (project or task worktree, §20E.1)
//! watched: the Files view refreshes on `git.changed` and `fs.find`'s cached file list is
//! invalidated by the watcher.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use mkrew_core::notes::{self, NotesFolder};
use mkrew_protocol::{
    ErrorCode, FS_READ_BYTES_MAX, FsCreateParams, FsCreated, FsFindParams, FsIgnoreParams,
    FsListParams, FsNewNoteParams, FsReadBytesParams, FsReadParams, FsSearchParams, FsWriteParams,
    Outcome,
};
use ulid::Ulid;

use super::db::Job;
use super::doc::read_error;
use super::e2e::done;
use super::target::Target;
use super::{Daemon, ok};
use crate::docs::ReadError;
use crate::{docs, file_ops, files, search};

impl Daemon {
    pub(super) async fn fs_list(&self, params: FsListParams) -> Outcome {
        let dir = if params.dir.trim().is_empty() {
            String::new()
        } else {
            match docs::relative_path(&params.dir) {
                Some((dir, _)) if !in_git_dir(&dir) => dir.trim_end_matches('/').to_owned(),
                _ => return outside("dir", &params.dir),
            }
        };
        let target = match self
            .watched_target(params.project_id, params.worktree_task_id, None)
            .await
        {
            Ok(target) => target,
            Err(outcome) => return outcome,
        };
        let (git, cache) = (Arc::clone(&self.git), Arc::clone(&self.git_cache));
        let (project_id, folder) = (target.project.id, dir.clone());
        let listed = tokio::task::spawn_blocking(move || {
            let root = target.dir;
            // Not a repo (or git failing): no markers, the tree still lists.
            let status_of = |dir: &Path| {
                cache
                    .repo(&*git, dir)
                    .ok()
                    .and_then(|repo| git.status(dir, &repo).ok())
            };
            let mut markers = status_of(&root).map_or_else(HashMap::new, |s| files::markers(&s));
            // Child repositories (ADR 0029): only the one the listed folder is in, or all of
            // them when the root is listed (its folder dots). One `git status` each.
            let top = folder.split('/').next().unwrap_or_default();
            for repo in files::child_repos(&root)
                .into_iter()
                .filter(|repo| top.is_empty() || repo == top)
            {
                if let Some(status) = status_of(&root.join(&repo)) {
                    let nested = files::markers(&status).into_iter();
                    markers.extend(nested.map(|(path, marker)| (format!("{repo}/{path}"), marker)));
                }
            }
            files::list(&*git, &root, &folder, params.show_ignored, &markers)
        })
        .await;
        match listed {
            Ok(Ok(entries)) => ok(&entries),
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                let message = format!("no folder {dir:?} in project {project_id}");
                Outcome::error(ErrorCode::NotFound, message)
            }
            Ok(Err(e)) => Outcome::error(ErrorCode::Internal, format!("fs.list {dir:?}: {e}")),
            Err(e) => Outcome::error(ErrorCode::Internal, format!("fs.list failed: {e}")),
        }
    }

    /// The checks `fs.read` and `fs.write` share: the project-relative path (outside `.git`),
    /// or an absolute path inside the absolute notes folder of `settings.toml` (Tern panes spec
    /// 2026-11-23 section 7.2), the watched target, and the file's place.
    async fn file_target(
        &self,
        project_id: Ulid,
        worktree_task_id: Option<Ulid>,
        path: &str,
    ) -> Result<(String, PathBuf, Target), Outcome> {
        let folder = match notes::folder(&self.settings.current().notes.folder) {
            Ok(NotesFolder::Absolute(folder)) => Some(folder),
            _ => None,
        };
        let Some((path, relative)) = docs::relative_path(path).or_else(|| {
            folder
                .as_deref()
                .and_then(|folder| docs::notes_file(path, folder))
        }) else {
            return Err(outside("path", path));
        };
        if in_git_dir(&path) {
            return Err(outside("path", &path));
        }
        let target = self
            .watched_target(project_id, worktree_task_id, None)
            .await?;
        // An absolute `relative` (a note outside the root) replaces `target.dir` in `join`.
        let file = target.dir.join(relative);
        Ok((path, file, target))
    }

    pub(super) async fn fs_read(&self, params: FsReadParams) -> Outcome {
        let (path, file, target) = match self
            .file_target(params.project_id, params.worktree_task_id, &params.path)
            .await
        {
            Ok(found) => found,
            Err(outcome) => return outcome,
        };
        let shown = path.clone();
        let want_text = params.index_text && !Path::new(&path).is_absolute();
        let (git, root) = (Arc::clone(&self.git), target.dir.clone());
        let read = tokio::task::spawn_blocking(move || {
            files::read(&file, path).map(|mut content| {
                if want_text && content.content.is_some() {
                    content.index_text = files::index_text(&*git, &root, &content.path);
                }
                content
            })
        })
        .await;
        match read {
            Ok(Ok(content)) => ok(&content),
            Ok(Err(e)) => read_error(target.project.id, &shown, e),
            Err(e) => Outcome::error(ErrorCode::Internal, format!("fs.read failed: {e}")),
        }
    }

    /// `fs.read_bytes` (ADR 0122): the same path checks as `fs.read`; `len` is capped.
    pub(super) async fn fs_read_bytes(&self, params: FsReadBytesParams) -> Outcome {
        if params.len > FS_READ_BYTES_MAX {
            return Outcome::error(
                ErrorCode::InvalidRequest,
                format!(
                    "fs.read_bytes: len {} is over {FS_READ_BYTES_MAX}",
                    params.len
                ),
            );
        }
        let (path, file, target) = match self
            .file_target(params.project_id, params.worktree_task_id, &params.path)
            .await
        {
            Ok(found) => found,
            Err(outcome) => return outcome,
        };
        let (offset, len) = (params.offset, params.len);
        let read = tokio::task::spawn_blocking(move || files::read_bytes(&file, offset, len)).await;
        match read {
            Ok(Ok(bytes)) => ok(&bytes),
            Ok(Err(e)) => read_error(target.project.id, &path, e),
            Err(e) => Outcome::error(ErrorCode::Internal, format!("fs.read_bytes failed: {e}")),
        }
    }

    /// `fs.write` (ADR 0028): the same path checks as `fs.read`; the file must exist.
    pub(super) async fn fs_write(&self, params: FsWriteParams) -> Outcome {
        let (path, file, target) = match self
            .file_target(params.project_id, params.worktree_task_id, &params.path)
            .await
        {
            Ok(found) => found,
            Err(outcome) => return outcome,
        };
        let _write = self.writes.read().await;
        let written = tokio::task::spawn_blocking(move || {
            files::write(&file, &params.content, &params.expected_hash)
        })
        .await;
        match written {
            Ok(Ok(written)) => ok(&written),
            Ok(Err(ReadError::TooLarge(len))) => Outcome::error(
                ErrorCode::InvalidRequest,
                format!(
                    "{path}: {len} bytes; at most {} can be saved",
                    docs::MAX_BYTES
                ),
            ),
            Ok(Err(e)) => read_error(target.project.id, &path, e),
            Err(e) => Outcome::error(ErrorCode::Internal, format!("fs.write failed: {e}")),
        }
    }

    /// `fs.create`: New file / New folder of the Files tree, inside the watched target.
    /// Nothing is created if the new entry would sit inside `.git`.
    pub(super) async fn fs_create(&self, params: FsCreateParams) -> Outcome {
        let dir = if params.dir.trim().is_empty() {
            String::new()
        } else {
            match docs::relative_path(&params.dir) {
                Some((dir, _)) if !in_git_dir(&dir) => dir.trim_end_matches('/').to_owned(),
                _ => return outside("dir", &params.dir),
            }
        };
        // Split like `file_ops::create` does, so " .git " cannot slip past the check.
        let name = params
            .name
            .split(['/', '\\'])
            .map(str::trim)
            .collect::<Vec<_>>()
            .join("/");
        if in_git_dir(&format!("{dir}/{name}")) {
            return outside("name", &params.name);
        }
        let target = match self
            .watched_target(params.project_id, params.worktree_task_id, None)
            .await
        {
            Ok(target) => target,
            Err(outcome) => return outcome,
        };
        let made = tokio::task::spawn_blocking(move || {
            file_ops::create(&target.dir, &dir, &params.name, params.folder)
        })
        .await;
        match made {
            Ok(Ok(path)) => ok(&FsCreated { path }),
            Ok(Err((ErrorKind::AlreadyExists, message))) => {
                Outcome::error(ErrorCode::AlreadyExists, message)
            }
            Ok(Err((_, message))) => Outcome::error(ErrorCode::InvalidRequest, message),
            Err(e) => Outcome::error(ErrorCode::Internal, format!("fs.create failed: {e}")),
        }
    }

    /// `fs.new_note` (Tern panes spec 2026-11-23 section 7.2): an empty
    /// `note-YYYYMMDD-HHMMSS.md` (local time) in the notes folder of `settings.toml`, read per
    /// request so a changed setting applies at once. Empty folder = the target's root.
    pub(super) async fn fs_new_note(&self, params: FsNewNoteParams) -> Outcome {
        let folder = match notes::folder(&self.settings.current().notes.folder) {
            Ok(NotesFolder::Relative(dir)) if in_git_dir(&dir) => {
                return outside("[notes] folder", &dir);
            }
            Ok(NotesFolder::Absolute(dir))
                if in_git_dir(&dir.to_string_lossy().replace('\\', "/")) =>
            {
                return outside("[notes] folder", &dir.to_string_lossy());
            }
            Ok(folder) => folder,
            Err(error) => return Outcome::error(ErrorCode::InvalidRequest, error.to_string()),
        };
        let target = match self
            .watched_target(params.project_id, params.worktree_task_id, None)
            .await
        {
            Ok(target) => target,
            Err(outcome) => return outcome,
        };
        let at = chrono::Local::now().naive_local();
        let made =
            tokio::task::spawn_blocking(move || file_ops::new_note(&target.dir, &folder, at)).await;
        match made {
            Ok(Ok(path)) => ok(&FsCreated { path }),
            Ok(Err((ErrorKind::AlreadyExists, message))) => {
                Outcome::error(ErrorCode::AlreadyExists, message)
            }
            Ok(Err((_, message))) => Outcome::error(ErrorCode::InvalidRequest, message),
            Err(e) => Outcome::error(ErrorCode::Internal, format!("fs.new_note failed: {e}")),
        }
    }

    /// `fs.ignore`: adds one path to the target's root `.gitignore`.
    pub(super) async fn fs_ignore(&self, params: FsIgnoreParams) -> Outcome {
        let path = match docs::relative_path(&params.path) {
            Some((path, _)) if !in_git_dir(&path) => path.trim_end_matches('/').to_owned(),
            _ => return outside("path", &params.path),
        };
        let target = match self
            .watched_target(params.project_id, params.worktree_task_id, None)
            .await
        {
            Ok(target) => target,
            Err(outcome) => return outcome,
        };
        let _write = self.writes.read().await;
        let ignored = tokio::task::spawn_blocking(move || {
            file_ops::ignore(&target.dir, &path, params.is_dir)
        })
        .await;
        match ignored {
            Ok(Ok(())) => ok(&()),
            Ok(Err(message)) => Outcome::error(ErrorCode::Internal, message),
            Err(e) => Outcome::error(ErrorCode::Internal, format!("fs.ignore failed: {e}")),
        }
    }

    /// `fs.find`: the target is resolved and watched now, on the read loop (a later
    /// `watch.release` wins); the job walks the folder.
    pub(super) async fn fs_find(&self, params: FsFindParams) -> Job {
        let target = match self
            .watched_target(params.project_id, params.worktree_task_id, None)
            .await
        {
            Ok(target) => target,
            Err(outcome) => return done(outcome),
        };
        let (hub, git) = (Arc::clone(&self.hub), Arc::clone(&self.git));
        // Taken on the read loop: a list walked for a watch released since is not kept.
        let asked = hub.file_index.generation(target.key());
        let found = move || {
            let all = (hub.file_index).files(&*git, target.key(), &target.dir, asked);
            files::find(&all, &params.query, params.limit as usize)
        };
        Box::pin(async move {
            match tokio::task::spawn_blocking(found).await {
                Ok(matches) => ok(&matches),
                Err(e) => Outcome::error(ErrorCode::Internal, format!("fs.find failed: {e}")),
            }
        })
    }

    /// `fs.search`, started by the connection's read loop (see `Daemon::connection`): the
    /// target is resolved now, the walk runs on a blocking thread and the caller answers when
    /// it ends. `generation` is the connection's counter, already bumped to `mine`: a later
    /// `fs.search` of the connection bumps it again and this walk stops.
    pub(super) async fn fs_search_start(
        &self,
        params: FsSearchParams,
        generation: Arc<AtomicU64>,
        mine: u64,
    ) -> Result<tokio::task::JoinHandle<Outcome>, Outcome> {
        let target = self
            .watched_target(params.project_id, params.worktree_task_id, None)
            .await?;
        let git = Arc::clone(&self.git);
        Ok(tokio::task::spawn_blocking(move || {
            let searched = search::search(
                &*git,
                &target.dir,
                &params.query,
                params.regex,
                params.limit as usize,
                &generation,
                mine,
            );
            match searched {
                Ok(result) => ok(&result),
                Err(error @ search::Error::Pattern(_)) => {
                    Outcome::error(ErrorCode::InvalidRequest, error.to_string())
                }
                Err(search::Error::Cancelled) => Outcome::error(
                    ErrorCode::InvalidState,
                    "fs.search was replaced by a newer search",
                ),
            }
        }))
    }
}

fn outside(field: &str, value: &str) -> Outcome {
    let message =
        format!("{field} {value:?} must be relative to the project root and outside .git");
    Outcome::error(ErrorCode::InvalidRequest, message)
}

/// The Files view never shows git's own files (SPEC §12A tree hides `.git`).
fn in_git_dir(path: &str) -> bool {
    path.split('/')
        .any(|part| part.eq_ignore_ascii_case(".git"))
}
