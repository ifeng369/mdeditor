export function parseOutline(md) {
  const out = [];
  let fence = null;
  const lines = String(md ?? '').split(/\r?\n/);
  lines.forEach((line, lineNo) => {
    const f = line.match(/^\s{0,3}(`{3,}|~{3,})/);
    if (f) {
      const ch = f[1][0];
      if (!fence) fence = ch;
      else if (fence === ch) fence = null;
      return;
    }
    if (fence) return;
    const m = line.match(/^\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*$/);
    if (m) {
      const text = m[2].replace(/[*_`~]/g, '').trim();
      out.push({ level: m[1].length, text: text || '(空标题)', line: lineNo, order: out.length });
    }
  });
  return out;
}
