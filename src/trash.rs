//! Soft delete for the capture history.
//!
//! Deleting a screenshot used to be final: one click on "Delete selected" and
//! forty files were gone. Every product that asks a user to trust it with
//! their files (Gmail, Photos, Finder) makes a delete recoverable instead, so
//! PinSight moves files into a trash folder and offers an Undo in the toast.
//!
//! The folder lives under the app data directory rather than next to the
//! captures, so pointing `save_dir` somewhere else never sweeps trashed files
//! back into the gallery. Entries older than [`PRUNE_AGE`] are dropped at
//! startup: it is a safety net for the next few minutes, not a second gallery.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How long a trashed capture stays recoverable before it is pruned.
pub const PRUNE_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Move `path` into `dir`, keeping its file name. Returns the new location.
///
/// A name clash gets a `-1`, `-2` … suffix instead of overwriting the older
/// trashed file, so two captures with the same name cannot destroy each other.
pub fn move_to_trash(path: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let target = free_slot(dir, file_name(path));
    // `rename` is atomic on one volume; across volumes (save_dir on another
    // drive) it fails, so fall back to copy + remove.
    match std::fs::rename(path, &target) {
        Ok(()) => Ok(target),
        Err(_) => {
            std::fs::copy(path, &target)?;
            std::fs::remove_file(path)?;
            Ok(target)
        }
    }
}

/// Put a trashed file back where it came from. Returns its restored path.
///
/// The original folder is recreated when missing (the user may have deleted
/// it in between) and an occupied name falls back to a free one.
pub fn restore(trash_path: &Path, original: &Path) -> std::io::Result<PathBuf> {
    let parent = original.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let target = if original.exists() {
        free_slot(parent, file_name(original))
    } else {
        original.to_path_buf()
    };
    match std::fs::rename(trash_path, &target) {
        Ok(()) => Ok(target),
        Err(_) => {
            std::fs::copy(trash_path, &target)?;
            std::fs::remove_file(trash_path)?;
            Ok(target)
        }
    }
}

/// Drop trashed entries older than `max_age`. Returns how many were removed.
///
/// Called once at startup so the folder cannot grow without limit; anything
/// unreadable is left alone rather than guessed at.
pub fn prune(dir: &Path, max_age: Duration) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(modified) = entry.metadata().and_then(|m| m.modified()) else {
            continue;
        };
        let Ok(age) = now.duration_since(modified) else {
            continue;
        };
        if age > max_age && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "capture".to_string())
}

/// First non-existing `dir/name`, `dir/name-1`, `dir/name-2` …
fn free_slot(dir: &Path, name: String) -> PathBuf {
    let candidate = dir.join(&name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(index) if index > 0 => (name[..index].to_string(), name[index..].to_string()),
        _ => (name.clone(), String::new()),
    };
    for n in 1..10_000u32 {
        let candidate = dir.join(format!("{stem}-{n}{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(name)
}

/// Where trashed captures live: `data_dir/trash`.
///
/// Kept out of `save_dir` so the gallery never lists a trashed file and
/// changing the save folder cannot resurrect one.
pub fn dir() -> PathBuf {
    crate::config::paths().data_dir.join("trash")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ps-trash-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn delete_then_undo_brings_the_file_back() {
        let root = tmp("roundtrip");
        let keep = root.join("keep");
        let bin = root.join("trash");
        std::fs::create_dir_all(&keep).unwrap();
        let file = keep.join("shot.png");
        std::fs::write(&file, b"pixels").unwrap();

        let parked = move_to_trash(&file, &bin).unwrap();
        assert!(!file.exists(), "source is gone after the delete");
        assert!(parked.exists(), "the bytes live in the trash");
        assert_eq!(std::fs::read(&parked).unwrap(), b"pixels");

        let back = restore(&parked, &file).unwrap();
        assert_eq!(back, file);
        assert!(file.exists(), "undo puts it back where it was");
        assert!(!parked.exists(), "and leaves nothing behind in the trash");
    }

    #[test]
    fn a_name_clash_never_overwrites_the_earlier_file() {
        let root = tmp("clash");
        let bin = root.join("trash");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("shot.png"), b"old").unwrap();

        let src = root.join("shot.png");
        std::fs::write(&src, b"new").unwrap();
        let parked = move_to_trash(&src, &bin).unwrap();

        assert_ne!(parked, bin.join("shot.png"));
        assert_eq!(std::fs::read(bin.join("shot.png")).unwrap(), b"old");
        assert_eq!(std::fs::read(&parked).unwrap(), b"new");
    }

    #[test]
    fn undo_restores_into_a_recreated_folder() {
        let root = tmp("recreate");
        let bin = root.join("trash");
        let gone_dir = root.join("captures");
        std::fs::create_dir_all(&gone_dir).unwrap();
        let file = gone_dir.join("shot.png");
        std::fs::write(&file, b"x").unwrap();

        let parked = move_to_trash(&file, &bin).unwrap();
        std::fs::remove_dir_all(&gone_dir).unwrap();

        let back = restore(&parked, &file).unwrap();
        assert!(back.exists(), "the folder comes back with the file in it");
    }

    #[test]
    fn prune_drops_only_stale_entries() {
        let dir = tmp("prune");
        let old = dir.join("old.png");
        let fresh = dir.join("fresh.png");
        std::fs::write(&old, b"a").unwrap();
        std::fs::write(&fresh, b"b").unwrap();

        // Age the file by making it a week and a bit old is not portable, so
        // prune with a zero max age: everything is stale, then nothing is.
        assert_eq!(prune(&dir, Duration::from_secs(0)), 2);
        assert!(!old.exists() && !fresh.exists());

        std::fs::write(&fresh, b"b").unwrap();
        assert_eq!(prune(&dir, PRUNE_AGE), 0);
        assert!(fresh.exists());
    }

    #[test]
    fn prune_of_a_missing_folder_is_a_no_op() {
        let root = tmp("missing");
        assert_eq!(prune(&root.join("nope"), PRUNE_AGE), 0);
    }
}
