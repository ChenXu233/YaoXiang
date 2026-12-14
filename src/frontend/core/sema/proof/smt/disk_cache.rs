//! 跨进程持久化 Z3 证明缓存（Phase 3 Slice 3.1）。
//!
//! 设计约束：
//! - 键由仓内唯一内容指纹单源 [`ContentHash`]（SHA-256）计算，输入包含：
//!   缓存格式版本号、Z3 运行时完整版本串、以及规范化 SMT-LIB 2.6 命令序列；
//!   不把 `timeout_ms` 混入确定性键，避免同公式因预算档位不同重复求解。
//! - 仅持久化确定性结果（`SMTResult::Unsat` / `SMTResult::Sat`）；`Unknown`
//!   永不落盘，也不从磁盘反序列化接受。
//! - 写盘采用「同分片目录临时文件 → 原子 rename」，并发编译互不损坏；任何
//!   磁盘读写或 JSON 损坏错误都静默降级为 cache miss，绝不阻断编译。

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::ast::{SMTCommand, SMTResult};
use crate::util::content_hash::ContentHash;

/// 磁盘缓存格式版本号：结构或键构造语义调整时递增。
pub const PROOF_CACHE_SCHEMA_VERSION: u32 = 1;

/// 环境变量覆盖键：设为 `off`/`0`/`false`/`none` 可显式禁用磁盘缓存。
pub const PROOF_CACHE_DIR_ENV: &str = "YAOXIANG_PROOF_CACHE_DIR";

/// 磁盘单条缓存记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct DiskCacheEntry {
    schema_version: u32,
    z3_version: String,
    key: String,
    result: SMTResult,
}

/// 基于规范化 SMT-LIB 文本与 Z3 版本盐值计算跨进程稳定的 SHA-256 缓存键。
pub fn compute_proof_cache_key(
    z3_version: &str,
    commands: &[SMTCommand],
) -> ContentHash {
    let mut canonical = String::with_capacity(128 + commands.len() * 32);
    let _ = writeln!(canonical, "schema={PROOF_CACHE_SCHEMA_VERSION}");
    let _ = writeln!(canonical, "z3={z3_version}");
    for cmd in commands {
        let _ = writeln!(canonical, "{cmd}");
    }
    ContentHash::of_text(&canonical)
}

/// 解析默认磁盘缓存目录。
///
/// 优先级：`YAOXIANG_PROOF_CACHE_DIR` 环境变量 > `~/.yaoxiang/cache/proof-v1`。
/// 在单元测试构建（`cfg(test)`）下，未显式设置环境变量时返回 `None`，避免测试
/// 污染用户主目录缓存或干扰进程内缓存命中率断言。
pub fn default_proof_cache_dir() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var(PROOF_CACHE_DIR_ENV) {
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("off")
            || trimmed == "0"
            || trimmed.eq_ignore_ascii_case("false")
            || trimmed.eq_ignore_ascii_case("none")
        {
            return None;
        }
        return Some(PathBuf::from(trimmed));
    }

    #[cfg(test)]
    {
        None
    }

    #[cfg(not(test))]
    {
        resolve_home_dir().map(|home| {
            home.join(".yaoxiang")
                .join("cache")
                .join(format!("proof-v{PROOF_CACHE_SCHEMA_VERSION}"))
        })
    }
}

#[cfg(not(test))]
fn resolve_home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// 基于内容寻址分片文件的持久化证明缓存。
#[derive(Debug, Clone)]
pub struct DiskProofCache {
    root: PathBuf,
    z3_version: String,
}

impl DiskProofCache {
    /// 打开指定根目录的磁盘证明缓存。
    pub fn new(
        root: PathBuf,
        z3_version: String,
    ) -> Self {
        Self { root, z3_version }
    }

    /// 按默认策略打开磁盘证明缓存（wasm32 或显式禁用时返回 `None`）。
    pub fn open_default(z3_version: String) -> Option<Self> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = z3_version;
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            default_proof_cache_dir().map(|root| Self::new(root, z3_version))
        }
    }

    /// 缓存根目录路径（供观测与测试检查）。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 单条记录的物理路径：`<root>/<hex[0..2]>/<hex>.json`。
    pub fn entry_path(
        &self,
        key: &ContentHash,
    ) -> PathBuf {
        let hex = key.to_hex();
        self.root.join(&hex[..2]).join(format!("{hex}.json"))
    }

    /// 查询磁盘缓存；任何 IO 失败、JSON 损坏、版本失配或非确定性结果均按 miss 返回 `None`。
    #[cfg(not(target_arch = "wasm32"))]
    pub fn get(
        &self,
        key: &ContentHash,
    ) -> Option<SMTResult> {
        let path = self.entry_path(key);
        let bytes = std::fs::read(&path).ok()?;
        let entry: DiskCacheEntry = serde_json::from_slice(&bytes).ok()?;
        if entry.schema_version != PROOF_CACHE_SCHEMA_VERSION
            || entry.z3_version != self.z3_version
            || entry.key != key.to_hex()
            || matches!(entry.result, SMTResult::Unknown { .. })
        {
            return None;
        }
        Some(entry.result)
    }

    #[cfg(target_arch = "wasm32")]
    pub fn get(
        &self,
        _key: &ContentHash,
    ) -> Option<SMTResult> {
        None
    }

    /// 将确定性求解结果原子写入磁盘缓存；`Unknown` 直接忽略，IO 异常静默降级。
    #[cfg(not(target_arch = "wasm32"))]
    pub fn put(
        &self,
        key: &ContentHash,
        result: &SMTResult,
    ) {
        if matches!(result, SMTResult::Unknown { .. }) {
            return;
        }
        let path = self.entry_path(key);
        let Some(shard_dir) = path.parent() else {
            return;
        };
        if std::fs::create_dir_all(shard_dir).is_err() {
            return;
        }
        let entry = DiskCacheEntry {
            schema_version: PROOF_CACHE_SCHEMA_VERSION,
            z3_version: self.z3_version.clone(),
            key: key.to_hex(),
            result: result.clone(),
        };
        let Ok(payload) = serde_json::to_vec(&entry) else {
            return;
        };
        let Ok(mut tmp) = tempfile::NamedTempFile::new_in(shard_dir) else {
            return;
        };
        use std::io::Write as _;
        if tmp.write_all(&payload).is_err() {
            return;
        }
        let _ = tmp.persist(&path);
    }

    #[cfg(target_arch = "wasm32")]
    pub fn put(
        &self,
        _key: &ContentHash,
        _result: &SMTResult,
    ) {
    }
}
