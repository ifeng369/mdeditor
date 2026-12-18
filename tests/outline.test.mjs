import test from 'node:test';
import assert from 'node:assert/strict';
import { parseOutline } from '../src/outline.js';

test('extracts headings with level, line and order', () => {
  const md = '# 标题一\n\n正文\n\n## 二级 *强调*\n\n### 三级\n';
  const out = parseOutline(md);
  assert.deepEqual(
    out.map((h) => [h.level, h.text, h.line, h.order]),
    [
      [1, '标题一', 0, 0],
      [2, '二级 强调', 4, 1],
      [3, '三级', 6, 2],
    ]
  );
});

test('ignores headings inside fenced code blocks', () => {
  const md = '# 外层\n```md\n# 代码块里的标题\n```\n~~~\n## 也忽略\n~~~\n## 真的标题\n';
  const out = parseOutline(md);
  assert.deepEqual(
    out.map((h) => h.text),
    ['外层', '真的标题']
  );
});

test('handles # without space and CRLF', () => {
  assert.equal(parseOutline('#没有空格\r\n# 有空格\r\n').length, 1);
});
