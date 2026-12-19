# MD Editor

本地 Markdown 编辑器：Tauri 2（Rust）+ Vue 3 + TDesign，支持文件列表、大纲、三种编辑模式（源码 / 所见即所得 / 预览）和 GitHub 自动同步。

## 开发

Node 只用于开发与打包，运行时不依赖 Node。

```powershell
npm install
npx tauri dev        # 开发模式（Vite 热更新 + Rust 后端）
npm test             # 前端单元测试（大纲解析）
cargo test --manifest-path src-tauri/Cargo.toml   # 后端测试（文件/同步/冲突）
npx tauri build      # 打安装包（msi / nsis），产物在 src-tauri/target/release/bundle
```

依赖：Rust（stable，MSVC 工具链）、Node（仅开发期）、WebView2（Win10/11 自带）、系统 `git`。

## 使用

1. 启动后点右下角“设置”，填写**笔记目录**（绝对路径，如 `D:\notes`）。
2. 可选填 GitHub 仓库地址：
   - 目录为空：自动 `git clone`；
   - 目录已是 git 仓库：把 `origin` 设为该地址；
   - 非空且不是仓库：报错，请换空目录或先自己 clone。
3. 认证走系统 git（首次 pull/push 可能弹登录/凭据管理器）；应用不保存 token。
4. 左侧“文件”列出全部非隐藏目录和 `.md` 文件（带文件夹/文件图标，可点击或右键“全部展开/全部收缩”，展开状态会记住）；可把文件（或文件夹）拖拽到文件夹上移动；“大纲”从 `#` 标题提取（忽略代码块），点击跳转。顶部“新建”或空白处右键新建文件/文件夹；文件/文件夹上右键可重命名、删除。
5. 模式：即时（Vditor 所见即所得，工具栏在顶栏模式按钮后）/ 预览 / 源码。粘贴或拖入图片会保存到当前文档所在目录的 `images/` 文件夹并以相对路径引用；保存时也会把旧的内联 base64 图片（`data:image/...;base64,...`）提取到 `images/`。设置里的“浏览”用系统文件夹选择框。
6. 输入后 800ms 自动保存。同步：保存后 5 秒防抖触发、每 60 秒定时、启动时以及点“立即同步”。冲突时自动 `git rebase --abort` 并保留本地提交，状态变红并暂停自动同步；在笔记目录用 git 解决后点“重试”。

配置文件：`%APPDATA%\com.mdeditor.app\config.json`（笔记目录、同步间隔、上次模式）。

## 已知限制

- 所见即所得（Vditor）保存时可能规范化 Markdown 写法（列表符号、空行等）。
- 冲突不在界面内合并，需要终端处理。
- 仅支持单个工作目录 / 单个仓库；数学公式、Mermaid 等 Vditor 懒加载扩展未打包。
