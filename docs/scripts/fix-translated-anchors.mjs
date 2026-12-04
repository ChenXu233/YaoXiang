#!/usr/bin/env node
/**
 * 修复翻译镜像里的行内锚点（issue #576）。
 *
 * 背景：`vpi gen` 的翻译提示要求「relative links 逐字节不变」——行内锚点
 * `[文字](#标题)` 也是 `](...)` 的形状，于是 en 镜像把 zh 的**中文锚点**原样
 * 搬过去；英文页的标题已译成英文，`#分支类型规范` 在本页没有任何对应标题，
 * 锚点系统性失效。手工修 en 会被下一轮翻译覆盖，所以修复必须发生在**翻译之后**：
 * 本脚本挂在 `npx vpi gen` 之后运行（见 .github/workflows/auto-translate.yml）。
 *
 * 判据：bot 翻译不改标题结构——zh 与 en 的标题**顺序与数量一致**。于是按标题
 * 序号对齐 zh 锚点 → en 标题，是确定性的。
 *
 * 不依赖 slug 推导：给目标 en 标题补一个**显式 id**（VitePress 支持
 * `### Title {#custom-id}`，渲染时原样使用），再把锚点改写成该 id。这样
 * 结果与 VitePress 的 slugify 实现无关，也不会被 emoji / 标点 / 全角字符干扰。
 *
 * 只改「en 页里解析不到、但 zh 页里解析得到」的锚点；其余逐条打印原因
 * （宁可少改，不可错改）。脚本幂等：修好后再跑是空操作。
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const DOCS_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const SRC = path.join(DOCS_ROOT, 'src');
const EN = path.join(SRC, 'en');

const HEADING = /^(#{1,6})\s+(.*)$/;
const EXPLICIT_ID = /\{#[^}]+\}\s*$/;
const INLINE_ANCHOR = /\]\(#([^)]+)\)/g;
const FENCE = /^\s*(```|~~~)/;

/** 已写进标题的显式 id（`{#x}`）；没有则 null。 */
function explicitId(title) {
  const m = /\{#([^}]+)\}\s*$/.exec(title);
  return m ? m[1] : null;
}

/** 标题文本（去掉显式 id 段）。 */
function titleText(title) {
  return title.replace(/\s*\{#[^}]+\}\s*$/, '').trim();
}

/** 从英文标题生成稳定的 ASCII id（只作显式 id 的素材，不参与与 VitePress slug 的比较）。 */
function asciiId(title) {
  const base = titleText(title)
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
  return base || 'section';
}

/**
 * 解析标题：返回 [{ lineIndex, level, title, id }]——跳过围栏代码块里的 `#` 行
 * （bash 注释不是标题；这条不处理会把标题序号整体错位）。
 * `id` 优先取显式 id，否则 null（不推导 slug）。
 */
export function parseHeadings(markdown) {
  const rows = [];
  let inFence = false;
  const lines = markdown.split(/\r?\n/);
  lines.forEach((line, lineIndex) => {
    if (FENCE.test(line)) {
      inFence = !inFence;
      return;
    }
    if (inFence) return;
    const m = HEADING.exec(line);
    if (!m) return;
    rows.push({ lineIndex, level: m[1].length, title: m[2], id: explicitId(m[2]) });
  });
  return rows;
}

/** 归一化键：去掉 emoji 与标点，只留字母/数字，段间用连字符（emoji 前缀、全角标点、
 *  空格与连字符的写法差异都会被抹平，于是 `#-发版提交` 与 `🔖 发版提交` 同键）。 */
export function normalizeKey(text) {
  return text
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
    .replace(/[^\p{Letter}\p{Number}]+/gu, '-')
    .replace(/^-+|-+$/g, '');
}

/** zh 侧：标题归一化键 → 序号（用于把 `#中文锚点` 对回标题）。 */
function zhIndexByTitle(zhMarkdown) {
  const map = new Map();
  parseHeadings(zhMarkdown).forEach((row, index) => {
    const key = normalizeKey(titleText(row.title));
    if (!map.has(key)) map.set(key, index);
    if (row.id && !map.has(row.id)) map.set(row.id, index);
  });
  return map;
}

/** en 侧**已解析得到**的锚点集合（近似 VitePress 自动 slug：首尾连字符两种变体都收，
 *  目的是「别去动本来就能跳的链接」——宁可多判一个可解析，也不误改）。 */
function resolvableIds(enMarkdown) {
  const ids = new Set();
  for (const row of parseHeadings(enMarkdown)) {
    if (row.id) ids.add(row.id);
    const base = row.title
      .normalize('NFKD')
      .replace(/[\u0300-\u036f]/g, '')
      .replace(/[^\p{Letter}\p{Number}\s-]/gu, '')
      .toLowerCase();
    for (const variant of [base.trim(), base]) {
      ids.add(variant.replace(/\s+/g, '-'));
    }
  }
  return ids;
}

/**
 * 修一个 en 文件的失效 zh 锚点。
 * @returns {{text: string, fixes: object[], skipped: object[], addedIds: object[]}}
 */
export function fixFile(zhMarkdown, enMarkdown) {
  const zhIndex = zhIndexByTitle(zhMarkdown);
  const zhHeadings = parseHeadings(zhMarkdown);
  const enHeadings = parseHeadings(enMarkdown);
  const resolvable = resolvableIds(enMarkdown);
  const lines = enMarkdown.split(/\r?\n/);

  // 结构不对齐就不猜：标题数量或层级序列不一致 ⇒ 序号对齐的前提不成立，
  // 整文件跳过（交人工），宁可少改。
  if (zhHeadings.length !== enHeadings.length) {
    return {
      text: enMarkdown,
      fixes: [],
      skipped: [{ anchor: '(整文件)', why: `标题数不一致 zh ${zhHeadings.length} / en ${enHeadings.length}` }],
      addedIds: [],
    };
  }
  for (let i = 0; i < zhHeadings.length; i += 1) {
    if (zhHeadings[i].level !== enHeadings[i].level) {
      return {
        text: enMarkdown,
        fixes: [],
        skipped: [
          {
            anchor: '(整文件)',
            why: `第 ${i} 个标题层级不一致 zh L${zhHeadings[i].level} / en L${enHeadings[i].level}`,
          },
        ],
        addedIds: [],
      };
    }
  }
  const fixes = [];
  const skipped = [];
  const addedIds = [];

  // 先收集「需要改写的锚点 → 目标 en 标题序号」
  const plan = new Map();
  const targets = new Set();
  for (const m of enMarkdown.matchAll(INLINE_ANCHOR)) {
    const anchor = m[1];
    if (plan.has(anchor)) continue;
    if (resolvable.has(anchor)) continue; // en 页本来就跳得到
    // 只处理**带非 ASCII 字符**的锚点：那是「zh slug 被原样搬进 en」的确证形状。
    // 纯 ASCII 锚点解析不到时，成因可能是 VitePress slug（下划线/标点）或 zh 源码
    // 自己的失效链接——不在 #576 的判据内，逐条报出交人工，不猜。
    if (!/[^\x00-\x7f]/.test(anchor)) {
      skipped.push({ anchor, why: '纯 ASCII 锚点：成因不在「翻译搬运 zh slug」判据内' });
      continue;
    }
    const index = zhIndex.get(normalizeKey(anchor));
    if (index === undefined) {
      // zh 侧也没有对应标题：不是翻译漂移（是 zh 源码自己的失效锚点），不猜
      skipped.push({ anchor, why: 'zh 页里也没有对应标题' });
      continue;
    }
    if (index >= enHeadings.length) {
      skipped.push({ anchor, why: '标题序号在 en 页越界（结构被改过）' });
      continue;
    }
    plan.set(anchor, index);
    targets.add(index);
  }

  // 给目标标题补显式 id（同一标题只补一次）
  const taken = new Set(
    parseHeadings(enMarkdown)
      .map((h) => h.id)
      .filter(Boolean),
  );
  const idOf = new Map();
  for (const index of [...targets].sort((a, b) => a - b)) {
    const heading = enHeadings[index];
    if (heading.id) {
      idOf.set(index, heading.id);
      continue;
    }
    const base = asciiId(heading.title);
    let candidate = base;
    let n = 2;
    while (taken.has(candidate)) candidate = `${base}-${n++}`;
    taken.add(candidate);
    idOf.set(index, candidate);
    lines[heading.lineIndex] = `${lines[heading.lineIndex].trimEnd()} {#${candidate}}`;
    addedIds.push({ line: heading.lineIndex, text: heading.title, id: candidate });
  }

  let text = lines.join('\n');
  for (const [anchor, index] of plan) {
    const id = idOf.get(index);
    fixes.push({ from: anchor, to: id });
    text = text.split(`](#${anchor})`).join(`](#${id})`);
  }
  return { text, fixes, skipped, addedIds };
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

function main() {
  const apply = !process.argv.includes('--check');
  let changedFiles = 0;
  for (const zhPath of walk(SRC)) {
    const rel = path.relative(SRC, zhPath);
    const enPath = path.join(EN, rel);
    if (!fs.existsSync(enPath)) continue;
    const zh = fs.readFileSync(zhPath, 'utf8');
    const en = fs.readFileSync(enPath, 'utf8');
    const { text, fixes, skipped } = fixFile(zh, en);
    for (const s of skipped) console.log(`[fix-anchors] 跳过 ${rel} #${s.anchor}：${s.why}`);
    if (fixes.length === 0) continue;
    changedFiles += 1;
    const detail = fixes.map((f) => `  #${f.from} -> #${f.to}`).join('\n');
    if (apply) {
      fs.writeFileSync(enPath, text);
      console.log(`[fix-anchors] ${rel}: ${fixes.length} 处\n${detail}`);
    } else {
      console.log(`[fix-anchors] (check) ${rel}: 需修 ${fixes.length} 处\n${detail}`);
    }
  }
  if (!apply && changedFiles > 0) {
    console.error(
      `[fix-anchors] ${changedFiles} 个 en 文件仍有失效锚点（运行 node docs/scripts/fix-translated-anchors.mjs 修复）`,
    );
    process.exit(1);
  }
  console.log(`[fix-anchors] 完成：${changedFiles} 个文件`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}
