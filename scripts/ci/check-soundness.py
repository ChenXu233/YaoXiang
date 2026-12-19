#!/usr/bin/env python3
"""check-soundness: 健全性探针——「check 通过 ⇒ run 不得出现 E0–E5 同族错误」（#486）

判据（宽口径 E0–E5）
--------------------
判据面 = 三处语料，与语料差分基线的记录集同源：
  * `tests/yaoxiang`（语言可用性语料）、`src/std/tests`（库测试）；
  * `tests/yaoxiang-multifile/<case>/main.yx`（项目夹具入口；E3005 / E3020 / E3022
    三条 `// expect: compile-error` 的健全性判据面就在这一层）。
对每条语料在**其所在目录**为 cwd 跑 `check`：
  * `check` 退出码非 0 ⇒ 该语料不进判据面（负控面：编译期已经报错，run 的行为不在
    本探针判定范围），只计入「check 未通过」；
  * `check` 退出码 0 ⇒ 再跑 `run`，从输出里抓 `error [EXXXX]`；只要出现 E0–E5 族
    （词法/语法 E0、类型 E1、语义 E2、代码生成 E3、泛型 E4、模块 E5）即记一处分叉。

族 → 类别权威源
----------------
`src/util/diagnostic/codes/mod.rs` 的 `ErrorCategory` 枚举（E0=Lexer/Parser、E1=TypeCheck、
E2=Semantic、E3=Codegen、E4=Generic、E5=Module、E6=Runtime、E7=Io、E8=Internal、W1=Warning）。
本脚本启动时解析该文件拿到映射，解析不到就 exit 3——不把族映射硬编码成第二份事实。

三个已实测的坑（判据正确性依赖它们）
------------------------------------
1. **必须先剥 ANSI 再抓码**：诊断带颜色转义（`\x1b[31merror\x1b[0m [\x1b[1mE6007\x1b[0m]`），
   不剥一个码都读不到，判据会「假绿」。
2. **不按退出码判**：`run` 退出 1 可能零诊断（「main 未被调用」= exit 1 + 两行提示），
   按退出码判会把这种正常形态记成分叉；反过来 run 退出 0 也可能带诊断。本脚本只看码。
3. **诊断可能挂在别的文件上**：`check` 在项目内按 project root 归组，错误位置不一定是
   被指定的那个文件。故整段 stdout+stderr 全扫，不按文件名过滤。

当前状态：已翻闸（pre-commit 与 CI 阻塞；2026-11-06）
----------------------------------------------------
三种形态：
  * `--strict`：**门禁形态**（pre-commit entry 与 CI Test job 用它），分叉 > 0 即 exit 1，
    环境问题 exit 3；
  * 默认（无参数）：手工排查形态，分叉只打印、exit 0；环境问题仍 exit 3；
  * `--report-only`：应急排查形态，连环境问题也不阻塞（exit 恒 0）——**不进任何门禁**。
pre-commit 里挂的是 `--strict`，只在暂存区含语料 `.yx` 时触发（实测 415 条 ≈ 35 s）；
CI 的 Test job 每次推送都跑（`Soundness probe` 步）。
翻闸后**任何**让 check/run 分叉的改动都会阻塞提交；确有正当理由的临时放过走
coding-rules 第五部分（`// reason:` + 豁免计数进门禁报告），**不得**把 entry 改回 report-only。

翻闸判据（三条都已满足，证据：2026-11-06 翻闸轮实测）
-----------------------------------------------------
1. 三类已知分叉在语料上归零：**E3022**（bin 项目 main 带参，check=0 / run=E3022）、
   **E3020**（有 manifest 未声明 `[run] main` 且无 main 绑定，check=0 / run=E3020）、
   **E3005**（check 不读 `yaoxiang.toml` 的 `[mono]`：`max_depth = 1` 时 run 按上限 1
   报错，check 仍按默认 100 放过，同一程序 check=0 / run=E3005）。
   **进度（2026-11-06）**：三类全修——E3005（`[mono]` 贯通到 check 链）、E3020 /
   E3022（入口契约判定补进 check），语料上的分叉已归零（实测 0 处）；三套夹具转为
   「check 与 run 同口径」的回归守卫（任一处判据被退回 ⇒ 探针重新报出分叉）。
   这三类的入库判据面是三套项目夹具（`tests/yaoxiang-multifile/e3005-*`、
   `e3020-*`、`e3022-*`，2026-12-03 由已退役的 `tests/project-corpus/` 迁入），
   以 `// expect: compile-error` 入库：check 侧判据被退回时，`yx_multifile_runner`
   的 expect 判据与本探针同时转红；
2. 变异自证：去掉 `src/driver/program.rs` 的 `CHECK_STAGES` 里的 `Stage::Typecheck`
   并重编 `cargo build --bin yaoxiang-rs`，本探针必须报出分叉；还原后归零、补丁前后
   blob 一致；
3. 耗时进得了门禁预算（实测见提交说明；`--jobs` 控制并发）。

用法
----
    python scripts/ci/check-soundness.py                 # 手工排查（默认），分叉只打印 exit 0
    python scripts/ci/check-soundness.py --strict        # 门禁形态（pre-commit 与 CI 用它）：有分叉即 exit 1
    python scripts/ci/check-soundness.py --json          # 机器可读摘要
    python scripts/ci/check-soundness.py --bin <path>    # 指定 CLI 二进制（变异自证用）
    python scripts/ci/check-soundness.py --root <path>   # 指定仓库根
    python scripts/ci/check-soundness.py --jobs 8        # 并发数（默认 8，1 = 顺序）
    python scripts/ci/check-soundness.py --report-only   # 应急排查：任何情况都不阻塞（不进门禁）
    python scripts/ci/check-soundness.py --corpus <dir>  # 额外语料根：喂场景做复现/自证
    python scripts/ci/check-soundness.py --from-probe <jsonl>  # 从语料差分 JSONL 判定（CI 用）

--from-probe 数据来源与判定面
-----------------------------
corpus_probe（examples/corpus_probe.rs）对与 CORPUS_ROOTS 同源的三层语料
逐文件执行 check/run，JSONL 每行一文件：{"file", "expectation",
"check": {exit, diagnostics}, "run": {exit, stdout, diagnostics, stderr}}。
check/run 均以被测文件所在目录为 cwd，与执行模式使用同一项目发现契约。
behavior 与 runtime-error 记录同时含 check、run；compile-error 记录在 check 非零时只含
check，check 为零时也含 run（健全性分叉只能由这次 run 观察）。
diagnostics 已由探针完成 ANSI 剥离与码解析（capture_check / capture_run），
run 步对 stdout+stderr 合并解析。本模式对 JSONL 纯解析：
负控面 = check.exit != 0；判据面 = check.exit == 0 的记录，扫 run.diagnostics
码前缀 ∈ E0–E5 即分叉——与 probe_file 单点同构。缺 check、check 通过却缺 run、
重复文件等 schema 缺陷一律 exit 3，不得悄悄转入负控面。
CI 的 Test job 在 corpus parity 步之后消费 target/corpus-current.jsonl：
同一份执行产物复用，不再重复执行这些 check/run。pre-commit 不用本模式
（暂存的语料可能是未提交的新文件，JSONL 里还没有它，必须独立执行）。
文件集对账：JSONL 与 CORPUS_ROOTS 枚举不一致即 exit 3（数据源过期 /
schema 变更的硬闸，防「绿但空」）。

退出码：0 = 默认 / --report-only（不论分叉数）；1 = --strict 且分叉 > 0；
3 = 环境错误（默认与 --strict 下；--report-only 恒 0）。
"""
from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]

BIN_NAME = "yaoxiang-rs"

# 判据面：三处，合计 = 语料差分基线的记录数（tests/yaoxiang + src/std/tests +
# tests/yaoxiang-multifile 的入口 main.yx）。
CORPUS_ROOTS: tuple[tuple[str, str], ...] = (
    ("tests/yaoxiang", "**/*.yx"),
    ("src/std/tests", "**/*.yx"),
    ("tests/yaoxiang-multifile", "**/main.yx"),
)

# 健全性面 = E0–E5；E6 运行时、E7 I/O、E8 内部、W1 警告不算分叉
SOUNDNESS_FAMILIES: tuple[str, ...] = ("E0", "E1", "E2", "E3", "E4", "E5")

# CI 内 --from-probe 消费的探针产物默认路径（ci.yml 的 corpus parity 步写出）
PROBE_JSONL_DEFAULT = "target/corpus-current.jsonl"

ANSI_RE = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
ERROR_CODE_RE = re.compile(r"error\s*\[\s*(E\d{4})\s*\]")
# ErrorCategory 枚举条目：`    Lexer,     // E0xxx: 词法分析`
CATEGORY_RE = re.compile(r"^\s+(\w+),\s*//\s*(W?E\d)xxx:", re.MULTILINE)

DEFAULT_TIMEOUT = 60.0


class ToolError(Exception):
    """环境错误（退出码 3）。"""


def force_utf8_stdio() -> None:
    """统一 UTF-8 输出：Windows 控制台默认 cp936，中文报告会乱码。"""
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8", errors="replace")
        except (AttributeError, ValueError):
            pass


def strip_ansi(text: str) -> str:
    """剥掉颜色/样式转义——不剥的话 `error [E1002]` 一个都匹配不到。"""
    return ANSI_RE.sub("", text)


def resolve_bin(root: Path, explicit: str | None) -> Path:
    if explicit:
        path = Path(explicit)
        if not path.is_absolute():
            path = root / path
        if not path.is_file():
            raise ToolError(f"指定的二进制不存在：{path}")
        return path
    for name in (BIN_NAME + ".exe", BIN_NAME):
        candidate = root / "target" / "debug" / name
        if candidate.is_file():
            return candidate
    raise ToolError(
        f"找不到 {root / 'target' / 'debug' / BIN_NAME}：先跑 cargo build --bin {BIN_NAME}"
    )


def load_categories(root: Path) -> dict[str, tuple[str, ...]]:
    """解析 ErrorCategory 枚举，得到族前缀 → 类别名的权威映射。"""
    path = root / "src" / "util" / "diagnostic" / "codes" / "mod.rs"
    if not path.is_file():
        raise ToolError(f"读不到族→类别权威源：{path}")
    text = path.read_text(encoding="utf-8")
    families: dict[str, list[str]] = {}
    for category, prefix in CATEGORY_RE.findall(text):
        families.setdefault(prefix, []).append(category)
    if not all(family in families for family in SOUNDNESS_FAMILIES):
        raise ToolError(
            f"从 {path} 解析不出完整的 E0–E5 族映射（实际拿到 {sorted(families)}）"
            "——门禁赖以判族的权威源变了，先修解析再跑"
        )
    return {prefix: tuple(names) for prefix, names in sorted(families.items())}


def discover_corpus(root: Path, extra_roots: list[str]) -> list[tuple[str, Path]]:
    """枚举语料：返回 (来源标签, 文件路径) 列表。

    `extra_roots` 是 --corpus 传入的额外语料根（按 **/*.yx 枚举）：用来把
    「项目形态的场景」喂给探针做复现/自证，**不改官方语料**。
    """
    found: list[tuple[str, Path]] = []
    for label, pattern in CORPUS_ROOTS:
        base = root / label
        if not base.is_dir():
            raise ToolError(f"语料目录不存在：{base}")
        found.extend((label, path) for path in sorted(base.glob(pattern)))
    for raw in extra_roots:
        base = Path(raw)
        if not base.is_absolute():
            base = root / base
        if not base.is_dir():
            raise ToolError(f"--corpus 目录不存在：{base}")
        paths = sorted(base.glob("**/*.yx"))
        if not paths:
            raise ToolError(f"--corpus 目录里没有 .yx：{base}")
        found.extend((raw, path) for path in paths)
    if not found:
        raise ToolError("语料枚举为空：判据会「绿但空」，先检查 CORPUS_ROOTS 的 glob")
    return found


def run_cli(
    binary: Path, subcommand: str, filename: str, cwd: Path, timeout: float
) -> tuple[int, str, bool]:
    """执行一次 CLI。返回 (退出码, stdout+stderr, 是否超时)。"""
    try:
        proc = subprocess.run(
            [str(binary), subcommand, filename],
            cwd=str(cwd),
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
        )
    except subprocess.TimeoutExpired as exc:
        partial = ""
        for chunk in (exc.stdout, exc.stderr):
            if isinstance(chunk, bytes):
                partial += chunk.decode("utf-8", "replace")
            elif chunk:
                partial += chunk
        return -1, partial, True
    return proc.returncode, proc.stdout + "\n" + proc.stderr, False

def probe_file(binary: Path, corpus_label: str, path: Path, root: Path, timeout: float) -> dict:
    """单条语料：check → （通过才）run → 抓码 → 按族判。"""
    record = {
        "file": path.relative_to(root).as_posix(),
        "corpus": corpus_label,
        "check_exit": None,
        "check_timeout": False,
        "check_passed": False,
        "run_exit": None,
        "run_timeout": False,
        "codes": [],
        "divergences": [],
    }
    code, _out, timed_out = run_cli(binary, "check", path.name, path.parent, timeout)
    record["check_exit"] = code
    record["check_timeout"] = timed_out
    record["check_passed"] = code == 0 and not timed_out
    if not record["check_passed"]:
        return record
    code, out, timed_out = run_cli(binary, "run", path.name, path.parent, timeout)
    record["run_exit"] = code
    record["run_timeout"] = timed_out
    text = strip_ansi(out)  # 坑 1：不剥 ANSI 一个码都读不到
    codes = sorted(set(ERROR_CODE_RE.findall(text)))
    record["codes"] = codes
    record["divergences"] = [c for c in codes if c[:2] in SOUNDNESS_FAMILIES]
    return record


def load_probe_records(jsonl_path: Path) -> list[dict]:
    """读语料差分 JSONL：每行一文件，含 expectation / check / run 结构。"""
    if not jsonl_path.is_file():
        raise ToolError(f"语料差分 JSONL 不存在：{jsonl_path}——先跑 corpus_probe 生成")
    records: list[dict] = []
    with jsonl_path.open(encoding="utf-8") as handle:
        for line_no, line in enumerate(handle, 1):
            line = line.strip()
            if not line:
                continue
            try:
                records.append(json.loads(line))
            except json.JSONDecodeError as exc:
                raise ToolError(f"{jsonl_path}:{line_no} 不是合法 JSON：{exc}")
    if not records:
        raise ToolError(f"{jsonl_path} 为空——探针没有执行任何语料，先检查生成步骤")
    return records


def probe_records_from_jsonl(
    records: list[dict], root: Path
) -> list[dict]:
    """把 JSONL 记录映射成本脚本的 record 形态，判定与 probe_file 单点同构。

    判据面 = check.exit == 0（与 probe_file 的负控面语义一致：check 退出码
    非 0 的语料不进判据面，只计入 check 未通过）；run 码来源 =
    run.diagnostics 的 [code, file, line] 首元——探针已剥 ANSI 并排序，
    本处不重复解析，只取码判族（坑 1 已由探针单点解决）。
    """
    expected = {
        path.relative_to(root).as_posix(): label
        for label, path in discover_corpus(root, [])
    }
    mapped: list[dict] = []
    seen: set[str] = set()
    for item in records:
        if not isinstance(item, dict):
            raise ToolError("JSONL 记录不是对象——探针 schema 变了，先修解析")
        rel = item.get("file")
        if not rel:
            raise ToolError("JSONL 记录缺 file 字段——探针 schema 变了，先修解析")
        if rel in seen:
            raise ToolError(f"JSONL 文件重复：{rel}——探针记录集不是一文件一行")
        seen.add(rel)
        check = item.get("check")
        run = item.get("run")
        if not isinstance(check, dict) or not isinstance(check.get("exit"), int):
            raise ToolError(f"{rel}: JSONL 记录缺 check.exit——无法判定是否进入健全性判据面")
        check_exit = check["exit"]
        check_passed = check_exit == 0
        if check_passed and not isinstance(run, dict):
            raise ToolError(f"{rel}: check 通过但 JSONL 记录缺 run——不得按无分叉放行")
        run_exit = run.get("exit") if isinstance(run, dict) else None
        codes: list[str] = []
        if isinstance(run, dict):
            diagnostics = run.get("diagnostics")
            if check_passed and not isinstance(diagnostics, list):
                raise ToolError(f"{rel}: check 通过但 run.diagnostics 不是列表——探针 schema 变了")
            for diag in diagnostics or []:
                if not isinstance(diag, (list, tuple)) or not diag:
                    raise ToolError(f"{rel}: run.diagnostics 含非 [code, file, line] 条目")
                code = str(diag[0])
                if re.fullmatch(r"W\d{4}", code):
                    continue
                if not re.fullmatch(r"E\d{4}", code):
                    raise ToolError(f"{rel}: run.diagnostics 含未知诊断码 {code!r}")
                # 与执行模式 ERROR_CODE_RE 同口径：warning 不进入错误码摘要。
                codes.append(code)
        codes = sorted(set(codes))
        divergences = [c for c in codes if c[:2] in SOUNDNESS_FAMILIES]
        mapped.append(
            {
                "file": rel,
                "corpus": expected.get(rel, "unknown"),
                "check_exit": check_exit,
                "check_timeout": False,
                "check_passed": check_passed,
                "run_exit": run_exit,
                "run_timeout": False,
                "codes": codes,
                "divergences": divergences,
            }
        )
    # 文件集对账：JSONL 与 CORPUS_ROOTS 枚举不一致 = 数据源过期或 schema 变更
    got = {r["file"] for r in mapped}
    missing = sorted(set(expected) - got)
    extra = sorted(got - set(expected))
    if missing or extra:
        raise ToolError(
            "JSONL 文件集与当前语料不一致（数据源过期或探针 schema 变更）：\n"
            f"  缺失 {len(missing)} 条：{missing[:5]}{'...' if len(missing) > 5 else ''}\n"
            f"  多出 {len(extra)} 条：{extra[:5]}{'...' if len(extra) > 5 else ''}\n"
            "  重新生成： cargo run --quiet --example corpus_probe > target/corpus-current.jsonl"
        )
    return mapped


def summarize(records: list[dict], categories: dict[str, tuple[str, ...]]) -> dict:
    passed = [r for r in records if r["check_passed"]]
    diverged = [r for r in passed if r["divergences"]]
    by_code: dict[str, int] = {}
    by_family: dict[str, int] = {}
    for record in diverged:
        for code in record["divergences"]:
            by_code[code] = by_code.get(code, 0) + 1
            by_family[code[:2]] = by_family.get(code[:2], 0) + 1
    runtime_only = [r for r in passed if r["codes"] and not r["divergences"]]
    silent_failure = [r for r in passed if r["run_exit"] not in (0, None) and not r["codes"]]
    labels: list[str] = []
    for label, _ in CORPUS_ROOTS:
        if label not in labels:
            labels.append(label)
    for record in records:  # --corpus 传入的额外根
        if record["corpus"] not in labels:
            labels.append(record["corpus"])
    return {
        "corpus": len(records),
        "corpus_by_root": {label: sum(1 for r in records if r["corpus"] == label) for label in labels},
        "check_passed": len(passed),
        "check_failed": len(records) - len(passed),
        "check_timeouts": sum(1 for r in records if r["check_timeout"]),
        "run_timeouts": sum(1 for r in passed if r["run_timeout"]),
        "divergence_count": len(diverged),
        "divergences": [
            {
                "file": r["file"],
                "run_exit": r["run_exit"],
                "codes": r["divergences"],
                "families": sorted({c[:2] for c in r["divergences"]}),
            }
            for r in diverged
        ],
        "by_code": dict(sorted(by_code.items())),
        "by_family": dict(sorted(by_family.items())),
        "families": {key: list(names) for key, names in categories.items()},
        "runtime_only": len(runtime_only),
        "silent_failure_no_code": len(silent_failure),
    }


def print_report(
    summary: dict,
    categories: dict[str, tuple[str, ...]],
    binary: str,
    elapsed: float,
    jobs: int,
    mode: str = "default",
    cli_note: str = " × 2 次 CLI",
) -> None:
    roots = " / ".join(f"{label} {count}" for label, count in summary["corpus_by_root"].items())
    print(f"[soundness] 语料 {summary['corpus']} 条：{roots}")
    print(f"[soundness] 数据源：{binary}；族→类别权威源：src/util/diagnostic/codes/mod.rs")
    print(
        f"[soundness] 判定面：check 通过 {summary['check_passed']} 条；"
        f"check 未通过 {summary['check_failed']} 条（负控面，不判）"
    )
    print(f"[soundness] 分叉 {summary['divergence_count']} 处（check 通过但 run 报 E0–E5 同族错误）：")
    for item in summary["divergences"]:
        names = "、".join(
            name for family in item["families"] for name in categories.get(family, ())
        )
        print(
            f"  - {item['file']}  run_exit={item['run_exit']}  "
            f"{' '.join(item['codes'])}（{names}）"
        )
    by_code = " · ".join(f"{code} {count}" for code, count in summary["by_code"].items()) or "（无）"
    by_family = (
        " · ".join(
            f"{family} {count}（{'、'.join(categories.get(family, ()))}）"
            for family, count in summary["by_family"].items()
        )
        or "（无）"
    )
    print(f"[soundness] 按码：{by_code}")
    print(f"[soundness] 按族：{by_family}")
    print(
        f"[soundness] 附：run 退出≠0 但零 error 码 {summary['silent_failure_no_code']} 条"
        "（设计形态：如「main 未被调用」= exit 1 + 提示；不判——见脚本头第 2 条）"
    )
    print(
        f"[soundness] 附：只出现 E6–E8 码 {summary['runtime_only']} 条"
        "（运行时 / I/O / 内部，不在健全性面）"
    )
    if summary["check_timeouts"] or summary["run_timeouts"]:
        print(
            f"[soundness] 附：超时 check {summary['check_timeouts']} 次 / run {summary['run_timeouts']} 次"
            "（--timeout 调整）"
        )
    print(f"[soundness] 耗时 {elapsed:.1f}s（{summary['corpus']} 条语料{cli_note}，jobs={jobs}）")
    if summary["divergence_count"]:
        # 结论行必须按形态如实报——audit 时把 strict 说成「不阻塞」等于假绿
        verdict = {
            "strict": "[soundness] strict：分叉 > 0 ⇒ exit 1（门禁形态，本条阻塞提交）",
            "report-only": "[soundness] report-only：本轮不阻塞（分叉非零也只 exit 0）；"
            "翻闸判据见脚本头「翻转成阻塞的判据」",
        }.get(mode, "[soundness] 手工排查形态：分叉只打印、exit 0；门禁形态用 --strict")
        print(verdict)
    else:
        print("[soundness] OK：check 通过的语料在 run 上未出现 E0–E5 同族错误")


def main(argv=None) -> int:
    force_utf8_stdio()
    parser = argparse.ArgumentParser(
        description="健全性探针：check 通过 ⇒ run 不得出现 E0–E5 同族错误"
        "（默认手工排查 exit 0；门禁用 --strict）"
    )
    parser.add_argument("--root", default=None, help="仓库根（默认脚本所在仓库）")
    parser.add_argument("--bin", default=None, help="CLI 二进制（默认 target/debug/yaoxiang-rs[.exe]）")
    parser.add_argument("--strict", action="store_true", help="分叉 > 0 时 exit 1（门禁形态，pre-commit 用）")
    parser.add_argument(
        "--report-only",
        action="store_true",
        help="任何情况都 exit 0（应急排查形态，不进任何门禁）：连环境错误也不阻塞",
    )
    parser.add_argument("--json", action="store_true", help="输出机器可读摘要")
    parser.add_argument("--jobs", type=int, default=8, help="并发 CLI 调用数（默认 8；1 = 顺序）")
    parser.add_argument(
        "--corpus",
        action="append",
        default=[],
        metavar="DIR",
        help="额外语料根（可重复，按 **/*.yx 枚举）：把项目形态的场景喂给探针做复现，不改官方语料",
    )
    parser.add_argument("--timeout", type=float, default=DEFAULT_TIMEOUT, help="单次 CLI 超时秒数")
    parser.add_argument(
        "--from-probe",
        metavar="JSONL",
        default=None,
        nargs="?",
        const=PROBE_JSONL_DEFAULT,
        help="从语料差分 JSONL 判定（不执行 CLI），缺省 target/corpus-current.jsonl；"
        "CI Test job 用它消费 corpus parity 步产物",
    )
    args = parser.parse_args(argv)

    if args.strict and args.report_only:
        parser.error("--strict 与 --report-only 互斥")
    if args.from_probe and args.corpus:
        parser.error("--from-probe 与 --corpus 互斥：JSONL 只覆盖 CORPUS_ROOTS 的官方语料")
    root = Path(args.root).resolve() if args.root else REPO_ROOT
    jobs = max(1, args.jobs)
    started = time.monotonic()
    try:
        categories = load_categories(root)
        # --from-probe 不执行 CLI,二进制可以不存在——只在对拍/执行模式解析
        binary = None if args.from_probe else resolve_bin(root, args.bin)
        if args.from_probe:
            jsonl_path = Path(args.from_probe)
            if not jsonl_path.is_absolute():
                jsonl_path = root / jsonl_path
            records = probe_records_from_jsonl(load_probe_records(jsonl_path), root)
        else:
            corpus = discover_corpus(root, args.corpus)
            with ThreadPoolExecutor(max_workers=jobs) as pool:
                records = list(
                    pool.map(
                        lambda item: probe_file(binary, item[0], item[1], root, args.timeout),
                        corpus,
                    )
                )
    except ToolError as exc:
        print(f"[error] {exc}", file=sys.stderr)
        return 0 if args.report_only else 3

    elapsed = time.monotonic() - started

    summary = summarize(records, categories)
    summary["elapsed_secs"] = round(elapsed, 2)
    summary["jobs"] = jobs
    summary["mode"] = "from-probe" if args.from_probe else "execute"
    if args.json:
        print(json.dumps(summary, ensure_ascii=False, indent=2))
    else:
        mode = "strict" if args.strict else ("report-only" if args.report_only else "default")
        source = f"JSONL:{jsonl_path}" if args.from_probe else str(binary)
        cli_note = " × JSONL 解析" if args.from_probe else " × 2 次 CLI"
        print_report(summary, categories, source, elapsed, jobs, mode, cli_note)

    if args.strict and summary["divergence_count"]:
        return 1
    return 0  # 默认与 --report-only 都不阻塞


if __name__ == "__main__":
    sys.exit(main())
