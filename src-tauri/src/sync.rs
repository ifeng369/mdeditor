use std::path::Path;
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, PartialEq)]
pub enum SyncOutcome {
    Synced,
    LocalOnly,
    Conflict(String),
    Failed(String),
}

fn git(root: &Path, args: &[&str]) -> std::io::Result<Output> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root).args(args).env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.output()
}

fn out_text(o: &Output) -> String {
    let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
    if err.is_empty() {
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    } else {
        err
    }
}

fn ok(root: &Path, args: &[&str]) -> bool {
    git(root, args).map(|o| o.status.success()).unwrap_or(false)
}

fn run(root: &Path, args: &[&str]) -> Result<Output, String> {
    match git(root, args) {
        Ok(o) if o.status.success() => Ok(o),
        Ok(o) => Err(out_text(&o)),
        Err(e) => Err(format!("无法执行 git: {e}")),
    }
}

pub fn is_repo(root: &Path) -> bool {
    root.is_dir() && ok(root, &["rev-parse", "--is-inside-work-tree"])
}

pub fn clone_repo(url: &str, root: &Path) -> Result<(), String> {
    let mut cmd = Command::new("git");
    cmd.args(["clone", url]).arg(root).env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let o = cmd.output().map_err(|e| format!("无法执行 git: {e}"))?;
    if o.status.success() {
        Ok(())
    } else {
        Err(format!("克隆失败: {}", out_text(&o)))
    }
}

pub fn remote_url(root: &Path) -> Option<String> {
    let o = git(root, &["remote", "get-url", "origin"]).ok()?;
    if !o.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

pub fn set_remote(root: &Path, url: &str) -> Result<(), String> {
    let has_origin = ok(root, &["remote", "get-url", "origin"]);
    let args: &[&str] = if has_origin {
        &["remote", "set-url", "origin", url]
    } else {
        &["remote", "add", "origin", url]
    };
    run(root, args).map(|_| ()).map_err(|e| format!("设置远端失败: {e}"))
}

fn has_config(root: &Path, key: &str) -> bool {
    git(root, &["config", key])
        .map(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false)
}

/// Commit, pull --rebase, push. Never leaves a half-finished rebase behind.
pub fn sync_once(root: &Path) -> SyncOutcome {
    if !is_repo(root) {
        return SyncOutcome::Failed("当前目录不是 git 仓库".into());
    }
    if let Err(e) = run(root, &["add", "-A"]) {
        return SyncOutcome::Failed(format!("暂存失败: {e}"));
    }

    let status = match git(root, &["status", "--porcelain"]) {
        Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
        Err(e) => return SyncOutcome::Failed(format!("无法执行 git: {e}")),
    };
    if !status.trim().is_empty() {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let msg = format!("notes: auto sync {ts}");
        let mut args: Vec<&str> = Vec::new();
        if !has_config(root, "user.name") {
            args.extend(["-c", "user.name=mdeditor"]);
        }
        if !has_config(root, "user.email") {
            args.extend(["-c", "user.email=mdeditor@localhost"]);
        }
        args.extend(["commit", "-m", &msg]);
        if let Err(e) = run(root, &args) {
            return SyncOutcome::Failed(format!("提交失败: {e}"));
        }
    }

    let remotes = match git(root, &["remote"]) {
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        Err(e) => return SyncOutcome::Failed(format!("无法执行 git: {e}")),
    };
    if remotes.is_empty() {
        return SyncOutcome::LocalOnly;
    }

    let branch = match run(root, &["rev-parse", "--abbrev-ref", "HEAD"]) {
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        Err(e) => return SyncOutcome::Failed(format!("读取分支失败: {e}")),
    };
    if branch == "HEAD" || branch.is_empty() {
        return SyncOutcome::Failed("当前处于分离 HEAD 状态".into());
    }

    let has_upstream = ok(root, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"]);
    if has_upstream {
        if let Err(e) = run(root, &["pull", "--rebase", "--autostash"]) {
            return handle_pull_fail(root, &e);
        }
    } else {
        let _ = git(root, &["fetch", "origin"]);
        let remote_ref = format!("origin/{branch}");
        if ok(root, &["rev-parse", "--verify", "--quiet", &remote_ref]) {
            if let Err(e) = run(root, &["pull", "--rebase", "--autostash", "origin", &branch]) {
                return handle_pull_fail(root, &e);
            }
        }
    }

    let push_args: &[&str] = if has_upstream {
        &["push"]
    } else {
        &["push", "-u", "origin", "HEAD"]
    };
    if let Err(e) = run(root, push_args) {
        return SyncOutcome::Failed(format!("推送失败: {e}"));
    }
    SyncOutcome::Synced
}

fn handle_pull_fail(root: &Path, err: &str) -> SyncOutcome {
    // A failed rebase leaves a rebase directory; aborting restores the local commit.
    if ok(root, &["rebase", "--abort"]) {
        SyncOutcome::Conflict(format!(
            "远端与本地冲突，已保留本地提交并暂停同步，请在笔记目录用 git 解决后点“重试”。({})",
            err.lines().next().unwrap_or("")
        ))
    } else {
        SyncOutcome::Failed(format!("拉取失败: {err}"))
    }
}
