pub mod files;
pub mod sync;

use files::FileNode;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sync::SyncOutcome;
use tauri::{AppHandle, Emitter, Manager, State};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub workspace: Option<String>,
    pub debounce_ms: u64,
    pub interval_s: u64,
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_url: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            workspace: None,
            debounce_ms: 5000,
            interval_s: 60,
            mode: "wysiwyg".into(),
            repo_url: None,
        }
    }
}

#[derive(Clone, Serialize)]
pub struct SyncStatus {
    pub state: String,
    pub message: String,
    pub last_sync: Option<u64>,
    pub updated_at: u64,
}

#[derive(Clone, Copy)]
enum Msg {
    FileChanged,
    SyncNow,
}

struct AppState {
    config: Arc<Mutex<Config>>,
    status: Arc<Mutex<SyncStatus>>,
    tx: mpsc::Sender<Msg>,
    config_path: PathBuf,
}

fn load_config(path: &PathBuf) -> Config {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_config(path: &PathBuf, config: &Config) -> Result<(), String> {
    let text = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("保存配置失败: {e}"))
}

fn publish(
    app: &AppHandle,
    status: &Arc<Mutex<SyncStatus>>,
    state: &str,
    message: String,
    last_sync: Option<u64>,
) {
    let s = SyncStatus {
        state: state.into(),
        message,
        last_sync,
        updated_at: now_ms(),
    };
    *status.lock().unwrap() = s.clone();
    let _ = app.emit("sync-status", &s);
}

/// Runs one sync. Returns true when sync must stay paused (conflict).
fn run_once(app: &AppHandle, config: &Arc<Mutex<Config>>, status: &Arc<Mutex<SyncStatus>>) -> bool {
    let ws = config.lock().unwrap().workspace.clone();
    let Some(ws) = ws else {
        publish(app, status, "unconfigured", "尚未设置笔记目录".into(), None);
        return false;
    };
    let root = PathBuf::from(&ws);
    if !root.is_dir() {
        publish(app, status, "error", format!("笔记目录不存在: {ws}"), None);
        return false;
    }
    let prev_last = status.lock().unwrap().last_sync;
    publish(app, status, "syncing", "正在同步…".into(), prev_last);
    if !sync::is_repo(&root) {
        publish(
            app,
            status,
            "local",
            "未连接 GitHub，仅本地保存".into(),
            Some(now_ms()),
        );
        return false;
    }
    match sync::sync_once(&root) {
        SyncOutcome::Synced => {
            publish(app, status, "synced", "已同步".into(), Some(now_ms()));
            false
        }
        SyncOutcome::LocalOnly => {
            publish(
                app,
                status,
                "local",
                "仓库未配置远端，仅本地提交".into(),
                Some(now_ms()),
            );
            false
        }
        SyncOutcome::Conflict(msg) => {
            publish(app, status, "conflict", msg, prev_last);
            true
        }
        SyncOutcome::Failed(msg) => {
            publish(app, status, "error", msg, prev_last);
            false
        }
    }
}

fn sync_worker(
    app: AppHandle,
    config: Arc<Mutex<Config>>,
    status: Arc<Mutex<SyncStatus>>,
    rx: mpsc::Receiver<Msg>,
) {
    let mut paused = false;
    let mut next_periodic = Instant::now();
    let mut pending: Option<Instant> = None;
    loop {
        let (debounce, interval) = {
            let c = config.lock().unwrap();
            (
                Duration::from_millis(c.debounce_ms),
                Duration::from_secs(c.interval_s.max(5)),
            )
        };
        let now = Instant::now();
        let mut deadline = next_periodic;
        if let Some(p) = pending {
            if p < deadline {
                deadline = p;
            }
        }
        let timeout = deadline.saturating_duration_since(now);
        match rx.recv_timeout(timeout) {
            Ok(Msg::FileChanged) => {
                if !paused {
                    pending = Some(Instant::now() + debounce);
                }
            }
            Ok(Msg::SyncNow) => {
                paused = false;
                pending = Some(Instant::now());
                next_periodic = Instant::now() + interval;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let now = Instant::now();
                if now >= next_periodic {
                    next_periodic = now + interval;
                    pending = None;
                    if !paused && run_once(&app, &config, &status) {
                        paused = true;
                    }
                } else if pending.map(|p| now >= p).unwrap_or(false) {
                    pending = None;
                    if !paused && run_once(&app, &config, &status) {
                        paused = true;
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn workspace(state: &State<AppState>) -> Result<PathBuf, String> {
    state
        .config
        .lock()
        .unwrap()
        .workspace
        .clone()
        .map(PathBuf::from)
        .ok_or_else(|| "请先设置笔记目录".into())
}

#[tauri::command]
fn get_config(state: State<AppState>) -> Config {
    let mut cfg = state.config.lock().unwrap().clone();
    cfg.repo_url = cfg.workspace.as_deref().and_then(|w| sync::remote_url(PathBuf::from(w).as_path()));
    cfg
}

#[tauri::command]
fn set_mode(mode: String, state: State<AppState>) -> Result<(), String> {
    let mut c = state.config.lock().unwrap();
    c.mode = mode;
    save_config(&state.config_path, &c)
}

#[tauri::command]
fn get_sync_status(state: State<AppState>) -> SyncStatus {
    state.status.lock().unwrap().clone()
}

#[tauri::command]
fn sync_now(state: State<AppState>) -> Result<(), String> {
    state.tx.send(Msg::SyncNow).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_files(state: State<AppState>) -> Result<Vec<FileNode>, String> {
    let root = workspace(&state)?;
    Ok(files::list_tree(&root))
}

#[tauri::command]
fn read_file(path: String, state: State<AppState>) -> Result<String, String> {
    let root = workspace(&state)?;
    files::read_file(&root, &path)
}

#[tauri::command]
fn write_file(path: String, content: String, state: State<AppState>) -> Result<(), String> {
    let root = workspace(&state)?;
    files::write_file(&root, &path, &content)?;
    let _ = state.tx.send(Msg::FileChanged);
    Ok(())
}

#[tauri::command]
fn create_file(path: String, state: State<AppState>) -> Result<(), String> {
    let root = workspace(&state)?;
    files::create_file(&root, &path)?;
    let _ = state.tx.send(Msg::FileChanged);
    Ok(())
}

#[tauri::command]
fn rename_path(from: String, to: String, state: State<AppState>) -> Result<(), String> {
    let root = workspace(&state)?;
    files::rename_path(&root, &from, &to)?;
    let _ = state.tx.send(Msg::FileChanged);
    Ok(())
}

#[tauri::command]
fn move_path(from: String, to_dir: String, state: State<AppState>) -> Result<String, String> {
    let root = workspace(&state)?;
    let new_path = files::move_path(&root, &from, &to_dir)?;
    let _ = state.tx.send(Msg::FileChanged);
    Ok(new_path)
}

#[tauri::command]
fn delete_path(path: String, state: State<AppState>) -> Result<(), String> {
    let root = workspace(&state)?;
    files::delete_path(&root, &path)?;
    let _ = state.tx.send(Msg::FileChanged);
    Ok(())
}

#[tauri::command]
fn create_folder(path: String, state: State<AppState>) -> Result<(), String> {
    let root = workspace(&state)?;
    files::create_folder(&root, &path)?;
    Ok(())
}

#[tauri::command]
fn save_image(doc_path: String, name: String, data: String, state: State<AppState>) -> Result<String, String> {
    let root = workspace(&state)?;
    let rel = files::save_image(&root, &doc_path, &name, &data)?;
    Ok(rel)
}

#[tauri::command]
async fn connect_repo(
    root: String,
    url: Option<String>,
    state: State<'_, AppState>,
) -> Result<Config, String> {
    let root_str = root.trim().to_string();
    let root_path = PathBuf::from(&root_str);
    if root_str.is_empty() || !root_path.is_absolute() {
        return Err("请填写笔记目录的绝对路径".into());
    }
    if root_path.exists() && !root_path.is_dir() {
        return Err("笔记目录不是文件夹".into());
    }
    let url = url.map(|u| u.trim().to_string()).filter(|u| !u.is_empty());
    let exists = root_path.exists();
    let empty = !exists
        || std::fs::read_dir(&root_path)
            .map(|mut d| d.next().is_none())
            .unwrap_or(false);
    let repo = sync::is_repo(&root_path);
    match &url {
        Some(u) => {
            if !repo && !empty {
                return Err("该目录非空且不是 git 仓库；请选空目录或已有仓库".into());
            }
            if !repo {
                sync::clone_repo(u, &root_path)?;
            } else {
                sync::set_remote(&root_path, u)?;
            }
        }
        None => {
            if !exists {
                std::fs::create_dir_all(&root_path).map_err(|e| format!("创建目录失败: {e}"))?;
            }
        }
    }
    let cfg = {
        let mut c = state.config.lock().unwrap();
        c.workspace = Some(root_str);
        c.repo_url = sync::remote_url(&root_path);
        save_config(&state.config_path, &c)?;
        c.clone()
    };
    let _ = state.tx.send(Msg::SyncNow);
    Ok(cfg)
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let config_path = app
                .path()
                .app_config_dir()
                .map(|d| {
                    let _ = std::fs::create_dir_all(&d);
                    d.join("config.json")
                })
                .unwrap_or_else(|_| PathBuf::from("config.json"));
            let cfg = load_config(&config_path);
            let config = Arc::new(Mutex::new(cfg));
            let status = Arc::new(Mutex::new(SyncStatus {
                state: "unconfigured".into(),
                message: String::new(),
                last_sync: None,
                updated_at: now_ms(),
            }));
            let (tx, rx) = mpsc::channel();
            let handle = app.handle().clone();
            let c2 = config.clone();
            let s2 = status.clone();
            std::thread::spawn(move || sync_worker(handle, c2, s2, rx));
            app.manage(AppState {
                config,
                status,
                tx,
                config_path,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            set_mode,
            get_sync_status,
            sync_now,
            list_files,
            read_file,
            write_file,
            create_file,
            rename_path,
            move_path,
            delete_path,
            create_folder,
            save_image,
            connect_repo
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
