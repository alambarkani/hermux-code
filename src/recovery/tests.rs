use std::fs;
use std::path::Path;

use super::*;
use crate::editor::document::{Edit, EditKind};
use crate::editor::text_encoding::TextEncoding;
use crate::editor::text_file::LineEnding;

fn edited(text: &str) -> Document {
    let mut document = Document::untitled(1);
    document.apply(vec![Edit::new(0..0, text)], EditKind::Other, None);
    document
}

fn restored(folder: &Path) -> Vec<String> {
    let backups = UnsavedWork::new(folder.to_path_buf()).find_leftovers().backups;
    backups.iter().map(|backup| backup.text.to_string()).collect()
}

#[test]
fn backups_survive_a_crash_with_everything_that_belongs_to_them() {
    let parent = tempfile::tempdir().unwrap();
    let mut document = edited("a \"quoted\"\n\u{1f600}\t\u{7}");
    document.set_path("C:/folder/a.txt".into());
    document.format = FileFormat { line_ending: LineEnding::Lf, encoding: TextEncoding::Utf16Be, has_bom: true };
    document.modified_on_disk = Some(std::time::SystemTime::now());
    let mut work = UnsavedWork::new(parent.path().to_path_buf());
    work.update([(1, &document)].into_iter()).unwrap();
    drop(work);
    let backups = UnsavedWork::new(parent.path().to_path_buf()).find_leftovers().backups;
    assert_eq!(backups, [Backup::of(&document)]);
}

#[test]
fn backups_of_version_0_9_are_read_as_utf8() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("1-1");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("lock"), "").unwrap();
    let written_by_0_9 = r#"{"path":"C:/a.txt","format":{"line_ending":"CrLf","has_bom":true},
        "modifiedOnDisk":{"secs_since_epoch":1,"nanos_since_epoch":0},"cursor":1,"text":"caf\u00e9"}"#;
    fs::write(folder.join("1.json"), written_by_0_9).unwrap();
    let leftovers = UnsavedWork::new(parent.path().to_path_buf()).find_leftovers();
    let [backup] = leftovers.backups.as_slice() else { panic!("{:?}", leftovers.unreadable) };
    let format = FileFormat { line_ending: LineEnding::CrLf, encoding: TextEncoding::Utf8, has_bom: true };
    assert_eq!((backup.format, backup.chosen_encoding, backup.text.to_string()), (format, None, "caf\u{e9}".to_owned()));
}

#[test]
fn other_running_programs_keep_their_backups() {
    let parent = tempfile::tempdir().unwrap();
    let document = edited("text");
    let mut work = UnsavedWork::new(parent.path().to_path_buf());
    work.write_changes([(1, &document)].into_iter()).unwrap();
    assert_eq!(restored(parent.path()), Vec::<String>::new());
    drop(work);
    assert_eq!(restored(parent.path()), ["text"]);
}

#[test]
fn saved_and_discarded_work_is_not_kept() {
    let parent = tempfile::tempdir().unwrap();
    let (mut first, second) = (edited("first"), edited("second"));
    let mut work = UnsavedWork::new(parent.path().to_path_buf());
    work.write_changes([(1, &first), (2, &second)].into_iter()).unwrap();
    first.mark_saved(None);
    work.write_changes([(1, &first), (2, &second)].into_iter()).unwrap();
    drop(work);
    assert_eq!(restored(parent.path()), ["second"]);

    let mut work = UnsavedWork::new(parent.path().to_path_buf());
    work.find_leftovers();
    work.replace_leftovers([(1, &second)].into_iter()).unwrap();
    work.discard();
    assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
}

#[test]
fn leftovers_stay_until_they_are_replaced() {
    let parent = tempfile::tempdir().unwrap();
    let document = edited("text");
    let mut work = UnsavedWork::new(parent.path().to_path_buf());
    work.write_changes([(1, &document)].into_iter()).unwrap();
    drop(work);
    assert_eq!(restored(parent.path()), ["text"]);
    assert_eq!(restored(parent.path()), ["text"], "a crash while restoring loses nothing");

    let mut work = UnsavedWork::new(parent.path().to_path_buf());
    work.find_leftovers();
    work.replace_leftovers([(7, &document)].into_iter()).unwrap();
    drop(work);
    assert_eq!(restored(parent.path()), ["text"], "there is one copy, not two");
}

#[test]
fn unreadable_backups_are_reported_once_and_kept() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("1-1");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("lock"), "").unwrap();
    fs::write(folder.join("1.json"), "{").unwrap();
    let mut work = UnsavedWork::new(parent.path().to_path_buf());
    let kept = folder.join("1.unreadable");
    assert_eq!(work.find_leftovers().unreadable, std::slice::from_ref(&kept));
    work.replace_leftovers(std::iter::empty()).unwrap();
    work.discard();
    assert!(UnsavedWork::new(parent.path().to_path_buf()).find_leftovers().unreadable.is_empty());
    assert!(kept.is_file());
}
