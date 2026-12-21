#!/usr/bin/env python3
"""pre-commit prettier 门禁：对本次提交的 docs/ Markdown（zh 源文与 gh 页）跑 prettier --write。

为什么由本脚本包装（D0：格式判据的权威源是 docs/.prettierrc.json）：
- prettier 安装在 docs/ 的 node_modules，仓库根目录没有 package.json；
- pre-commit 传根目录相对路径，需映射成 docs/ 相对路径后再调 prettier；
- 豁免清单复用 docs/.prettierignore（生成器管辖页：错误码/警告码/包错误参考页、
  rfc/TRACKING.md、rfc/index.md、普查分布页），本脚本不另立平行表。

范围与 markdownlint 钩子一致：docs/ 下除排除目录外的 Markdown——站点 zh 源文
与 docs/gh 的 GitHub 页（两侧均手维护）。站点 en 镜像由 auto-translate 流水线
prettier --write 管理，本地不重复处理。

语义与 markdownlint --fix 相同：就地修复；文件被改动时退出 1，
pre-commit 提示「files were modified」，重新 git add 后再提交。
"""

from __future__ import annotations

import fnmatch
import os
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
DOCS = REPO / "docs"
IGNORE_FILE = DOCS / ".prettierignore"


def ignore_patterns() -> list[str]:
    """读 .prettierignore（gitignore 语法），返回去尾斜杠的模式列表。"""
    pats: list[str] = []
    for raw in IGNORE_FILE.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        pats.append(line.rstrip("/"))
    return pats


def is_ignored(rel: str, pats: list[str]) -> bool:
    """rel 是相对 docs/ 的 posix 路径；目录模式按前缀匹配，文件模式按 fnmatch。"""
    for pat in pats:
        if rel.startswith(pat + "/") or fnmatch.fnmatch(rel, pat):
            return True
    return False


def main(argv: list[str]) -> int:
    targets: list[str] = []
    pats = ignore_patterns()
    for arg in argv:
        p = Path(arg)
        if p.suffix != ".md":
            continue
        try:
            rel = p.resolve().relative_to(DOCS).as_posix()
        except ValueError:
            continue  # 不在 docs/ 下的文件不归本钩子管
        if is_ignored(rel, pats):
            continue
        targets.append(rel)
    if not targets:
        return 0

    ext = ".cmd" if os.name == "nt" else ""
    prettier_bin = DOCS / "node_modules" / ".bin" / f"prettier{ext}"
    if prettier_bin.exists():
        cmd = [str(prettier_bin)]
    else:
        cmd = ["pnpm", "-C", str(DOCS), "exec", "prettier"]
    cmd += [
        "--write",
        "--config", ".prettierrc.json",
        "--ignore-path", ".prettierignore",
        *targets,
    ]

    mtime_before = {t: (DOCS / t).stat().st_mtime for t in targets}
    proc = subprocess.run(cmd, cwd=DOCS)
    if proc.returncode != 0:
        print("[prettier-md] prettier 运行失败（exit %d）" % proc.returncode, file=sys.stderr)
        return proc.returncode

    changed = [t for t in targets if (DOCS / t).stat().st_mtime != mtime_before[t]]
    if changed:
        print("[prettier-md] 以下文件已被格式化，请重新 git add 后提交：")
        for t in changed:
            print(f"  {t}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
