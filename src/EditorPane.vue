<script setup>
import { ref, watch, nextTick, onMounted, onBeforeUnmount } from 'vue';
import { invoke, convertFileSrc } from '@tauri-apps/api/core';
import { marked } from 'marked';
import DOMPurify from 'dompurify';
import Vditor from 'vditor';

const props = defineProps({
  modelValue: { type: String, default: '' },
  mode: { type: String, default: 'wysiwyg' },
  docPath: { type: String, default: '' },
  workspace: { type: String, default: '' },
  codeTheme: { type: String, default: 'github' },
  contentTheme: { type: String, default: 'light' },
});
const CONTENT_THEME_PATH = '/vditor/dist/css/content-theme';
const emit = defineEmits(['update:modelValue']);

const rootRef = ref(null);
const taRef = ref(null);
const previewRef = ref(null);
const showTop = ref(false);
const vdRef = ref(null);
const previewHtml = ref('');

let vditor = null;
let vdReady = false;
let vdBaseline = '';
let vdEmitting = false;
let vdApplied = '';
let movedToolbar = null;
let movedPopover = null;
// converted asset URLs -> original relative src, so markdown on disk keeps relative paths
const assetMap = new Map();

function isExternal(src) {
  return /^(?:[a-z][a-z0-9+.-]*:|\/\/|#)/i.test(src);
}

function normPath(p) {
  const out = [];
  for (const s of p.split('/')) {
    if (!s || s === '.') continue;
    if (s === '..') out.pop();
    else out.push(s);
  }
  return out.join('/');
}

function toAssetUrl(src, store) {
  if (!src || isExternal(src)) return src;
  const ws = (props.workspace || '').replace(/\\/g, '/').replace(/\/+$/, '');
  const i = props.docPath.lastIndexOf('/');
  const docDir = i >= 0 ? props.docPath.slice(0, i) : '';
  const abs = normPath([ws, docDir, src.replace(/^\.\//, '')].filter(Boolean).join('/'));
  const url = convertFileSrc(abs);
  if (store) {
    assetMap.set(url, src);
    try {
      assetMap.set(decodeURIComponent(url), src);
    } catch {
      /* ignore */
    }
  }
  return url;
}

function normalizeMd(md) {
  for (const [url, rel] of assetMap) {
    if (md.includes(url)) md = md.split(url).join(rel);
  }
  return md;
}

function fixImages() {
  const root = vdRef.value;
  if (!root) return;
  root.querySelectorAll('.vditor-wysiwyg img').forEach((img) => {
    const src = img.getAttribute('src') || '';
    if (src && !isExternal(src)) img.setAttribute('src', toAssetUrl(src, true));
  });
}

function renderPreview() {
  const safe = DOMPurify.sanitize(marked.parse(props.modelValue || ''));
  const tpl = document.createElement('template');
  tpl.innerHTML = safe;
  tpl.content.querySelectorAll('img').forEach((img) => {
    const src = img.getAttribute('src') || '';
    if (src && !isExternal(src)) img.setAttribute('src', toAssetUrl(src, false));
  });
  previewHtml.value = tpl.innerHTML;
}

function onVdInput(value) {
  value = normalizeMd(value);
  vdBaseline = value;
  if (value === props.modelValue) return;
  vdEmitting = true;
  emit('update:modelValue', value);
}

function syncBaseline() {
  vdBaseline = normalizeMd(vditor ? vditor.getValue() : '');
}

function setVditorValue(value) {
  if (!vditor || !vdReady) return;
  vdApplied = value;
  vditor.setValue(value || '', true);
  syncBaseline();
  setTimeout(fixImages, 0);
  requestAnimationFrame(fixImages);
}

function mountToolbar() {
  const host = document.getElementById('doc-toolbar');
  const bar = vdRef.value?.querySelector('.vditor-toolbar');
  if (host && bar) {
    host.appendChild(bar);
    movedToolbar = bar;
  }
  // Vditor shows contextual block buttons in a floating .vditor-panel; park it in the toolbar row.
  const fhost = document.getElementById('float-toolbar');
  const pop = vditor?.vditor?.wysiwyg?.popover;
  if (fhost && pop) {
    pop.classList.add('in-toolbar-row');
    fhost.appendChild(pop);
    movedPopover = pop;
  }
}

function fileToBase64(file) {
  return file.arrayBuffer().then((ab) => {
    const buf = new Uint8Array(ab);
    let bin = '';
    const chunk = 0x8000;
    for (let i = 0; i < buf.length; i += chunk) bin += String.fromCharCode(...buf.subarray(i, i + chunk));
    return btoa(bin);
  });
}

const IMG_EXT = {
  'image/png': 'png',
  'image/jpeg': 'jpg',
  'image/gif': 'gif',
  'image/webp': 'webp',
  'image/bmp': 'bmp',
  'image/svg+xml': 'svg',
};

async function onUpload(files) {
  if (!props.docPath) return '请先打开一个文件';
  const sel = window.getSelection();
  let range = sel && sel.rangeCount ? sel.getRangeAt(0).cloneRange() : null;
  let err = '';
  for (const f of files) {
    if (!f || !f.type.startsWith('image/')) {
      err = '仅支持粘贴/拖入图片';
      continue;
    }
    try {
      const ext = IMG_EXT[f.type] || (f.name.match(/\.([a-z0-9]+)$/i)?.[1] || 'png').toLowerCase();
      const base =
        (f.name || 'image')
          .replace(/\.[^.]+$/, '')
          .replace(/[\\/:*?"<>|\s]+/g, '_')
          .slice(0, 40) || 'image';
      const name = `${base}-${Date.now()}-${Math.floor(Math.random() * 1000)}.${ext}`;
      const data = await fileToBase64(f);
      const rel = await invoke('save_image', { docPath: props.docPath, name, data });
      if (range && vdRef.value?.contains(range.startContainer) && sel) {
        sel.removeAllRanges();
        sel.addRange(range);
      }
      document.execCommand('insertHTML', false, `<img alt="${base.replace(/"/g, '')}" src="${rel}" />`);
      if (sel && sel.rangeCount) range = sel.getRangeAt(0).cloneRange();
      fixImages();
    } catch (e) {
      err = String(e);
    }
  }
  setTimeout(() => {
    fixImages();
    flush();
  }, 50);
  return err || null;
}

function createVditor() {
  if (vditor || !vdRef.value) return;
  vdApplied = props.modelValue || '';
  vditor = new Vditor(vdRef.value, {
    mode: 'wysiwyg',
    cdn: '/vditor',
    lang: 'zh_CN',
    value: vdApplied,
    height: '100%',
    cache: { enable: false },
    preview: {
      theme: { current: props.contentTheme, path: CONTENT_THEME_PATH },
      hljs: { style: props.codeTheme },
      // Vditor 用 preview.maxWidth 计算 wysiwyg 内联左右 padding，设大值避免正文被收窄，保持铺满
      maxWidth: 99999,
    },
    toolbar: [
      'headings',
      'bold',
      'italic',
      'strike',
      '|',
      'list',
      'ordered-list',
      'check',
      'quote',
      'line',
      'code',
      'inline-code',
      'link',
      'table',
      '|',
      'undo',
      'redo',
    ],
    upload: { handler: onUpload },
    input: onVdInput,
    after: () => {
      vdReady = true;
      syncBaseline();
      mountToolbar();
      fixImages();
      if (props.modelValue !== vdApplied) setVditorValue(props.modelValue);
    },
  });
}

// Flush edits that Vditor has not yet reported through its delayed input callback.
function flush() {
  if (props.mode !== 'wysiwyg' || !vditor || !vdReady) return;
  const value = normalizeMd(vditor.getValue());
  if (value !== vdBaseline) {
    vdBaseline = value;
    if (value !== props.modelValue) {
      vdEmitting = true;
      emit('update:modelValue', value);
    }
  }
}

function onSourceInput(e) {
  emit('update:modelValue', e.target.value);
}

function jumpToHeading(h) {
  if (props.mode === 'source') {
    const ta = taRef.value;
    if (!ta) return;
    const lines = (props.modelValue || '').split(/\r?\n/);
    let offset = 0;
    for (let i = 0; i < h.line && i < lines.length; i++) offset += lines[i].length + 1;
    ta.focus();
    ta.setSelectionRange(offset, offset);
    const lh = parseFloat(getComputedStyle(ta).lineHeight) || 22;
    ta.scrollTop = Math.max(0, h.line * lh - ta.clientHeight / 3);
    return;
  }
  if (props.mode === 'preview') {
    const hs = previewRef.value?.querySelectorAll('h1,h2,h3,h4,h5,h6') || [];
    hs[h.order]?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    return;
  }
  if (props.mode === 'wysiwyg') {
    const root = vdRef.value;
    if (!root) return;
    const hs = root.querySelectorAll(
      '.vditor-wysiwyg .vditor-reset h1,.vditor-wysiwyg .vditor-reset h2,.vditor-wysiwyg .vditor-reset h3,.vditor-wysiwyg .vditor-reset h4,.vditor-wysiwyg .vditor-reset h5,.vditor-wysiwyg .vditor-reset h6'
    );
    hs[h.order]?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  }
}

watch(
  () => props.mode,
  async (m) => {
    if (m === 'preview') renderPreview();
    if (m === 'wysiwyg') {
      await nextTick();
      if (!vditor) createVditor();
      else setVditorValue(props.modelValue);
    }
  },
  { immediate: true }
);

watch(
  () => props.modelValue,
  (val) => {
    if (vdEmitting) {
      vdEmitting = false;
      return;
    }
    if (props.mode === 'wysiwyg' && vditor) setVditorValue(val);
    if (props.mode === 'preview') renderPreview();
  }
);

watch(
  () => props.docPath,
  () => {
    if (props.mode === 'wysiwyg' && vditor) setTimeout(fixImages, 0);
  }
);

watch(
  () => [props.contentTheme, props.codeTheme],
  () => {
    if (vditor && vdReady) {
      vditor.setTheme('classic', props.contentTheme, props.codeTheme, CONTENT_THEME_PATH);
    }
  }
);


onBeforeUnmount(() => {
  if (vditor) {
    if (movedToolbar) {
      movedToolbar.remove();
      movedToolbar = null;
    }
    vditor.destroy();
    vditor = null;
  }
  if (movedPopover) {
    movedPopover.remove();
    movedPopover = null;
  }
});

function scrollTargets() {
  const list = [taRef.value, previewRef.value];
  if (vdRef.value) list.push(...vdRef.value.querySelectorAll('.vditor-reset'));
  return list.filter(Boolean);
}

function onPaneScroll() {
  showTop.value = scrollTargets().some((el) => el.scrollTop > 200);
}

function scrollToTop() {
  for (const el of scrollTargets()) {
    try {
      el.scrollTo({ top: 0, behavior: 'smooth' });
    } catch (e) {
      el.scrollTop = 0;
    }
  }
  showTop.value = false;
}

onMounted(() => {
  rootRef.value?.addEventListener('scroll', onPaneScroll, true);
});

onBeforeUnmount(() => {
  rootRef.value?.removeEventListener('scroll', onPaneScroll, true);
});

defineExpose({ flush, jumpToHeading });
</script>

<template>
  <div ref="rootRef" class="editor-pane">
    <div v-show="mode === 'source'" class="pane-body">
      <textarea
        ref="taRef"
        class="source-editor"
        :value="modelValue"
        spellcheck="false"
        placeholder="开始写 Markdown…"
        @input="onSourceInput"
      ></textarea>
    </div>
    <div v-show="mode === 'preview'" ref="previewRef" class="pane-body preview markdown-body" v-html="previewHtml"></div>
    <div v-show="mode === 'wysiwyg'" class="pane-body">
      <div ref="vdRef" class="vd-host"></div>
    </div>
    <button
      v-show="showTop"
      type="button"
      class="scroll-top-btn"
      title="滚动到顶部"
      aria-label="滚动到顶部"
      @click="scrollToTop"
    >
      <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
        <path d="M8 3l4.5 4.5-1.1 1.1L8.5 5.7V13H7.5V5.7L4.6 8.6 3.5 7.5z" fill="currentColor" />
      </svg>
    </button>
  </div>
</template>
