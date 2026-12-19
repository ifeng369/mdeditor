use mdeditor_lib::files;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn tmpdir(tag: &str) -> PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("mdeditor-files-test-{tag}-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn move_file_into_folder_and_root() {
    let root = tmpdir("move");
    fs::write(root.join("a.md"), "hello").unwrap();
    fs::create_dir_all(root.join("docs/sub")).unwrap();

    let moved = files::move_path(&root, "a.md", "docs").unwrap();
    assert_eq!(moved, "docs/a.md");
    assert!(!root.join("a.md").exists());
    assert!(root.join("docs/a.md").exists());

    let moved = files::move_path(&root, "docs/a.md", "").unwrap();
    assert_eq!(moved, "a.md");
    assert!(root.join("a.md").exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn move_rejects_invalid_targets() {
    let root = tmpdir("invalid");
    fs::write(root.join("a.md"), "x").unwrap();
    fs::create_dir_all(root.join("dir/sub")).unwrap();

    assert!(files::move_path(&root, "a.md", "dir/sub").is_ok());
    // Same folder again
    assert!(files::move_path(&root, "dir/sub/a.md", "dir/sub").is_err());
    // Move into own subdirectory
    assert!(files::move_path(&root, "dir", "dir/sub").is_err());
    // Target folder missing
    assert!(files::move_path(&root, "dir/sub/a.md", "missing").is_err());
    // Target is a file
    assert!(files::move_path(&root, "dir/sub/a.md", "dir").is_ok());
    assert!(files::move_path(&root, "dir/a.md", "dir/a.md").is_err());
    // Traversal rejected
    assert!(files::move_path(&root, "dir/a.md", "../escape").is_err());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn move_conflict_when_same_name_exists() {
    let root = tmpdir("conflict");
    fs::write(root.join("a.md"), "1").unwrap();
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::write(root.join("docs/a.md"), "2").unwrap();
    assert!(files::move_path(&root, "a.md", "docs").is_err());
    assert!(root.join("a.md").exists());
    let _ = fs::remove_dir_all(&root);
}
