//! SMT 查询缓存上界与命中率计数测试 — #375 /
//!
//! #375: 缓存无上限随编译过程无界增长——触顶整体清空（evict_if_full）。
//!  「缓存命中率可观测」——cache_hits/cache_misses 计数。

#[cfg(not(target_arch = "wasm32"))]
use std::collections::HashMap;

#[cfg(not(target_arch = "wasm32"))]
use crate::frontend::core::sema::proof::smt::ast::SMTResult;
#[cfg(not(target_arch = "wasm32"))]
#[cfg(not(target_arch = "wasm32"))]
use crate::frontend::core::sema::proof::smt::z3_backend::{evict_if_full, CACHE_CAP};

/// 触顶清空边界：恰满 CAP 时下一次写入路径先清空，缓存永不越过上限
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_cache_eviction_clears_at_cap() {
    let mut cache: HashMap<u64, SMTResult> = HashMap::new();
    // 填到 CAP-1：未触顶，不清
    for i in 0..CACHE_CAP - 1 {
        cache.insert(i as u64, SMTResult::Unsat);
    }
    evict_if_full(&mut cache);
    assert_eq!(cache.len(), CACHE_CAP - 1, "未触顶不得清空");
    // 第 CAP 条进入后再次触发：必须整体清空（#375 的无界增长在此截断）
    cache.insert(u64::MAX, SMTResult::Unsat);
    assert_eq!(cache.len(), CACHE_CAP);
    evict_if_full(&mut cache);
    assert!(
        cache.is_empty(),
        "达到 CACHE_CAP 必须整体清空，实际 {} 条",
        cache.len()
    );
}

/// Unknown 不入缓存：资源依赖的非确定性结果不得固化（#375 方向4 补遗，
/// 求解器单例化硬前置）。此前 solve 对任何结果 insert——一次超时会把
/// 「首次求解时的机器负载」固化为进程级事实。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_unknown_result_is_never_cached() {
    use crate::frontend::core::sema::proof::smt::z3_backend::should_cache;

    // Arrange: 三种结果的典型形态
    let unknown = SMTResult::Unknown {
        reason: "timeout".to_string(),
    };
    let sat = SMTResult::Sat {
        model: crate::frontend::core::sema::proof::smt::ast::SMTModel {
            assignments: vec![("x".to_string(), "1".to_string())],
        },
    };
    let unsat = SMTResult::Unsat;

    // Act
    let unknown_cacheable = should_cache(&unknown);
    let sat_cacheable = should_cache(&sat);
    let unsat_cacheable = should_cache(&unsat);

    // Assert
    assert!(!unknown_cacheable, "Unknown（超时/能力外）不得入缓存");
    assert!(sat_cacheable, "Sat 是确定性结果，应可缓存");
    assert!(unsat_cacheable, "Unsat 是确定性结果，应可缓存");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_disk_proof_cache_persists_unsat_and_sat_across_fresh_backends() {
    use crate::frontend::core::sema::proof::smt::ast::{SMTCommand, SMTExpr, SMTSort};
    use crate::frontend::core::sema::proof::smt::backend::Solver;
    use crate::frontend::core::sema::proof::smt::z3_backend::Z3Backend;
    use tempfile::TempDir;

    // Arrange: 独立临时缓存目录 + 两条确定性查询（一条 Unsat、一条带反例模型的 Sat）
    let dir = TempDir::new().expect("创建临时证明缓存目录失败");
    let unsat_cmds = vec![
        SMTCommand::DeclareConst("x".into(), SMTSort::Int),
        SMTCommand::Assert(SMTExpr::App(
            ">".into(),
            vec![SMTExpr::Atom("x".into()), SMTExpr::Atom("0".into())],
        )),
        SMTCommand::Assert(SMTExpr::App(
            "<".into(),
            vec![SMTExpr::Atom("x".into()), SMTExpr::Atom("0".into())],
        )),
        SMTCommand::CheckSat,
    ];
    let sat_cmds = vec![
        SMTCommand::DeclareConst("y".into(), SMTSort::Int),
        SMTCommand::Assert(SMTExpr::App(
            "=".into(),
            vec![SMTExpr::Atom("y".into()), SMTExpr::Atom("42".into())],
        )),
        SMTCommand::CheckSat,
        SMTCommand::GetModel,
    ];

    // Act: 首个实例冷启动求解并落盘；第二个全新实例冷启动应全部走 L2 磁盘命中
    let first = Z3Backend::with_disk_cache_dir(Some(dir.path().to_path_buf()))
        .expect("首个 Z3Backend 初始化失败");
    let first_unsat = first.solve(&unsat_cmds, 1000);
    let first_sat = first.solve(&sat_cmds, 1000);
    drop(first);

    let second = Z3Backend::with_disk_cache_dir(Some(dir.path().to_path_buf()))
        .expect("第二个 Z3Backend 初始化失败");
    let second_unsat = second.solve(&unsat_cmds, 50);
    let second_sat = second.solve(&sat_cmds, 50);

    // Assert
    assert!(
        matches!(first_unsat, SMTResult::Unsat),
        "矛盾公式首次求解应为 Unsat，实际: {first_unsat:?}"
    );
    assert_eq!(
        second_unsat, first_unsat,
        "磁盘缓存命中返回的 Unsat 必须与真求解一致"
    );
    assert!(
        matches!(first_sat, SMTResult::Sat { .. }),
        "可满足公式首次求解应为 Sat，实际: {first_sat:?}"
    );
    assert_eq!(
        second_sat, first_sat,
        "磁盘缓存命中返回的 Sat 反例模型必须与真求解一致"
    );
    assert_eq!(
        second.disk_cache_hits(),
        2,
        "第二个全新实例的两次求解均应命中 L2 磁盘缓存"
    );
    assert_eq!(
        second.cache_stats(),
        Some((2, 0)),
        "第二个全新实例不应触发 Z3 未命中求解（hits=2, misses=0）"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_disk_proof_cache_never_persists_unknown_result() {
    use crate::frontend::core::sema::proof::smt::ast::{SMTCommand, SMTSort};
    use crate::frontend::core::sema::proof::smt::disk_cache::{
        compute_proof_cache_key, DiskProofCache,
    };
    use tempfile::TempDir;

    // Arrange
    let dir = TempDir::new().expect("创建临时证明缓存目录失败");
    let cache = DiskProofCache::new(dir.path().to_path_buf(), "Z3 4.16.0".to_string());
    let cmds = vec![
        SMTCommand::DeclareConst("u".into(), SMTSort::Int),
        SMTCommand::CheckSat,
    ];
    let key = compute_proof_cache_key("Z3 4.16.0", &cmds);

    // Act
    cache.put(
        &key,
        &SMTResult::Unknown {
            reason: "timeout".to_string(),
        },
    );

    // Assert
    assert!(
        !cache.entry_path(&key).exists(),
        "Unknown 结果绝不允许写入磁盘缓存文件"
    );
    assert!(
        cache.get(&key).is_none(),
        "未写入的 Unknown 键读取必须返回 None"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_disk_proof_cache_isolates_entries_by_z3_version_salt() {
    use crate::frontend::core::sema::proof::smt::ast::{SMTCommand, SMTSort};
    use crate::frontend::core::sema::proof::smt::disk_cache::{
        compute_proof_cache_key, DiskProofCache,
    };
    use tempfile::TempDir;

    // Arrange
    let dir = TempDir::new().expect("创建临时证明缓存目录失败");
    let cmds = vec![
        SMTCommand::DeclareConst("v".into(), SMTSort::Int),
        SMTCommand::CheckSat,
    ];
    let key_old = compute_proof_cache_key("Z3 4.15.0", &cmds);
    let key_new = compute_proof_cache_key("Z3 4.16.0", &cmds);
    let cache_old = DiskProofCache::new(dir.path().to_path_buf(), "Z3 4.15.0".to_string());
    let cache_new = DiskProofCache::new(dir.path().to_path_buf(), "Z3 4.16.0".to_string());

    // Act
    cache_old.put(&key_old, &SMTResult::Unsat);

    // Assert
    assert_ne!(
        key_old, key_new,
        "不同 Z3 版本盐值必须生成不同的 SHA-256 缓存键"
    );
    assert!(
        matches!(cache_old.get(&key_old), Some(SMTResult::Unsat)),
        "同版本缓存读取必须命中"
    );
    assert!(
        cache_new.get(&key_new).is_none(),
        "新 Z3 版本键不得误命中旧版本缓存"
    );
    assert!(
        cache_new.get(&key_old).is_none(),
        "即使传入旧键，版本字段失配时也必须拒绝命中"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_disk_proof_cache_tolerates_corrupted_json_entry() {
    use crate::frontend::core::sema::proof::smt::ast::{SMTCommand, SMTExpr, SMTSort};
    use crate::frontend::core::sema::proof::smt::disk_cache::{
        compute_proof_cache_key, DiskProofCache,
    };
    use crate::frontend::core::sema::proof::smt::z3_backend::Z3Backend;
    use tempfile::TempDir;

    // Arrange: 预先在对应分片路径写入损坏 JSON
    let dir = TempDir::new().expect("创建临时证明缓存目录失败");
    let backend = Z3Backend::with_disk_cache_dir(Some(dir.path().to_path_buf()))
        .expect("Z3Backend 初始化失败");
    let cmds = vec![
        SMTCommand::DeclareConst("k".into(), SMTSort::Int),
        SMTCommand::Assert(SMTExpr::App(
            ">".into(),
            vec![SMTExpr::Atom("k".into()), SMTExpr::Atom("1".into())],
        )),
        SMTCommand::Assert(SMTExpr::App(
            "<".into(),
            vec![SMTExpr::Atom("k".into()), SMTExpr::Atom("0".into())],
        )),
        SMTCommand::CheckSat,
    ];
    let key = compute_proof_cache_key(backend.z3_version(), &cmds);
    let cache = DiskProofCache::new(dir.path().to_path_buf(), backend.z3_version().to_string());
    let corrupt_path = cache.entry_path(&key);
    std::fs::create_dir_all(corrupt_path.parent().expect("分片父目录应存在"))
        .expect("创建分片目录失败");
    std::fs::write(&corrupt_path, b"{not valid json").expect("写入损坏缓存文件失败");

    // Act: 损坏文件应降级为 miss → 真求解 Unsat → 原子覆写修复磁盘条目
    let result = backend.solve(&cmds, 1000);
    let repaired = cache.get(&key);

    // Assert
    assert!(
        matches!(result, SMTResult::Unsat),
        "损坏缓存文件应静默降级并真求解得到 Unsat，实际: {result:?}"
    );
    assert_eq!(backend.disk_cache_hits(), 0, "损坏文件不得计为磁盘缓存命中");
    assert!(
        matches!(repaired, Some(SMTResult::Unsat)),
        "重求解后应以合法 JSON 原子覆写修复磁盘条目，实际: {repaired:?}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_disk_proof_cache_key_is_injective_for_atom_vs_app() {
    use crate::frontend::core::sema::proof::smt::ast::{SMTCommand, SMTExpr};
    use crate::frontend::core::sema::proof::smt::disk_cache::compute_proof_cache_key;
    use crate::frontend::core::sema::proof::smt::z3_backend::Z3Backend;
    use tempfile::TempDir;

    // Arrange: 两种 Display 文本完全相同但 AST 结构不同的查询（Codex B5 反例）：
    // - 查询 1：`(= (+ 1 1) 3)`（整数加法，恒 Unsat）
    // - 查询 2：`(= Atom("(+ 1 1)") 3)`（自由变量等式，Sat）
    let dir = TempDir::new().expect("创建临时证明缓存目录失败");
    let backend = Z3Backend::with_disk_cache_dir(Some(dir.path().to_path_buf()))
        .expect("Z3Backend 初始化失败");
    let app_cmds = vec![
        SMTCommand::Assert(SMTExpr::App(
            "=".into(),
            vec![
                SMTExpr::App(
                    "+".into(),
                    vec![SMTExpr::Atom("1".into()), SMTExpr::Atom("1".into())],
                ),
                SMTExpr::Atom("3".into()),
            ],
        )),
        SMTCommand::CheckSat,
    ];
    let atom_cmds = vec![
        SMTCommand::Assert(SMTExpr::App(
            "=".into(),
            vec![SMTExpr::Atom("(+ 1 1)".into()), SMTExpr::Atom("3".into())],
        )),
        SMTCommand::CheckSat,
    ];

    // Act
    let k_app = compute_proof_cache_key(backend.z3_version(), &app_cmds);
    let k_atom = compute_proof_cache_key(backend.z3_version(), &atom_cmds);
    let r_app = backend.solve(&app_cmds, 1000);
    let r_atom = backend.solve(&atom_cmds, 1000);

    // Assert
    assert_ne!(
        k_app, k_atom,
        "不同 AST 结构（App vs Atom）绝不能产生相同的缓存键"
    );
    assert!(
        matches!(r_app, SMTResult::Unsat),
        "1 + 1 == 3 必须返回 Unsat，实际: {r_app:?}"
    );
    assert!(
        matches!(r_atom, SMTResult::Sat { .. }),
        "自由变量 Atom(\"(+ 1 1)\") == 3 必须返回 Sat，不得误复用 Unsat 缓存，实际: {r_atom:?}"
    );
}
