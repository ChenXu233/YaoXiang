#!/usr/bin/env node
/**
 * 翻译结构对账（issue #618）。
 *
 * 判据：bot 翻译**不得**改动标题结构——zh 与 en 的标题数量与层级序列必须一致，
 * 围栏标记（``` / ~~~）的数量与开合顺序也必须一致。这不是文风偏好：
 *
 * - 标题数不一致 ⇒ 页面的目录/锚点索引与源文脱节（多出来的章节在侧栏里可见）；
 * - 围栏标记被改写（3 反引号 → 4 反引号）⇒ 代码块提前闭合，后面的正文被当成代码块，
 *   或者代码块内容被当成正文（第 #618 条报的正是这两种）。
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

/** 围栏标记序列（只记「开/合」与字符，不记语言标签）。 */
function fenceMarkers(markdown) {
  const marks = [];
  for (const line of markdown.split(/\r?\n/)) {
    const m = /^\s*(`{3,}|~{3,})/.exec(line);
    if (m) marks.push(m[1]);
  }
  return marks;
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
  const zhHeads = parseHeadings(zhMarkdown).map((h) => h.level);
  const enHeads = parseHeadings(enMarkdown).map((h) => h.level);
  const drift = [];
  if (zhHeads.length !== enHeads.length) {
    drift.push(`标题数 zh ${zhHeads.length} / en ${enHeads.length}`);
  } else {
    for (let i = 0; i < zhHeads.length; i += 1) {
      if (zhHeads[i] !== enHeads[i]) {
        drift.push(`第 ${i} 个标题层级 zh L${zhHeads[i]} / en L${enHeads[i]}`);
        break;
      }
    }
  }
  // 围栏只看「数量一致 + 开合字符一致」：**长度允许不同**——把一段内含代码块的
  // 示例包起来时，用四个反引号是 Markdown 的正确写法（嵌套围栏），不是结构漂移。
  // （2026-12-05 核实：`commit-convention` 的 en 曾因此被误判，实际是 zh 少了两个
  //  闭合围栏。）
  const zhFences = fenceMarkers(zhMarkdown);
  const enFences = fenceMarkers(enMarkdown);
  if (zhFences.length !== enFences.length) {
    drift.push(`围栏标记数 zh ${zhFences.length} / en ${enFences.length}`);
  } else {
    for (let i = 0; i < zhFences.length; i += 1) {
      if (zhFences[i][0] !== enFences[i][0]) {
        drift.push(`第 ${i} 个围栏开合字符 zh '${zhFences[i][0]}' / en '${enFences[i][0]}'`);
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
