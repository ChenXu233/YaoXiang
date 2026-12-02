#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""gate-false-red-audit.py —— 门禁假红率回放（WBS P9 准入评估）

对一条只读静态门禁，取 dev 上最近 N 个已合入提交的树逐个回放，统计
「红了但当时已 review 通过」的比例。假红率 = 红 / 有效回放数。

判据来源：coding-rules 7.1「换一个正确实现，它会不会红」。本工具把「已合入
dev」当作「正确实现」的代理：门禁若在这些提交上红，说明它锚到了实现细节，
而不是性质。准入参考线：假红率 > 5% 不进门禁（WBS P9 收口口径）。

用法：
  python scripts/ci/gate-false-red-audit.py --commits 30
  python scripts/ci/gate-false-red-audit.py --commits 30 --gate boundary --gate obligations

实现：git archive <sha> 导出整树到临时目录，在该树内运行 <tree>/scripts/ci/<脚本>；
脚本不在该提交里 = 该门禁当时不存在，计入 skip（不是红）。
"""
import argparse
import os
import subprocess
import sys
import tarfile
import tempfile

GATES = {
    'boundary': ('scripts/ci/check-boundary.py', ['--strict']),
    'fanout': ('scripts/ci/check-fanout.py', ['--strict']),
    'concepts': ('scripts/ci/check-concepts.py', ['--strict']),
    'obligations': ('scripts/ci/check-obligations.py', []),
}


def repo_root():
    return os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def recent_commits(root, count):
    out = subprocess.check_output(
        ['git', '-C', root, 'log', '--first-parent', '--format=%h%x00%s', '-n', str(count), 'origin/dev'],
        text=True, encoding='utf-8', errors='replace')
    rows = []
    for line in out.splitlines():
        sha, _, subject = line.partition('\x00')
        rows.append((sha.strip(), subject.strip()))
    return rows


def export_tree(root, sha, dest):
    tar_path = os.path.join(dest, '..', sha + '.tar')
    subprocess.check_call(['git', '-C', root, 'archive', '--format=tar', '-o', tar_path, sha])
    with tarfile.open(tar_path) as tf:
        tf.extractall(dest)
    os.unlink(tar_path)


def tail_of(rel, tree):
    """调试用：把该门禁在本次回放里的最后一行输出带出来。"""
    proc = subprocess.run(
        [sys.executable, os.path.join(tree, rel)],
        cwd=tree, capture_output=True, text=True, encoding='utf-8', errors='replace')
    lines = [l for l in (proc.stdout + proc.stderr).splitlines() if l.strip()]
    return lines[-1][:160] if lines else '(no output)'


def install_current_script(root, tree, rel):
    """把当前仓库里的门禁脚本复制进回放树（准入评估的口径：用今天的判据量历史树）。"""
    src = os.path.join(root, rel)
    dst = os.path.join(tree, rel)
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    with open(src, 'rb') as f:
        data = f.read()
    with open(dst, 'wb') as f:
        f.write(data)


def run_gate(tree, rel, args):
    script = os.path.join(tree, rel)
    if not os.path.isfile(script):
        return None
    proc = subprocess.run(
        [sys.executable, script] + args,
        cwd=tree, capture_output=True, text=True, encoding='utf-8', errors='replace')
    return proc.returncode


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--commits', type=int, default=30)
    ap.add_argument('--gate', action='append', choices=sorted(GATES), default=None)
    ap.add_argument('--debug', action='store_true')
    ap.add_argument('--own-script', dest='current_script', action='store_false',
                    help='用该提交自带的门禁脚本（默认用当前仓库的脚本量历史树）')
    args = ap.parse_args()
    names = args.gate or sorted(GATES)
    root = repo_root()
    commits = recent_commits(root, args.commits)
    if not commits:
        print('没有可回放的提交（origin/dev 不可解析？）')
        return 2
    print('回放范围：origin/dev 最近 %d 个提交（%s..%s）' % (len(commits), commits[-1][0], commits[0][0]))
    stats = {n: {'red': [], 'ok': 0, 'skip': 0} for n in names}
    tmp_root = tempfile.mkdtemp(prefix='gate-replay-')
    try:
        for idx, (sha, subject) in enumerate(commits):
            tree = os.path.join(tmp_root, sha)
            os.makedirs(tree, exist_ok=True)
            export_tree(root, sha, tree)
            for name in names:
                rel, extra = GATES[name]
                if args.current_script:
                    install_current_script(root, tree, rel)
                rc = run_gate(tree, rel, extra)
                if rc is None:
                    stats[name]['skip'] += 1
                elif rc == 0:
                    stats[name]['ok'] += 1
                else:
                    stats[name]['red'].append(sha)
                    if args.debug:
                        print('    [%s] rc=%d %s' % (name, rc, tail_of(rel, tree)))
            print('  [%d/%d] %s %s' % (idx + 1, len(commits), sha, subject[:48]))
    finally:
        import shutil
        shutil.rmtree(tmp_root, ignore_errors=True)
    print('')
    print('%-12s %6s %6s %6s %8s' % ('gate', 'red', 'ok', 'skip', '假红率'))
    failed = False
    for name in names:
        s = stats[name]
        total = len(s['red']) + s['ok']
        rate = (100.0 * len(s['red']) / total) if total else 0.0
        print('%-12s %6d %6d %6d %7.1f%%' % (name, len(s['red']), s['ok'], s['skip'], rate))
        if rate > 5.0:
            failed = True
            print('  超线（>5%%）：%s' % ', '.join(s['red'][:8]))
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(main())
