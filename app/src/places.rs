//! The files of the repositories sessions are open in, by name: what makes a link of a file Claude
//! names without its folder. One list for each repository, whatever the sessions in it, read in the
//! background.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::*;
use k0_engine::links::RepoFiles;

/// The lists read so far. Set only when one of them changes.
#[derive(Default)]
pub struct Known(HashMap<PathBuf, Arc<RepoFiles>>);

impl Global for Known {}

/// The repositories being read now, and those asked for again meanwhile.
#[derive(Default)]
struct Reading {
    now: HashSet<PathBuf>,
    again: HashSet<PathBuf>,
}

impl Global for Reading {}

fn root_of(cwd: &Path) -> Option<PathBuf> {
    cwd.ancestors().find(|d| d.join(".git").exists()).map(Path::to_path_buf)
}

/// The files of the repository of a folder, once they have been read.
pub fn of(cwd: &Path, cx: &App) -> Option<Arc<RepoFiles>> {
    cx.try_global::<Known>()?.0.get(&root_of(cwd)?).cloned()
}

/// Reads them if nobody has yet.
pub fn look_once(cwd: &Path, cx: &mut App) {
    if let Some(root) = root_of(cwd)
        && !cx.try_global::<Known>().is_some_and(|k| k.0.contains_key(&root))
        && !cx.default_global::<Reading>().now.contains(&root)
    {
        read(root, cx);
    }
}

/// Reads them again: something may have changed.
pub fn look(cwd: &Path, cx: &mut App) {
    if let Some(root) = root_of(cwd) {
        read(root, cx);
    }
}

fn read(root: PathBuf, cx: &mut App) {
    let reading = cx.default_global::<Reading>();
    if !reading.now.insert(root.clone()) {
        reading.again.insert(root);
        return;
    }
    let looking = cx.background_executor().spawn({
        let root = root.clone();
        async move { RepoFiles::new(root.clone(), k0_engine::commands::files(&root)) }
    });
    cx.spawn(async move |cx| {
        let files = looking.await;
        cx.update(|cx| {
            let reading = cx.default_global::<Reading>();
            reading.now.remove(&root);
            let again = reading.again.remove(&root);
            let known = cx.try_global::<Known>().map(|k| k.0.clone()).unwrap_or_default();
            if known.get(&root).is_none_or(|was| **was != files) {
                let mut known = known;
                known.insert(root.clone(), Arc::new(files));
                cx.set_global(Known(known));
            }
            if again {
                read(root, cx);
            }
        });
    })
    .detach();
}
