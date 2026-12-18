use mdeditor_lib::files;
use mdeditor_lib::sync::{self, SyncOutcome};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn tmpdir(tag: &str) -> PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("mdeditor-test-{tag}-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

struct Fixture {
    base: PathBuf,
    remote: PathBuf,
    local: PathBuf,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let base = tmpdir(tag);
        let remote = base.join("remote.git");
        let local = base.join("local");
        let remote_s = remote.to_string_lossy().to_string();
        assert!(Command::new("git").args(["init", "--bare", "-b", "main", &remote_s]).output().unwrap().status.success());
        assert!(Command::new("git").args(["clone", &remote_s, &local.to_string_lossy()]).output().unwrap().status.success());
        git(&local, &["config", "user.name", "tester"]);
        git(&local, &["config", "user.email", "tester@example.com"]);
        Fixture { base, remote, local }
    }

    fn clone(&self, name: &str) -> PathBuf {
        let dir = self.base.join(name);
        let out = Command::new("git")
            .args(["clone", &self.remote.to_string_lossy(), &dir.to_string_lossy()])
            .output()
            .unwrap();
        assert!(out.status.success());
        git(&dir, &["config", "user.name", "other"]);
        git(&dir, &["config", "user.email", "other@example.com"]);
        dir
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

#[test]
fn path_guard_rejects_escape_and_dotfiles() {
    let root = Path::new("E:/notes");
    assert!(files::resolve(root, "a/b.md").is_ok());
    assert!(files::resolve(root, "../a.md").is_err());
    assert!(files::resolve(root, "a/../../b.md").is_err());
    assert!(files::resolve(root, ".git/config").is_err());
    assert!(files::resolve(root, "a/.hidden.md").is_err());
    assert!(files::resolve(root, "").is_err());
    assert!(files::resolve(root, "/abs.md").is_err());
    assert!(files::resolve(root, "C:/abs.md").is_err());
    assert!(files::resolve(root, "a\\..\\b.md").is_err());
}

#[test]
fn file_crud_and_tree_only_list_markdown() {
    let root = tmpdir("files");
    fs::write(root.join("note.txt"), "x").unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    assert!(files::write_file(&root, "readme.md", "# Hi").is_ok());
    assert!(files::create_file(&root, "dir/sub.md").is_ok());
    assert!(files::create_file(&root, "dir/sub.md").is_err());
    assert!(files::create_file(&root, "bad.txt").is_err());
    assert_eq!(files::read_file(&root, "readme.md").unwrap(), "# Hi");
    assert!(files::read_file(&root, "note.txt").is_err());
    assert!(files::write_file(&root, "../escape.md", "x").is_err());

    let tree = files::list_tree(&root);
    let labels: Vec<&str> = tree.iter().map(|n| n.label.as_str()).collect();
    assert_eq!(labels, vec!["dir", "readme.md"]);
    assert_eq!(tree[0].children.as_ref().unwrap()[0].value, "dir/sub.md");

    assert!(files::rename_path(&root, "readme.md", "docs/renamed.md").is_ok());
    assert!(files::read_file(&root, "readme.md").is_err());
    assert_eq!(files::read_file(&root, "docs/renamed.md").unwrap(), "# Hi");
    assert!(files::delete_path(&root, "docs").is_ok());
    assert!(!root.join("docs").exists());
    // images folders (pasted images) are hidden from the tree
    fs::create_dir_all(root.join("images")).unwrap();
    fs::write(root.join("images/pic.png"), "x").unwrap();
    assert!(!files::list_tree(&root).iter().any(|n| n.label.eq_ignore_ascii_case("images")));
    // atomic write must not leave temp files behind
    assert!(files::write_file(&root, "a.md", "one").is_ok());
    assert!(files::write_file(&root, "a.md", "two").is_ok());
    assert!(!root.join(".a.md.tmp").exists());

    // empty folders are listed and folders can be created / renamed without .md
    assert!(files::create_folder(&root, "文档/日报").is_ok());
    assert!(files::create_folder(&root, "文档/日报").is_err());
    assert!(files::create_folder(&root, "../bad").is_err());
    let tree = files::list_tree(&root);
    assert!(tree.iter().any(|n| n.label == "文档" && n.dir));
    assert!(files::rename_path(&root, "文档", "资料").is_ok());
    assert!(files::read_file(&root, "a.md").is_ok());
    assert!(!root.join("文档").exists());

    // images are stored next to the doc in images/ and base64 data is decoded
    let b64 = "iVBORw0KGgo="; // 8 bytes of a PNG header
    let rel = files::save_image(&root, "a.md", "pic-1.png", b64).unwrap();
    assert_eq!(rel, "images/pic-1.png");
    assert_eq!(fs::read(root.join("images/pic-1.png")).unwrap(), vec![0x89u8, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
    assert!(files::save_image(&root, "a.md", "../evil.png", b64).is_err());
    assert!(files::save_image(&root, "a.md", "x.exe", b64).is_err());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn sync_commits_pushes_and_pulls() {
    let fx = Fixture::new("sync");
    assert!(files::write_file(&fx.local, "a.md", "hello").is_ok());
    assert_eq!(sync::sync_once(&fx.local), SyncOutcome::Synced);

    let other = fx.clone("other");
    assert_eq!(fs::read_to_string(other.join("a.md")).unwrap(), "hello");

    // remote change + local change on another file -> both survive
    fs::write(other.join("a.md"), "from other").unwrap();
    git(&other, &["add", "-A"]);
    git(&other, &["commit", "-m", "remote change"]);
    git(&other, &["push"]);
    files::write_file(&fx.local, "b.md", "local b").unwrap();
    assert_eq!(sync::sync_once(&fx.local), SyncOutcome::Synced);
    assert_eq!(fs::read_to_string(fx.local.join("a.md")).unwrap(), "from other");
    assert_eq!(fs::read_to_string(fx.local.join("b.md")).unwrap(), "local b");
}

#[test]
fn sync_handles_new_local_repo_with_empty_remote() {
    let base = tmpdir("emptyremote");
    let remote = base.join("remote.git");
    let local = base.join("local");
    assert!(Command::new("git").args(["init", "--bare", "-b", "main", &remote.to_string_lossy()]).output().unwrap().status.success());
    fs::create_dir_all(&local).unwrap();
    git(&local, &["init", "-b", "main"]);
    sync::set_remote(&local, &remote.to_string_lossy()).unwrap();
    files::write_file(&local, "n.md", "note").unwrap();
    assert_eq!(sync::sync_once(&local), SyncOutcome::Synced);
    assert_eq!(sync::sync_once(&local), SyncOutcome::Synced);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn conflict_keeps_local_commit_and_aborts_rebase() {
    let fx = Fixture::new("conflict");
    files::write_file(&fx.local, "a.md", "base").unwrap();
    assert_eq!(sync::sync_once(&fx.local), SyncOutcome::Synced);

    let other = fx.clone("other");
    fs::write(other.join("a.md"), "remote version").unwrap();
    git(&other, &["add", "-A"]);
    git(&other, &["commit", "-m", "remote edit"]);
    git(&other, &["push"]);

    files::write_file(&fx.local, "a.md", "local version").unwrap();
    let outcome = sync::sync_once(&fx.local);
    assert!(matches!(outcome, SyncOutcome::Conflict(_)), "got {outcome:?}");

    // no rebase left behind, working tree clean, local commit preserved
    assert!(!fx.local.join(".git/rebase-merge").exists());
    assert!(!fx.local.join(".git/rebase-apply").exists());
    assert_eq!(git(&fx.local, &["status", "--porcelain"]), "");
    assert_eq!(fs::read_to_string(fx.local.join("a.md")).unwrap(), "local version");
    assert_eq!(git(&fx.local, &["log", "-1", "--pretty=%s"]).contains("notes: auto sync"), true);
}

#[test]
fn repo_without_remote_is_local_only() {
    let base = tmpdir("localonly");
    let repo = base.join("repo");
    fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-b", "main"]);
    git(&repo, &["config", "user.name", "t"]);
    git(&repo, &["config", "user.email", "t@example.com"]);
    files::write_file(&repo, "a.md", "x").unwrap();
    assert_eq!(sync::sync_once(&repo), SyncOutcome::LocalOnly);
    // second run with nothing to commit also succeeds
    assert_eq!(sync::sync_once(&repo), SyncOutcome::LocalOnly);
    let _ = fs::remove_dir_all(&base);
}
