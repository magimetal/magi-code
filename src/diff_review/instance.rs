use super::*;
use crate::workspaces::runtime::InstanceContext;
use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
};

pub(crate) fn instance_fingerprint(
    context: &InstanceContext,
    cancellation: &AgentCancellation,
) -> Result<(usize, u64), String> {
    let mut count = 0usize;
    let mut hash = DefaultHasher::new();
    let options = ReviewReadOptions::new(cancellation);
    for root in &context.roots {
        if git::root(&root.copy, &options)?.as_ref() != Some(&root.copy) {
            continue;
        }
        let fingerprint = git::change_fingerprint(&root.copy, &options)?;
        count = count.saturating_add(fingerprint.0);
        root.alias.hash(&mut hash);
        fingerprint.hash(&mut hash);
    }
    Ok((count, hash.finish()))
}

pub(crate) fn load_instance_snapshot(
    context: &InstanceContext,
    state: &Path,
    cancellation: &AgentCancellation,
) -> Result<(ReviewSnapshot, (usize, u64)), String> {
    let mut snapshot = ReviewSnapshot {
        root: context.cwd.clone(),
        files: Vec::new(),
        comments: Vec::new(),
    };
    let mut count = 0usize;
    let mut hash = DefaultHasher::new();
    let options = ReviewReadOptions::new(cancellation);
    let mut source_bytes = 0usize;
    for root in &context.roots {
        if git::root(&root.copy, &options)?.as_ref() != Some(&root.copy) {
            continue;
        }
        let mut cache = SnapshotCache::default();
        let mut files = git::files_cached(&root.copy, &options, &mut cache)?;
        let comments = store::load_reanchored(state, &root.copy, &mut files, &options)?;
        source_bytes = source_bytes.saturating_add(
            files
                .iter()
                .map(|file| file.original.len().saturating_add(file.current.len()))
                .sum::<usize>(),
        );
        if snapshot.files.len().saturating_add(files.len()) > MAX_FILES
            || source_bytes > MAX_TOTAL_SOURCE
        {
            return Err("Mapped-root review exceeds combined file/source limits".into());
        }
        count = count.saturating_add(cache.fingerprint.0);
        root.alias.hash(&mut hash);
        cache.fingerprint.hash(&mut hash);
        for mut file in files {
            file.path = format!("{}/{}", root.alias, file.path);
            snapshot.files.push(file);
        }
        for mut comment in comments {
            comment.path = format!("{}/{}", root.alias, comment.path);
            comment.id = format!("{}/{}", root.alias, comment.id);
            snapshot.comments.push(comment);
        }
    }
    cancellation.check().map_err(|error| error.to_string())?;
    Ok((snapshot, (count, hash.finish())))
}

pub(crate) fn save_instance_comment(
    context: &InstanceContext,
    state: &Path,
    change: CommentChange,
    cancellation: &AgentCancellation,
) -> Result<(), String> {
    let (qualified, change) = match change {
        CommentChange::Save {
            id,
            path,
            side,
            line,
            text,
            anchor,
        } => {
            let (alias, path) = path
                .split_once('/')
                .ok_or("comment path has no root alias")?;
            let id = id
                .map(|id| {
                    id.strip_prefix(&format!("{alias}/"))
                        .map(str::to_owned)
                        .ok_or("comment belongs to another root")
                })
                .transpose()?;
            (
                alias.to_owned(),
                CommentChange::Save {
                    id,
                    path: path.to_owned(),
                    side,
                    line,
                    text,
                    anchor,
                },
            )
        }
        CommentChange::Delete(id) => {
            let (alias, id) = id.split_once('/').ok_or("comment has no root alias")?;
            (alias.to_owned(), CommentChange::Delete(id.to_owned()))
        }
        CommentChange::Resolve { id, resolved } => {
            let (alias, id) = id.split_once('/').ok_or("comment has no root alias")?;
            (
                alias.to_owned(),
                CommentChange::Resolve {
                    id: id.to_owned(),
                    resolved,
                },
            )
        }
    };
    let root = context
        .roots
        .iter()
        .find(|root| root.alias == qualified)
        .ok_or("unknown comment root alias")?;
    store::save(
        state,
        &root.copy,
        change,
        &ReviewReadOptions::new(cancellation),
    )
}

pub(crate) fn comments_context(
    context: &InstanceContext,
    state: &Path,
    cancellation: &AgentCancellation,
) -> Result<String, String> {
    let options = ReviewReadOptions::new(cancellation);
    let mut text = String::new();
    for root in &context.roots {
        if git::root(&root.copy, &options)?.as_ref() != Some(&root.copy) {
            continue;
        }
        let comments = render_comments_context(&root.copy, state, &options)?;
        if !comments.is_empty() {
            text.push_str(&format!("Root: {}\n{comments}\n", root.alias));
        }
        if text.len() > MAX_CONTEXT {
            break;
        }
    }
    Ok(bound_context(text))
}
