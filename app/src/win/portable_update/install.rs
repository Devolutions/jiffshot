//! Unpacking a portable release and swapping its files into the portable
//! folder. Windows lets a running executable be renamed (not overwritten),
//! so each current file moves into a backup folder on the same volume and
//! the new one takes its place; any failure moves everything back.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

/// More files than a portable release has ever carried.
const MAX_ENTRIES: usize = 64;
/// Larger than any single file in a portable release.
const MAX_FILE: u64 = 512 * 1024 * 1024;

/// The executable every portable release must contain.
pub(crate) const MAIN_EXE: &str = "jiffshot.exe";

/// Whether `name` may be unpacked into the portable folder: a plain file
/// name, no folders, no hidden or reserved-looking names.
pub(crate) fn valid_entry_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4);
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !reserved
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// Unpacks the release zip `archive` into the empty folder `into` and
/// returns the file names, which always include [`MAIN_EXE`].
pub(crate) fn extract(archive: &Path, into: &Path) -> Result<Vec<String>, String> {
    let file = File::open(archive).map_err(|error| format!("Could not open the downloaded update: {error}"))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| format!("The downloaded update is not a valid zip file: {error}"))?;
    if zip.len() > MAX_ENTRIES {
        return Err(format!("The downloaded update has {} files, more than expected.", zip.len()));
    }
    let mut names: Vec<String> = Vec::with_capacity(zip.len());
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|error| format!("Could not read the downloaded update: {error}"))?;
        let name = entry.name().to_owned();
        if entry.is_dir() || !valid_entry_name(&name) {
            return Err(format!("The downloaded update contains an unexpected entry: {name:?}"));
        }
        if names.iter().any(|seen| seen.eq_ignore_ascii_case(&name)) {
            return Err(format!("The downloaded update contains {name} twice."));
        }
        if entry.size() > MAX_FILE {
            return Err(format!("{name} in the downloaded update is too large."));
        }
        let target = into.join(&name);
        let mut out = File::create_new(&target).map_err(|error| format!("Could not unpack {name}: {error}"))?;
        let written = io::copy(&mut (&mut entry).take(MAX_FILE + 1), &mut out)
            .map_err(|error| format!("Could not unpack {name}: {error}"))?;
        if written > MAX_FILE {
            return Err(format!("{name} in the downloaded update is too large."));
        }
        out.sync_all().map_err(|error| format!("Could not unpack {name}: {error}"))?;
        names.push(name);
    }
    if !names.iter().any(|name| name.eq_ignore_ascii_case(MAIN_EXE)) {
        return Err(format!("The downloaded update has no {MAIN_EXE}."));
    }
    Ok(names)
}

/// Moves each of `names` from `staged` into `dir`, first moving the file it
/// replaces (if any) into `backup`. On failure every file is put back and
/// the error says what went wrong (and what could not be put back).
pub(crate) fn replace(dir: &Path, staged: &Path, backup: &Path, names: &[String]) -> Result<(), String> {
    fs::create_dir_all(backup).map_err(|error| format!("Could not prepare {}: {error}", backup.display()))?;
    let mut done: Vec<(&str, bool)> = Vec::with_capacity(names.len());
    for name in names {
        let target = dir.join(name);
        let had_old = match fs::symlink_metadata(&target) {
            Ok(meta) if meta.is_file() => true,
            Ok(_) => {
                let error = format!("{} is not a file", target.display());
                return Err(rollback(dir, staged, backup, &done, error));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => {
                let error = format!("Could not inspect {}: {error}", target.display());
                return Err(rollback(dir, staged, backup, &done, error));
            }
        };
        if had_old {
            if let Err(error) = fs::rename(&target, backup.join(name)) {
                let error = format!("Could not move {} aside: {error}", target.display());
                return Err(rollback(dir, staged, backup, &done, error));
            }
        }
        if let Err(error) = fs::rename(staged.join(name), &target) {
            let mut error = format!("Could not put the new {name} in place: {error}");
            if had_old {
                if let Err(undo) = fs::rename(backup.join(name), &target) {
                    error.push_str(&format!("; could not restore {name}: {undo}"));
                }
            }
            return Err(rollback(dir, staged, backup, &done, error));
        }
        done.push((name, had_old));
    }
    Ok(())
}

/// Puts back the files a finished [`replace`] moved to `backup`, moving the
/// installed `names` to `failed`. Goes through every name even when one
/// fails, and reports what could not be restored.
pub(crate) fn restore(dir: &Path, backup: &Path, failed: &Path, names: &[String]) -> Result<(), String> {
    fs::create_dir_all(failed).map_err(|error| format!("Could not prepare {}: {error}", failed.display()))?;
    let mut problems = Vec::new();
    for name in names.iter().filter(|name| valid_entry_name(name)) {
        let target = dir.join(name);
        if target.is_file() {
            if let Err(error) = fs::rename(&target, failed.join(name)) {
                problems.push(format!("could not remove the new {name}: {error}"));
                continue;
            }
        }
        let old = backup.join(name);
        if old.is_file() {
            if let Err(error) = fs::rename(&old, &target) {
                problems.push(format!("could not restore {name}: {error}"));
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("; "))
    }
}

/// Undoes the moves in `done` (newest first) and returns `error`, extended
/// with anything that could not be restored.
fn rollback(dir: &Path, staged: &Path, backup: &Path, done: &[(&str, bool)], mut error: String) -> String {
    for (name, had_old) in done.iter().rev() {
        let target = dir.join(name);
        if let Err(undo) = fs::rename(&target, staged.join(name)) {
            error.push_str(&format!("; could not remove the new {name}: {undo}"));
            continue;
        }
        if *had_old {
            if let Err(undo) = fs::rename(backup.join(name), &target) {
                error.push_str(&format!("; could not restore {name}: {undo}"));
            }
        }
    }
    error
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> TempDir {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!("jiffshot-update-{tag}-{}-{nanos}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            TempDir(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, data) in entries {
            if name.ends_with('/') {
                zip.add_directory(*name, zip::write::SimpleFileOptions::default()).unwrap();
            } else {
                zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(data).unwrap();
            }
        }
        zip.finish().unwrap();
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn entry_names_must_be_plain_files() {
        for good in ["jiffshot.exe", "jiffshot-cli.exe", "README-portable.txt", "a_b.dll"] {
            assert!(valid_entry_name(good), "{good}");
        }
        for bad in ["", "../jiffshot.exe", "sub/jiffshot.exe", "sub\\a.exe", "C:a.exe", ".hidden", "a.", "CON", "nul.txt", "COM1.dll", "a b.exe", "é.exe"] {
            assert!(!valid_entry_name(bad), "{bad}");
        }
    }

    #[test]
    fn extract_unpacks_a_portable_release() {
        let temp = TempDir::new("extract");
        let archive = temp.0.join("release.zip");
        write_zip(&archive, &[("jiffshot.exe", b"new exe"), ("jiffshot-cli.exe", b"new cli"), ("README-portable.txt", b"readme")]);
        let out = temp.0.join("new");
        fs::create_dir(&out).unwrap();
        let names = extract(&archive, &out).unwrap();
        assert_eq!(names, ["jiffshot.exe", "jiffshot-cli.exe", "README-portable.txt"]);
        assert_eq!(read(&out.join("jiffshot.exe")), "new exe");
    }

    #[test]
    fn extract_rejects_unsafe_or_incomplete_archives() {
        let temp = TempDir::new("reject");
        type Entries<'a> = &'a [(&'a str, &'a [u8])];
        let cases: [(&str, Entries, &str); 4] = [
            ("traversal", &[("jiffshot.exe", b"x"), ("../evil.exe", b"x")], "unexpected entry"),
            ("folder", &[("jiffshot.exe", b"x"), ("sub/", b"")], "unexpected entry"),
            ("duplicate", &[("jiffshot.exe", b"x"), ("JIFFSHOT.EXE", b"x")], "twice"),
            ("no-exe", &[("jiffshot-cli.exe", b"x")], "has no jiffshot.exe"),
        ];
        for (tag, entries, expected) in cases {
            let archive = temp.0.join(format!("{tag}.zip"));
            write_zip(&archive, entries);
            let out = temp.0.join(tag);
            fs::create_dir(&out).unwrap();
            let error = extract(&archive, &out).unwrap_err();
            assert!(error.contains(expected), "{tag}: {error}");
        }
        let not_zip = temp.0.join("not.zip");
        fs::write(&not_zip, b"<html>").unwrap();
        assert!(extract(&not_zip, &temp.0).unwrap_err().contains("not a valid zip"));
    }

    #[test]
    fn replace_swaps_files_and_keeps_the_old_ones() {
        let temp = TempDir::new("replace");
        let (dir, staged, backup) = (temp.0.join("app"), temp.0.join("new"), temp.0.join("old"));
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&staged).unwrap();
        fs::write(dir.join("jiffshot.exe"), "old exe").unwrap();
        fs::write(dir.join("keep.txt"), "untouched").unwrap();
        fs::write(staged.join("jiffshot.exe"), "new exe").unwrap();
        fs::write(staged.join("added.dll"), "added").unwrap();
        let names = vec!["jiffshot.exe".to_owned(), "added.dll".to_owned()];

        replace(&dir, &staged, &backup, &names).unwrap();

        assert_eq!(read(&dir.join("jiffshot.exe")), "new exe");
        assert_eq!(read(&dir.join("added.dll")), "added");
        assert_eq!(read(&dir.join("keep.txt")), "untouched");
        assert_eq!(read(&backup.join("jiffshot.exe")), "old exe");
        assert!(!backup.join("added.dll").exists());
    }

    #[test]
    fn replace_rolls_back_when_a_file_cannot_be_placed() {
        let temp = TempDir::new("rollback");
        let (dir, staged, backup) = (temp.0.join("app"), temp.0.join("new"), temp.0.join("old"));
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&staged).unwrap();
        fs::write(dir.join("jiffshot.exe"), "old exe").unwrap();
        fs::write(dir.join("jiffshot-cli.exe"), "old cli").unwrap();
        fs::write(staged.join("jiffshot.exe"), "new exe").unwrap();
        // jiffshot-cli.exe is listed but missing from the staged files.
        let names = vec!["jiffshot.exe".to_owned(), "jiffshot-cli.exe".to_owned()];

        let error = replace(&dir, &staged, &backup, &names).unwrap_err();

        assert!(error.contains("jiffshot-cli.exe"), "{error}");
        assert_eq!(read(&dir.join("jiffshot.exe")), "old exe");
        assert_eq!(read(&dir.join("jiffshot-cli.exe")), "old cli");
        assert_eq!(read(&staged.join("jiffshot.exe")), "new exe");
    }

    #[test]
    fn restore_undoes_a_finished_replace() {
        let temp = TempDir::new("restore");
        let (dir, staged, backup, failed) =
            (temp.0.join("app"), temp.0.join("new"), temp.0.join("old"), temp.0.join("failed"));
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&staged).unwrap();
        fs::write(dir.join("jiffshot.exe"), "old exe").unwrap();
        fs::write(staged.join("jiffshot.exe"), "new exe").unwrap();
        fs::write(staged.join("added.dll"), "added").unwrap();
        let names = vec!["jiffshot.exe".to_owned(), "added.dll".to_owned(), "..\\escape".to_owned()];
        replace(&dir, &staged, &backup, &names[..2]).unwrap();

        restore(&dir, &backup, &failed, &names).unwrap();

        assert_eq!(read(&dir.join("jiffshot.exe")), "old exe");
        assert!(!dir.join("added.dll").exists());
        assert_eq!(read(&failed.join("jiffshot.exe")), "new exe");
        assert_eq!(read(&failed.join("added.dll")), "added");
    }

    #[test]
    fn replace_refuses_to_replace_a_folder() {
        let temp = TempDir::new("folder");
        let (dir, staged, backup) = (temp.0.join("app"), temp.0.join("new"), temp.0.join("old"));
        fs::create_dir_all(dir.join("jiffshot-cli.exe")).unwrap();
        fs::create_dir_all(&staged).unwrap();
        fs::write(dir.join("jiffshot.exe"), "old exe").unwrap();
        fs::write(staged.join("jiffshot.exe"), "new exe").unwrap();
        fs::write(staged.join("jiffshot-cli.exe"), "new cli").unwrap();
        let names = vec!["jiffshot.exe".to_owned(), "jiffshot-cli.exe".to_owned()];

        assert!(replace(&dir, &staged, &backup, &names).unwrap_err().contains("not a file"));
        assert_eq!(read(&dir.join("jiffshot.exe")), "old exe");
        assert!(dir.join("jiffshot-cli.exe").is_dir());
    }
}
