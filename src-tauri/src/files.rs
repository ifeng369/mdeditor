use serde::Serialize;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FileNode {
    pub label: String,
    pub value: String,
    pub dir: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<FileNode>>,
}

pub fn is_md(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

/// Resolve a workspace-relative path, rejecting traversal, absolute paths and dotfiles.
pub fn resolve(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    let mut parts = 0;
    for c in p.components() {
        match c {
            Component::Normal(s) => {
                if s.to_string_lossy().starts_with('.') {
                    return Err("非法路径".into());
                }
                parts += 1;
            }
            _ => return Err("非法路径".into()),
        }
    }
    if parts == 0 {
        return Err("路径为空".into());
    }
    Ok(root.join(p))
}

fn walk(dir: &Path, rel: &str) -> Vec<FileNode> {
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = e.path();
        let child = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        if path.is_dir() {
            if name.eq_ignore_ascii_case("images") {
                continue;
            }
            let children = walk(&path, &child);
            dirs.push(FileNode {
                label: name,
                value: child,
                dir: true,
                children: Some(children),
            });
        } else if is_md(&name) {
            files.push(FileNode {
                label: name,
                value: child,
                dir: false,
                children: None,
            });
        }
    }
    dirs.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    files.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    dirs.extend(files);
    dirs
}

pub fn list_tree(root: &Path) -> Vec<FileNode> {
    if !root.is_dir() {
        return Vec::new();
    }
    walk(root, "")
}

pub fn read_file(root: &Path, rel: &str) -> Result<String, String> {
    let path = resolve(root, rel)?;
    if !is_md(&path.file_name().unwrap_or_default().to_string_lossy()) {
        return Err("只能打开 Markdown 文件".into());
    }
    fs::read_to_string(&path).map_err(|e| format!("读取失败: {e}"))
}

pub fn write_file(root: &Path, rel: &str, content: &str) -> Result<(), String> {
    let path = resolve(root, rel)?;
    if !is_md(&path.file_name().unwrap_or_default().to_string_lossy()) {
        return Err("只能写入 Markdown 文件".into());
    }
    let parent = path.parent().ok_or("非法路径")?;
    fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    // Atomic write so a crash mid-save cannot truncate the note.
    let tmp = parent.join(format!(
        ".{}.tmp",
        path.file_name().unwrap_or_default().to_string_lossy()
    ));
    fs::write(&tmp, content).map_err(|e| format!("写入失败: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("写入失败: {e}")
    })
}

pub fn create_file(root: &Path, rel: &str) -> Result<(), String> {
    let path = resolve(root, rel)?;
    if !is_md(&path.file_name().unwrap_or_default().to_string_lossy()) {
        return Err("新文件名需以 .md 结尾".into());
    }
    if path.exists() {
        return Err("文件已存在".into());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    fs::write(&path, "").map_err(|e| format!("创建失败: {e}"))
}

pub fn create_folder(root: &Path, rel: &str) -> Result<(), String> {
    let path = resolve(root, rel)?;
    if path.exists() {
        return Err("文件夹已存在".into());
    }
    fs::create_dir_all(&path).map_err(|e| format!("创建文件夹失败: {e}"))
}

pub fn rename_path(root: &Path, from: &str, to: &str) -> Result<(), String> {
    let src = resolve(root, from)?;
    let dst = resolve(root, to)?;
    if !src.exists() {
        return Err("源文件不存在".into());
    }
    if !src.is_dir() && !is_md(&dst.file_name().unwrap_or_default().to_string_lossy()) {
        return Err("新文件名需以 .md 结尾".into());
    }
    if dst.exists() {
        return Err("目标已存在".into());
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    fs::rename(&src, &dst).map_err(|e| format!("重命名失败: {e}"))
}

fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    let val = |c: u8| -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::new();
    let mut buf = [0u8; 4];
    let mut n = 0;
    for c in s.bytes() {
        if c == b'=' {
            break;
        }
        let Some(v) = val(c) else {
            if c.is_ascii_whitespace() {
                continue;
            }
            return Err("图片数据格式错误".into());
        };
        buf[n] = v;
        n += 1;
        if n == 4 {
            let triple = ((buf[0] as u32) << 18) | ((buf[1] as u32) << 12) | ((buf[2] as u32) << 6) | buf[3] as u32;
            out.extend_from_slice(&[(triple >> 16) as u8, (triple >> 8) as u8, triple as u8]);
            n = 0;
        }
    }
    if n == 2 {
        let triple = ((buf[0] as u32) << 18) | ((buf[1] as u32) << 12);
        out.push((triple >> 16) as u8);
    } else if n == 3 {
        let triple = ((buf[0] as u32) << 18) | ((buf[1] as u32) << 12) | ((buf[2] as u32) << 6);
        out.extend_from_slice(&[(triple >> 16) as u8, (triple >> 8) as u8]);
    } else if n == 1 {
        return Err("图片数据格式错误".into());
    }
    Ok(out)
}

/// Saves an image next to the document in an `images/` folder; returns the markdown-relative path.
pub fn save_image(root: &Path, doc_path: &str, name: &str, data: &str) -> Result<String, String> {
    let doc = resolve(root, doc_path)?;
    let name_path = resolve(Path::new(""), name)?;
    if name_path.components().count() != 1 {
        return Err("非法图片名".into());
    }
    let lower = name.to_lowercase();
    let ok_ext = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"]
        .iter()
        .any(|e| lower.ends_with(&format!(".{e}")));
    if !ok_ext {
        return Err("不支持的图片格式".into());
    }
    let parent = doc.parent().ok_or("非法路径")?;
    let dir = parent.join("images");
    fs::create_dir_all(&dir).map_err(|e| format!("创建 images 目录失败: {e}"))?;
    let bytes = b64_decode(data)?;
    fs::write(dir.join(name), bytes).map_err(|e| format!("保存图片失败: {e}"))?;
    Ok(format!("images/{name}"))
}

/// Moves a file or folder into `to_dir` (workspace-relative; empty means workspace root).
pub fn move_path(root: &Path, from: &str, to_dir: &str) -> Result<String, String> {
    let src = resolve(root, from)?;
    if !src.exists() {
        return Err("源文件不存在".into());
    }
    let dst_dir = if to_dir.trim().is_empty() {
        root.to_path_buf()
    } else {
        resolve(root, to_dir)?
    };
    let canon_root = fs::canonicalize(root).map_err(|e| format!("路径无效: {e}"))?;
    let canon_src = fs::canonicalize(&src).map_err(|e| format!("路径无效: {e}"))?;
    let canon_dir = fs::canonicalize(&dst_dir).map_err(|_| "目标文件夹不存在".to_string())?;
    if !canon_dir.starts_with(&canon_root) {
        return Err("非法路径".into());
    }
    if !canon_dir.is_dir() {
        return Err("目标不是文件夹".into());
    }
    if src.is_dir() && canon_dir.starts_with(&canon_src) {
        return Err("不能移动到自身或其子目录".into());
    }
    let name = src.file_name().ok_or("非法路径")?;
    let dst = dst_dir.join(name);
    if let Some(parent) = src.parent() {
        if parent == dst_dir {
            return Err("文件已在该文件夹中".into());
        }
    }
    if dst.exists() {
        return Err("目标文件夹中已存在同名文件".into());
    }
    fs::rename(&src, &dst).map_err(|e| format!("移动失败: {e}"))?;
    let dir_rel = to_dir.trim().trim_matches('/');
    let name = name.to_string_lossy();
    Ok(if dir_rel.is_empty() {
        name.to_string()
    } else {
        format!("{dir_rel}/{name}")
    })
}

pub fn delete_path(root: &Path, rel: &str) -> Result<(), String> {
    let path = resolve(root, rel)?;
    if !path.exists() {
        return Err("路径不存在".into());
    }
    if path.is_dir() {
        fs::remove_dir_all(&path).map_err(|e| format!("删除失败: {e}"))
    } else {
        fs::remove_file(&path).map_err(|e| format!("删除失败: {e}"))
    }
}
