<script setup>
import { ref, reactive, computed, watch, onMounted, onBeforeUnmount } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import { MessagePlugin, DialogPlugin } from 'tdesign-vue-next';
import EditorPane from './EditorPane.vue';
import { parseOutline } from './outline';

const config = ref(null);
const status = ref({ state: 'unconfigured', message: '', last_sync: null, updated_at: 0 });
const tree = ref([]);
const expanded = ref([]);
const sideTab = ref('files');
const md = ref('');
const savedMd = ref('');
const currentPath = ref('');
const mode = ref('wysiwyg');
const dirty = ref(false);
const editorRef = ref(null);

const CODE_THEME_OPTIONS = [
  ['github', 'GitHub'],
  ['github-dark', 'GitHub Dark'],
  ['atom-one-dark', 'One Dark'],
  ['atom-one-light', 'One Light'],
  ['monokai', 'Monokai'],
  ['vs', 'VS'],
  ['xcode', 'Xcode'],
  ['idea', 'IDEA'],
  ['nord', 'Nord'],
  ['stackoverflow-light', 'SO Light'],
  ['tokyo-night-dark', 'Tokyo Night'],
  ['obsidian', 'Obsidian'],
].map(([value, content]) => ({ value, content }));
const CONTENT_THEME_OPTIONS = [
  ['light', 'Light'],
  ['dark', 'Dark'],
  ['ant-design', 'Ant Design'],
  ['wechat', 'WeChat'],
].map(([value, content]) => ({ value, content }));
function loadTheme(key, list, fallback) {
  const v = localStorage.getItem(key);
  return list.some((o) => o.value === v) ? v : fallback;
}
const codeTheme = ref(loadTheme('mdeditor.codeTheme', CODE_THEME_OPTIONS, 'github'));
const contentTheme = ref(loadTheme('mdeditor.contentTheme', CONTENT_THEME_OPTIONS, 'light'));
const themeMenu = ref(null);
function themeLabel(list, value) {
  return list.find((o) => o.value === value)?.content || value;
}
function toggleThemeMenu(kind) {
  themeMenu.value = themeMenu.value === kind ? null : kind;
}
function pickTheme(kind, value) {
  const list = kind === 'code' ? CODE_THEME_OPTIONS : CONTENT_THEME_OPTIONS;
  themeMenu.value = null;
  if (!list.some((o) => o.value === value)) return;
  if (kind === 'code') {
    codeTheme.value = value;
    localStorage.setItem('mdeditor.codeTheme', value);
  } else {
    contentTheme.value = value;
    localStorage.setItem('mdeditor.contentTheme', value);
  }
}

const fileDlg = reactive({ visible: false, title: '', value: '', action: 'new', target: '', isDir: false });
const settings = reactive({ visible: false, root: '', url: '' });
const settingsSaving = ref(false);
const menu = reactive({ visible: false, x: 0, y: 0, type: 'blank', node: null });
let saveTimer = null;

const outline = computed(() => parseOutline(md.value));
const dragging = ref(null);
const dropTarget = ref('');
const allDirs = computed(() => {
  const out = [];
  const walk = (nodes) => {
    for (const n of nodes) {
      if (n.dir) {
        out.push(n.value);
        if (n.children) walk(n.children);
      }
    }
  };
  walk(tree.value);
  return out;
});
function saveExpanded() {
  try {
    localStorage.setItem('mdeditor.expanded', JSON.stringify(expanded.value));
  } catch (e) {}
}
function loadExpanded() {
  try {
    const list = JSON.parse(localStorage.getItem('mdeditor.expanded') || '[]');
    if (Array.isArray(list)) expanded.value = list.filter((v) => typeof v === 'string');
  } catch (e) {}
}
watch(expanded, saveExpanded, { deep: true });
const rows = computed(() => {
  const out = [];
  const walk = (nodes, depth) => {
    for (const n of nodes) {
      out.push({ ...n, depth });
      if (n.dir && expanded.value.includes(n.value) && n.children) walk(n.children, depth + 1);
    }
  };
  walk(tree.value, 0);
  return out;
});
const lastSyncText = computed(() =>
  status.value.last_sync ? new Date(status.value.last_sync).toLocaleTimeString('zh-CN', { hour12: false }) : ''
);
const syncLabel = computed(
  () =>
    ({
      unconfigured: '未设置',
      syncing: '同步中…',
      synced: '已同步',
      local: '仅本地',
      conflict: '同步冲突',
      error: '同步失败',
    })[status.value.state] || status.value.state
);
const syncTheme = computed(
  () =>
    ({
      synced: 'success',
      syncing: 'primary',
      local: 'warning',
      conflict: 'danger',
      error: 'danger',
    })[status.value.state] || 'default'
);

async function refreshTree() {
  if (!config.value?.workspace) {
    tree.value = [];
    return;
  }
  try {
    tree.value = await invoke('list_files');
  } catch (e) {
    tree.value = [];
  }
}

function expandPath(path) {
  const parts = path.split('/');
  parts.pop();
  const added = [];
  let cur = '';
  for (const p of parts) {
    cur = cur ? `${cur}/${p}` : p;
    added.push(cur);
  }
  expanded.value = Array.from(new Set([...expanded.value, ...added]));
}

function isExpanded(v) {
  return expanded.value.includes(v);
}

function expandAll() {
  closeMenu();
  expanded.value = [...allDirs.value];
}

function collapseAll() {
  closeMenu();
  expanded.value = [];
}

function canDrop(row) {
  const d = dragging.value;
  if (!d || !row.dir) return false;
  if (row.value === d.value) return false;
  if (d.dir && row.value.startsWith(d.value + '/')) return false;
  const parent = d.value.includes('/') ? d.value.slice(0, d.value.lastIndexOf('/')) : '';
  if (parent === row.value) return false;
  return true;
}

function onDragStart(e, row) {
  closeMenu();
  dragging.value = { value: row.value, dir: !!row.dir };
  if (e.dataTransfer) {
    e.dataTransfer.effectAllowed = 'move';
    e.dataTransfer.setData('text/plain', row.value);
  }
}

function onDragEnd() {
  dragging.value = null;
  dropTarget.value = '';
}

function onDragOver(e, row) {
  if (!canDrop(row)) return;
  e.preventDefault();
  if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
  dropTarget.value = row.value;
}

function onDragLeave(row) {
  if (dropTarget.value === row.value) dropTarget.value = '';
}

function canDropRoot() {
  const d = dragging.value;
  return !!d && d.value.includes('/');
}

async function moveNode(d, toDir) {
  const from = d.value;
  try {
    const newPath = await invoke('move_path', { from, toDir });
    if (currentPath.value === from) {
      currentPath.value = newPath;
    } else if (currentPath.value.startsWith(from + '/')) {
      currentPath.value = newPath + currentPath.value.slice(from.length);
    }
    if (d.dir) {
      expanded.value = expanded.value
        .map((p) => (p === from ? newPath : p.startsWith(from + '/') ? newPath + p.slice(from.length) : p))
        .filter((p, i, arr) => arr.indexOf(p) === i);
    }
    if (toDir && !expanded.value.includes(toDir)) expanded.value = [...expanded.value, toDir];
    await refreshTree();
    MessagePlugin.success('已移动');
  } catch (e2) {
    MessagePlugin.error(String(e2));
  }
}

async function onDrop(e, row) {
  e.preventDefault();
  e.stopPropagation();
  const d = dragging.value;
  const ok = !!d && canDrop(row);
  dragging.value = null;
  dropTarget.value = '';
  if (!ok) return;
  await moveNode(d, row.value);
}

function onRootDragOver(e) {
  if (e.target.closest && e.target.closest('.tree-row')) return;
  if (!canDropRoot()) return;
  e.preventDefault();
  if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
  dropTarget.value = '__root__';
}

function onRootDragLeave(e) {
  if (e.target.closest && e.target.closest('.tree-row')) return;
  if (dropTarget.value === '__root__') dropTarget.value = '';
}

async function onRootDrop(e) {
  if (e.target.closest && e.target.closest('.tree-row')) return;
  e.preventDefault();
  const d = dragging.value;
  const ok = !!d && canDropRoot();
  dragging.value = null;
  dropTarget.value = '';
  if (!ok) return;
  await moveNode(d, '');
}

async function openFile(path) {
  if (!path || path === currentPath.value) return;
  if (dirty.value && !(await saveNow())) return;
  try {
    const text = await invoke('read_file', { path });
    savedMd.value = text;
    md.value = text;
    dirty.value = false;
    currentPath.value = path;
    expandPath(path);
  } catch (e) {
    MessagePlugin.error(String(e));
  }
}

function onRowClick(row) {
  closeMenu();
  if (row.dir) {
    expanded.value = isExpanded(row.value)
      ? expanded.value.filter((v) => v !== row.value)
      : [...expanded.value, row.value];
  } else {
    openFile(row.value);
  }
}

function onInput(value) {
  md.value = value;
  dirty.value = value !== savedMd.value;
  if (dirty.value) scheduleSave();
}

function scheduleSave() {
  clearTimeout(saveTimer);
  if (!dirty.value || !currentPath.value) return;
  saveTimer = setTimeout(saveNow, 800);
}

async function extractBase64Images(content, docPath) {
  const re = /data:image\/([a-zA-Z0-9+.-]+);base64,([A-Za-z0-9+/=]+)/g;
  const matches = [...content.matchAll(re)];
  if (!matches.length) return content;
  const extMap = { png: 'png', jpeg: 'jpg', jpg: 'jpg', gif: 'gif', webp: 'webp', bmp: 'bmp', 'svg+xml': 'svg' };
  const ts = Date.now();
  let out = content;
  for (let i = 0; i < matches.length; i++) {
    const m = matches[i];
    const ext = extMap[m[1].toLowerCase()] || 'png';
    try {
      const rel = await invoke('save_image', { docPath, name: `img-${ts}-${i + 1}.${ext}`, data: m[2] });
      out = out.split(m[0]).join(rel);
    } catch (e) {
      /* keep the original data URI if the image could not be written */
    }
  }
  return out;
}

async function saveNow() {
  clearTimeout(saveTimer);
  editorRef.value?.flush?.();
  if (!dirty.value || !currentPath.value) return true;
  const path = currentPath.value;
  let content = md.value;
  const cleaned = await extractBase64Images(content, path);
  if (cleaned !== content) {
    content = cleaned;
    md.value = cleaned;
  }
  try {
    await invoke('write_file', { path, content });
    savedMd.value = content;
    if (md.value === content) dirty.value = false;
    return true;
  } catch (e) {
    MessagePlugin.error('保存失败: ' + e);
    return false;
  }
}

function setMode(next) {
  if (!next || next === mode.value) return;
  editorRef.value?.flush?.();
  mode.value = next;
  if (config.value) config.value.mode = next;
  invoke('set_mode', { mode: next }).catch(() => {});
}

function jumpTo(h) {
  editorRef.value?.jumpToHeading(h);
}

async function pickFolder() {
  try {
    const dir = await open({ directory: true, defaultPath: settings.root || undefined });
    if (typeof dir === 'string' && dir) settings.root = dir;
  } catch (e) {
    MessagePlugin.error(String(e));
  }
}

function closeMenu() {
  menu.visible = false;
  themeMenu.value = null;
}

function openNewDialog(dir = '') {
  closeMenu();
  fileDlg.action = 'new';
  fileDlg.title = '新建文件';
  fileDlg.value = dir ? dir + '/' : '';
  fileDlg.target = '';
  fileDlg.isDir = false;
  fileDlg.visible = true;
}

function openFolderDialog() {
  closeMenu();
  fileDlg.action = 'newfolder';
  fileDlg.title = '新建文件夹';
  fileDlg.value = '';
  fileDlg.target = '';
  fileDlg.isDir = true;
  fileDlg.visible = true;
}

function openRenameDialog(node) {
  closeMenu();
  if (!node) return;
  fileDlg.action = 'rename';
  fileDlg.title = node.dir ? '重命名文件夹' : '重命名文件';
  fileDlg.value = node.value;
  fileDlg.target = node.value;
  fileDlg.isDir = !!node.dir;
  fileDlg.visible = true;
}

function onRowContext(e, row) {
  menu.visible = true;
  menu.x = e.clientX;
  menu.y = e.clientY;
  menu.type = 'node';
  menu.node = row;
}

function onBlankContext(e) {
  if (e.target.closest('.tree-row')) return;
  menu.visible = true;
  menu.x = e.clientX;
  menu.y = e.clientY;
  menu.type = 'blank';
  menu.node = null;
}

function renameFromMenu() {
  const node = menu.node;
  closeMenu();
  openRenameDialog(node);
}

function deleteFromMenu() {
  const node = menu.node;
  closeMenu();
  if (node) confirmDelete(node);
}

async function submitFileDlg() {
  let value = fileDlg.value.trim().replace(/\\/g, '/').replace(/^\/+|\/+$/g, '');
  if (!value) {
    MessagePlugin.warning(fileDlg.isDir ? '请输入文件夹名' : '请输入文件名');
    return;
  }
  if (!fileDlg.isDir && !/\.(md|markdown)$/i.test(value)) value += '.md';
  try {
    if (fileDlg.action === 'new') {
      if (dirty.value && !(await saveNow())) return;
      await invoke('create_file', { path: value });
      fileDlg.visible = false;
      await refreshTree();
      await openFile(value);
      MessagePlugin.success('已创建');
    } else if (fileDlg.action === 'newfolder') {
      await invoke('create_folder', { path: value });
      fileDlg.visible = false;
      expanded.value = Array.from(new Set([...expanded.value, value]));
      await refreshTree();
      MessagePlugin.success('已创建文件夹');
    } else {
      const from = fileDlg.target;
      if (dirty.value && !(await saveNow())) return;
      await invoke('rename_path', { from, to: value });
      fileDlg.visible = false;
      if (currentPath.value === from) {
        currentPath.value = value;
      } else if (fileDlg.isDir && currentPath.value.startsWith(from + '/')) {
        currentPath.value = value + currentPath.value.slice(from.length);
      }
      if (currentPath.value === value || currentPath.value.startsWith(value + '/')) {
        expandPath(currentPath.value);
      }
      await refreshTree();
      MessagePlugin.success('已重命名');
    }
  } catch (e) {
    MessagePlugin.error(String(e));
  }
}

function confirmDelete(node) {
  const path = node.value;
  if (!path) return;
  const isDir = !!node.dir;
  const dlg = DialogPlugin.confirm({
    header: isDir ? '删除文件夹' : '删除文件',
    body: isDir
      ? `确定删除文件夹 ${path} 及其中的全部文件吗？此操作会同步到 GitHub 仓库。`
      : `确定删除 ${path} 吗？此操作会同步到 GitHub 仓库。`,
    theme: 'danger',
    confirmBtn: '删除',
    onConfirm: async () => {
      dlg.destroy();
      try {
        const affected = currentPath.value === path || (isDir && currentPath.value.startsWith(path + '/'));
        if (affected) clearTimeout(saveTimer);
        await invoke('delete_path', { path });
        if (affected) {
          dirty.value = false;
          currentPath.value = '';
          md.value = '';
          savedMd.value = '';
        }
        await refreshTree();
        MessagePlugin.success('已删除');
      } catch (e) {
        MessagePlugin.error(String(e));
      }
    },
    onCancel: () => dlg.destroy(),
  });
}

function syncNow() {
  invoke('sync_now').catch((e) => MessagePlugin.error(String(e)));
}

function openSettings() {
  settings.root = config.value?.workspace || '';
  settings.url = config.value?.repo_url || '';
  settings.visible = true;
}

async function saveSettings() {
  settingsSaving.value = true;
  try {
    config.value = await invoke('connect_repo', { root: settings.root, url: settings.url || null });
    settings.visible = false;
    clearTimeout(saveTimer);
    dirty.value = false;
    currentPath.value = '';
    md.value = '';
    savedMd.value = '';
    await refreshTree();
    MessagePlugin.success('已连接笔记目录');
  } catch (e) {
    MessagePlugin.error(String(e));
  } finally {
    settingsSaving.value = false;
  }
}

async function onSynced() {
  await refreshTree();
  if (!currentPath.value || dirty.value) return;
  editorRef.value?.flush?.();
  if (dirty.value) return;
  try {
    const text = await invoke('read_file', { path: currentPath.value });
    if (text !== savedMd.value) {
      savedMd.value = text;
      md.value = text;
      MessagePlugin.info('当前文件已从远端更新');
    }
  } catch (e) {
    /* file may have been removed remotely */
  }
}

onMounted(async () => {
  window.addEventListener('click', closeMenu);
  window.addEventListener('blur', closeMenu);
  loadExpanded();
  config.value = await invoke('get_config');
  mode.value = config.value.mode || 'wysiwyg';
  status.value = await invoke('get_sync_status');
  await listen('sync-status', (event) => {
    const s = event.payload;
    const prevLast = status.value.last_sync;
    status.value = s;
    if (s.state === 'synced' && s.last_sync && s.last_sync !== prevLast) onSynced();
  });
  if (config.value.workspace) await refreshTree();
});

onBeforeUnmount(() => {
  window.removeEventListener('click', closeMenu);
  window.removeEventListener('blur', closeMenu);
});
</script>

<template>
  <div class="app">
    <div class="main">
      <aside class="sidebar">
        <t-tabs v-model="sideTab" size="medium" class="side-tabs">
          <t-tab-panel value="files" label="文件">
            <div class="tree-tools">
              <button type="button" class="tree-tool-btn" title="全部展开" @click="expandAll">全部展开</button>
              <button type="button" class="tree-tool-btn" title="全部收缩" @click="collapseAll">全部收缩</button>
            </div>
            <div
              class="tree-wrap"
              :class="{ 'drop-root': dropTarget === '__root__' }"
              @contextmenu.prevent="onBlankContext"
              @dragover="onRootDragOver"
              @dragleave="onRootDragLeave"
              @drop="onRootDrop"
            >
              <div
                v-for="row in rows"
                :key="row.value"
                class="tree-row"
                :class="{
                  active: !row.dir && row.value === currentPath,
                  dragging: dragging?.value === row.value,
                  'drop-target': dropTarget === row.value && canDrop(row),
                }"
                :style="{ paddingLeft: 10 + row.depth * 14 + 'px' }"
                :title="row.value"
                :draggable="true"
                @click.stop="onRowClick(row)"
                @contextmenu.prevent.stop="onRowContext($event, row)"
                @dragstart="onDragStart($event, row)"
                @dragend="onDragEnd"
                @dragover="onDragOver($event, row)"
                @dragleave="onDragLeave(row)"
                @drop="onDrop($event, row)"
              >
                <span class="tree-caret">{{ row.dir ? (isExpanded(row.value) ? '▾' : '▸') : '' }}</span>
                <span class="tree-icon" :class="{ folder: row.dir, open: row.dir && isExpanded(row.value) }">
                  <svg v-if="row.dir" viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
                    <template v-if="isExpanded(row.value)">
                      <path
                        d="M1.5 3.5h4.2l1.3 1.5h7.5v2.5H1.5z"
                        fill="#e0a12a"
                        stroke="#b87a12"
                        stroke-width="0.8"
                      />
                      <path
                        d="M1.5 7.5h13l-1.6 5.5H1.5z"
                        fill="#f6c453"
                        stroke="#b87a12"
                        stroke-width="0.8"
                      />
                    </template>
                    <path
                      v-else
                      d="M1.5 3.5h4.2l1.3 1.5h7.5v8h-13z"
                      fill="#f6c453"
                      stroke="#b87a12"
                      stroke-width="0.8"
                    />
                  </svg>
                  <svg v-else viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
                    <path d="M3 1.5h6.2l3.8 3.8v9.2H3z" fill="#dbe9ff" stroke="#3f74d6" stroke-width="1" />
                    <path d="M9.2 1.5v3.8H13" fill="#f4f8ff" stroke="#3f74d6" stroke-width="1" />
                    <path d="M5 8.2h6M5 10.4h6M5 12.6h4" stroke="#3f74d6" stroke-width="0.9" stroke-linecap="round" />
                  </svg>
                </span>
                <span class="tree-label">{{ row.label }}</span>
              </div>
              <div v-if="!config?.workspace" class="empty-hint">请先在下方“设置”中配置笔记目录</div>
              <div v-else-if="!tree.length" class="empty-hint">还没有笔记，点“新建”开始</div>
            </div>
          </t-tab-panel>
          <t-tab-panel value="outline" label="大纲">
            <div class="outline" @contextmenu.prevent.stop>
              <div
                v-for="h in outline"
                :key="h.order"
                class="outline-item"
                :class="'level-' + h.level"
                :style="{ paddingLeft: (h.level - 1) * 14 + 12 + 'px' }"
                :title="h.text"
                @click="jumpTo(h)"
              >
                {{ h.text }}
              </div>
              <div v-if="!outline.length" class="empty-hint">当前文档没有标题</div>
            </div>
          </t-tab-panel>
        </t-tabs>
        <t-link class="new-btn" theme="primary" hover="color" @click="openNewDialog()">新建</t-link>
      </aside>

      <section class="content">
        <header class="topbar">
          <div class="file-title" :title="currentPath">{{ currentPath || '未打开文件' }}</div>
          <t-radio-group :value="mode" theme="button" variant="default-filled" size="small" @change="setMode">
            <t-radio-button value="wysiwyg">即时</t-radio-button>
            <t-radio-button value="preview">预览</t-radio-button>
            <t-radio-button value="source">源码</t-radio-button>
          </t-radio-group>
          <div class="theme-picker">
            <button type="button" class="theme-btn" @click.stop="toggleThemeMenu('code')">
              代码主题：{{ themeLabel(CODE_THEME_OPTIONS, codeTheme) }} ▾
            </button>
            <div v-if="themeMenu === 'code'" class="theme-menu">
              <div
                v-for="o in CODE_THEME_OPTIONS"
                :key="o.value"
                class="ctx-item"
                :class="{ chosen: o.value === codeTheme }"
                @click.stop="pickTheme('code', o.value)"
              >
                {{ o.content }}
              </div>
            </div>
          </div>
          <div class="theme-picker">
            <button type="button" class="theme-btn" @click.stop="toggleThemeMenu('content')">
              内容主题：{{ themeLabel(CONTENT_THEME_OPTIONS, contentTheme) }} ▾
            </button>
            <div v-if="themeMenu === 'content'" class="theme-menu">
              <div
                v-for="o in CONTENT_THEME_OPTIONS"
                :key="o.value"
                class="ctx-item"
                :class="{ chosen: o.value === contentTheme }"
                @click.stop="pickTheme('content', o.value)"
              >
                {{ o.content }}
              </div>
            </div>
          </div>
          <span class="save-state">{{ currentPath ? (dirty ? '未保存' : '已保存') : '' }}</span>
        </header>
        <div v-show="currentPath && mode === 'wysiwyg'" class="toolbar-row">
          <div id="doc-toolbar" class="doc-toolbar"></div>
          <span class="toolbar-divider"></span>
          <div id="float-toolbar" class="float-toolbar"></div>
        </div>

        <div class="editor-area">
          <EditorPane
            v-if="currentPath"
            ref="editorRef"
            :model-value="md"
            :mode="mode"
            :doc-path="currentPath"
            :workspace="config?.workspace || ''"
            :code-theme="codeTheme"
            :content-theme="contentTheme"
            @update:model-value="onInput"
          />
          <div v-else class="welcome">
            <h2>MD Editor</h2>
            <p v-if="config?.workspace">从左侧选择或新建一个 Markdown 文件</p>
            <p v-else>请先设置笔记目录，可同时关联 GitHub 仓库</p>
            <t-button v-if="config && !config.workspace" theme="primary" @click="openSettings">设置笔记目录</t-button>
          </div>
        </div>
      </section>
    </div>

    <footer class="footer">
      <div class="footer-left">
        <t-tag :theme="syncTheme" size="small" variant="light">{{ syncLabel }}</t-tag>
        <span class="sync-msg" :title="status.message">{{ status.message }}</span>
        <span v-if="lastSyncText" class="sync-time">上次同步 {{ lastSyncText }}</span>
      </div>
      <div class="footer-right">
        <t-button
          size="small"
          variant="text"
          :disabled="!config?.workspace || status.state === 'syncing'"
          @click="syncNow"
        >
          {{ status.state === 'conflict' || status.state === 'error' ? '重试' : '立即同步' }}
        </t-button>
        <t-button size="small" variant="text" @click="openSettings">设置</t-button>
      </div>
    </footer>

    <div
      v-if="menu.visible"
      class="ctx-menu"
      :style="{ left: menu.x + 'px', top: menu.y + 'px' }"
      @click.stop
    >
      <template v-if="menu.type === 'blank'">
        <div class="ctx-item" @click="openNewDialog()">新建文件</div>
        <div class="ctx-item" @click="openFolderDialog">新建文件夹</div>
        <div class="ctx-item" @click="expandAll">全部展开</div>
        <div class="ctx-item" @click="collapseAll">全部收缩</div>
      </template>
      <template v-else>
        <div v-if="menu.node?.dir" class="ctx-item" @click="openNewDialog(menu.node.value)">新建文件</div>
        <div class="ctx-item" @click="renameFromMenu">重命名</div>
        <div class="ctx-item danger" @click="deleteFromMenu">删除</div>
      </template>
    </div>

    <t-dialog
      v-model:visible="fileDlg.visible"
      :header="fileDlg.title"
      :confirm-btn="{ content: '确定' }"
      width="460px"
      @confirm="submitFileDlg"
    >
      <t-input
        v-model="fileDlg.value"
        :placeholder="fileDlg.isDir ? '例如：文档/日报' : '例如：日记/2026-12-17.md'"
        autofocus
        @enter="submitFileDlg"
      />
    </t-dialog>

    <t-dialog
      v-model:visible="settings.visible"
      header="设置"
      :confirm-btn="{ content: settingsSaving ? '连接中…' : '保存并同步', loading: settingsSaving }"
      width="540px"
      @confirm="saveSettings"
    >
      <div class="form-row">
        <div class="form-label">笔记目录（绝对路径）</div>
        <t-input v-model="settings.root" placeholder="例如：D:\notes">
          <template #suffix>
            <t-button size="small" variant="text" theme="primary" @click.stop="pickFolder">浏览</t-button>
          </template>
        </t-input>
      </div>
      <div class="form-row">
        <div class="form-label">GitHub 仓库地址（可选；空目录会自动 clone，已有仓库则设置 origin）</div>
        <t-input v-model="settings.url" placeholder="例如：https://github.com/you/notes.git" />
      </div>
      <div class="form-tip">已存在的非空目录需本身是 git 仓库；认证由系统 git 负责。</div>
    </t-dialog>
  </div>
</template>
