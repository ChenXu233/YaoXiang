#!/usr/bin/env node
/**
 * 翻译结构对账（issue #618）。
 *
 * 判据：**渲染出来的标题序列**必须一致（层级逐位、数量相同）。不是「markdown 里
 * 有多少行像标题」，而是「按 CommonMark 的围栏规则解析后，哪些行真的会成为标题」——
 * 这一条是 2026-12-05 实证后改的：先前只比标题行与围栏标记数量，漏掉了「围栏长度
 * 不匹配导致区块范围不同」的一类（`rfc/accepted/011a-interface-implementation.md`
 * 的 en 侧 `## Lifecycle and Destination` 因此被吞进代码块，markdown 层看不出、
 * 建站后才暴露）。
 *
 * 围栏按 CommonMark 配对：开围栏记（字符, 长度），闭围栏要求同字符且长度 ≥ 开围栏；
 * 停在围栏里到文件尾 ⇒ 「未闭合」单独报告（它会吞掉后面整段）。
 *
 * 判据的另一半仍是「zh 是源、en 照抄结构」——但那只是**默认**，不是事实：
 * `commit-convention` 的实证是 zh 少了两个闭合围栏、en 反而正确。所以本脚本报的是
 * 「两页不一致」，**责任方要靠建站产物判定**（见 docs-rules「结构类问题先取渲染真值」）。
 *
 * `vpi gen` 自己也做同一件事（它按标题序号 remap 锚点，数量不一致时打
 * "heading-count mismatch ... remap skipped" 并跳过），所以本脚本的结论与它一致：
 * **结构漂移的文件，锚点修复一并失效**。
 *
 * 用法：
 *   node docs/scripts/check-translation-structure.mjs           # 报告
 *   node docs/scripts/check-translation-structure.mjs --check   # 有漂移则 exit 1
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseHeadings } from './fix-translated-anchors.mjs';

const DOCS_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const SRC = path.join(DOCS_ROOT, 'src');
const EN = path.join(SRC, 'en');

/**
 * 疑似 **setext 标题**事故：普通段落行**紧贴**着 `---` / `===`（中间没有空行）。
 *
 * CommonMark 会把这种组合当成「setext 标题」——整段文字直接变成 h2，而作者的本意
 * 多半是水平线。它是 2026-12-05 在 `rfc/accepted/011a-interface-implementation.md`
 * 实测发现的：zh 因此比 en 多渲染一个标题，markdown 层的「标题行」计数完全看不出。
 * 只看围栏外的行，并跳过 frontmatter。
 */
export function setextAccidents(markdown) {
  const lines = markdown.split(/\r?\n/);
  let start = 0;
  if (lines[0] && lines[0].trim() === '---') {
    for (let i = 1; i < lines.length; i += 1) {
      if (lines[i].trim() === '---') {
        start = i + 1;
        break;
      }
    }
  }
  const hits = [];
  let fence = null;
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    const m = /^ {0,3}(`{3,}|~{3,})/.exec(line);
    if (fence) {
      if (m && m[1][0] === fence.char && m[1].length >= fence.len && line.trim() === m[1]) fence = null;
      continue;
    }
    if (m) {
      fence = { char: m[1][0], len: m[1].length };
      continue;
    }
    if (i < start + 1 || !/^ {0,3}(-{3,}|={3,})\s*$/.test(line)) continue;
    const prev = lines[i - 1] ?? '';
    const head = prev.trimStart();
    if (head === '') continue;
    if (['#', '-', '*', '>', '|', '`', '!', '<', '=', '+'].includes(head[0])) continue;
    hits.push(i + 1);
  }
  return hits;
}
/**
 * 按 CommonMark 围栏规则解析，返回**会渲染成标题的层级序列**。
 *
 * 开围栏 = 行首（≤3 空格）连续的 ` 或 ~；闭围栏要求同字符、长度不小于开围栏、
 * 且整行只有围栏。围栏内的 `#` 行是代码，不计入。
 * 返回 unclosed 标记：停在围栏里到文件尾（会吞掉后面全部内容）。
 */
export function renderedHeadingLevels(markdown) {
  const levels = [];
  let fence = null;
  for (const line of markdown.split(/\r?\n/)) {
    const m = /^ {0,3}(`{3,}|~{3,})/.exec(line);
    if (fence) {
      if (m && m[1][0] === fence.char && m[1].length >= fence.len && line.trim() === m[1]) {
        fence = null;
      }
      continue;
    }
    if (m) {
      fence = { char: m[1][0], len: m[1].length };
      continue;
    }
    const h = /^(#{1,6})\s+(.*)$/.exec(line);
    if (h) levels.push(h[1].length);
  }
  return { levels, unclosed: fence !== null, setextAccidents: setextAccidents(markdown) };
}

function walk(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (['en', 'node_modules', '.vitepress', 'archive'].includes(entry.name)) continue;
      walk(full, out);
    } else if (entry.name.endsWith('.md')) {
      out.push(full);
    }
  }
  return out;
}

export function structureDrift(zhMarkdown, enMarkdown) {
  const zh = renderedHeadingLevels(zhMarkdown);
  const en = renderedHeadingLevels(enMarkdown);
  const drift = [];
  if (zh.unclosed) drift.push('zh 侧有未闭合的围栏（会吞掉后面全部内容）');
  if (en.unclosed) drift.push('en 侧有未闭合的围栏（会吞掉后面全部内容）');
  if (zh.setextAccidents.length > 0) {
    drift.push(`zh 侧第 ${zh.setextAccidents.join('、')} 行疑似 setext 标题事故（段落与 --- 之间缺空行）`);
  }
  if (en.setextAccidents.length > 0) {
    drift.push(`en 侧第 ${en.setextAccidents.join('、')} 行疑似 setext 标题事故（段落与 --- 之间缺空行）`);
  }
  if (zh.levels.length !== en.levels.length) {
    drift.push(`渲染标题数 zh ${zh.levels.length} / en ${en.levels.length}`);
  } else {
    for (let i = 0; i < zh.levels.length; i += 1) {
      if (zh.levels[i] !== en.levels[i]) {
        drift.push(`第 ${i} 个渲染标题层级 zh L${zh.levels[i]} / en L${en.levels[i]}`);
        break;
      }
    }
  }
  return drift;
}

function main() {
  const check = process.argv.includes('--check');
  let drifted = 0;
  let scanned = 0;
  for (const zhPath of walk(SRC)) {
    const rel = path.relative(SRC, zhPath);
    const enPath = path.join(EN, rel);
    if (!fs.existsSync(enPath)) continue;
    scanned += 1;
    const drift = structureDrift(
      fs.readFileSync(zhPath, 'utf8'),
      fs.readFileSync(enPath, 'utf8'),
    );
    if (drift.length === 0) continue;
    drifted += 1;
    console.log(`[structure] ${rel}: ${drift.join('；')}`);
  }
  console.log(`[structure] 扫描 ${scanned} 对，漂移 ${drifted} 个`);
  if (check && drifted > 0) {
    console.error(
      `[structure] ${drifted} 个 en 页面与 zh 结构不一致（翻译漂移，锚点修复会跳过这些文件）`,
    );
    process.exit(1);
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}
