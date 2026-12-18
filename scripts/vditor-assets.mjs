import { cpSync, mkdirSync, rmSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const src = join(root, 'node_modules/vditor/dist');
const dst = join(root, 'public/vditor/dist');
rmSync(join(root, 'public/vditor'), { recursive: true, force: true });
for (const item of [
  'js/lute',
  'js/i18n',
  'js/icons',
  'js/highlight.js/highlight.min.js',
  'js/highlight.js/third-languages.js',
  'js/highlight.js/styles',
  'images/emoji',
  'css/content-theme',
]) {
  mkdirSync(dirname(join(dst, item)), { recursive: true });
  cpSync(join(src, item), join(dst, item), { recursive: true });
}
console.log('vditor assets copied to public/vditor/dist');
