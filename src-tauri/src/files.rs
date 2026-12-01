use crate::engine::{is_reparse_point, move_no_replace};
use anyhow::{anyhow, bail, Context, Result};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

pub fn transfer(files: &[PathBuf], folder: &Path, move_originals: bool) -> Result<Vec<PathBuf>> {
    if files.is_empty() {
        bail!("Choose at least one file.");
    }
    if !folder.is_absolute() || !folder.is_dir() {
        bail!("Choose an existing destination folder.");
    }
    let folder = fs::canonicalize(folder)?;
    let mut names = HashSet::new();
    let mut plan = Vec::new();
    for source in files {
        let meta = fs::symlink_metadata(source)?;
        if !move_originals && is_reparse_point(&meta) {
            bail!("Copying links and junctions is not supported.");
        }
        let name = source
            .file_name()
            .ok_or_else(|| anyhow!("Choose files or folders with valid names."))?;
        let target = folder.join(name);
        let name = if cfg!(windows) {
            name.to_string_lossy().to_lowercase()
        } else {
            name.to_string_lossy().into_owned()
        };
        if !names.insert(name) || fs::symlink_metadata(&target).is_ok() {
            bail!("A destination already exists: {}", target.display());
        }
        let canonical = fs::canonicalize(source)?;
        if meta.is_dir() && nested(&folder, &canonical) {
            bail!("A folder cannot be placed inside itself.");
        }
        plan.push((source.clone(), target, meta.is_dir(), canonical));
    }
    if move_originals
        && plan.iter().any(|(source, _, _, canonical)| {
            plan.iter().any(|(parent, _, directory, original)| {
                *directory && source != parent && nested(canonical, original)
            })
        })
    {
        bail!("Choose a folder or its contents for a move.");
    }
    let mut completed: Vec<(PathBuf, PathBuf, bool)> = Vec::new();
    let stage = if move_originals {
        None
    } else {
        Some(
            tempfile::Builder::new()
                .prefix(".shiftdrag-copy-")
                .tempdir_in(&folder)?,
        )
    };
    if let Some(stage) = &stage {
        for (index, (source, _, _, _)) in plan.iter().enumerate() {
            copy_tree(source, &stage.path().join(index.to_string()))?;
        }
    }
    for (index, (source, target, directory, _)) in plan.into_iter().enumerate() {
        let staged = stage
            .as_ref()
            .map(|stage| stage.path().join(index.to_string()));
        if let Err(error) =
            move_no_replace(staged.as_deref().unwrap_or(&source), &target, directory)
        {
            let mut rollback_errors = Vec::new();
            for (from, to, is_dir) in completed.iter().rev() {
                let restore = if move_originals {
                    move_no_replace(to, from, *is_dir)
                } else if *is_dir {
                    fs::remove_dir_all(to)
                } else {
                    fs::remove_file(to)
                };
                if let Err(error) = restore {
                    rollback_errors.push(format!("{} ({error})", to.display()));
                }
            }
            let context = if rollback_errors.is_empty() {
                format!("Could not transfer {}", source.display())
            } else {
                format!(
                    "Could not transfer {}. These items remain at the destination: {}",
                    source.display(),
                    rollback_errors.join(", ")
                )
            };
            return Err(error).context(context);
        }
        completed.push((source, target, directory));
    }
    Ok(completed.into_iter().map(|(_, target, _)| target).collect())
}

fn nested(path: &Path, parent: &Path) -> bool {
    if cfg!(windows) {
        path.components().zip(parent.components()).all(|(a, b)| {
            a.as_os_str().to_string_lossy().to_lowercase()
                == b.as_os_str().to_string_lossy().to_lowercase()
        }) && path.components().count() >= parent.components().count()
    } else {
        path.starts_with(parent)
    }
}

fn copy_tree(source: &Path, target: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(source)?;
    if is_reparse_point(&meta) {
        bail!(
            "Copying links and junctions is not supported: {}",
            source.display()
        );
    }
    if meta.is_dir() {
        fs::create_dir(target)?;
        for child in fs::read_dir(source)? {
            let child = child?;
            copy_tree(&child.path(), &target.join(child.file_name()))?;
        }
    } else {
        fs::copy(source, target)?;
    }
    Ok(())
}
