//! Z3 SMT 求解器后端
//!
//! 使用预生成的 FFI 绑定（z3_ffi.rs），不依赖 z3-sys crate。
//! 内部持有 Z3_context 裸指针，通过外部 Mutex 保证互斥访问。

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::fmt;
use std::path::PathBuf;

use super::ast::{SMTCommand, SMTExpr, SMTModel, SMTResult, SMTSort};
use super::disk_cache::{compute_proof_cache_key, DiskProofCache};
use crate::util::content_hash::ContentHash;

/// 缓存条目上限（#375）：触顶整体清空。SMT 查询的局部性随编译阶段迁移，
/// 全清是最简单的保守策略；命中率经 `cache_stats` 计数器观测
/// （的「缓存命中率可观测」判据在此落地）。
pub(crate) const CACHE_CAP: usize = 8192;

/// Z3 后端——封装 Z3 context 和 solver 生命周期
///
/// 内部持有 `super::z3_ffi::Z3_context` 裸指针，通过外部 Mutex 保证互斥访问。
/// SMT 查询结果采用两级缓存：
/// - L1 进程内 `RefCell<HashMap<ContentHash, SMTResult>>`（触顶整体清空，见 #375）；
/// - L2 跨进程内容寻址磁盘缓存（[`DiskProofCache`]，按 SHA-256 + Z3 版本盐值隔离）。
pub struct Z3Backend {
    ctx: super::z3_ffi::Z3_context,
    z3_version: String,
    cache: RefCell<HashMap<ContentHash, SMTResult>>,
    disk_cache: Option<DiskProofCache>,
    /// 缓存命中计数（含 L1 内存命中与 L2 磁盘命中；Mutex 串行化访问下 Cell 足够）
    cache_hits: std::cell::Cell<u64>,
    /// L2 磁盘缓存命中计数（用于跨进程持久化命中观测）
    disk_cache_hits: std::cell::Cell<u64>,
    /// 缓存未命中计数（实际触发 Z3 求解的次数）
    cache_misses: std::cell::Cell<u64>,
}

// SAFETY: Z3Backend 通过 `Mutex` 访问，确保同一时刻只有一个线程使用 Z3 context。
// Z3 C API 的每个 context 是独立的，互斥访问下跨线程安全。
unsafe impl Send for Z3Backend {}

/// `Solver` 抽象实现——使上层不再依赖 Z3 具体类型（RFC-027 §8）。
///
/// 注意：**不**实现 `Sync`。内部 `RefCell` 缓存与 Z3 context 都禁止并发访问，
/// 并发必须经 `Mutex` 串行化（进程级共享单例见 `backend.rs` 的 `with_shared_solver`）。
impl super::backend::Solver for Z3Backend {
    fn solve(
        &self,
        commands: &[SMTCommand],
        timeout_ms: u64,
    ) -> SMTResult {
        // 委托给固有方法，避免递归
        Z3Backend::solve(self, commands, timeout_ms)
    }

    /// 缓存命中/未命中计数。
    ///
    /// Z3 后端有实例内缓存，故恒为 `Some`；经 `&dyn Solver` 读取时
    /// 无缓存的后端给 `None`（trait 默认实现），读取口在 `backend.rs`。
    fn cache_stats(&self) -> Option<(u64, u64)> {
        Some((self.cache_hits.get(), self.cache_misses.get()))
    }
}

impl fmt::Debug for Z3Backend {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        f.debug_struct("Z3Backend")
            .field("ctx", &(self.ctx as usize))
            .finish()
    }
}

/// Z3 初始化/运行时错误
#[derive(Debug)]
pub enum Z3Error {
    InitFailed(String),
}

impl std::fmt::Display for Z3Error {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        match self {
            Z3Error::InitFailed(msg) => write!(f, "Z3 init failed: {}", msg),
        }
    }
}

/// Z3 错误处理器——替换**默认**实现。
///
/// 默认实现在出错时 `printf` 后 `exit(1)`：一条 ill-sorted 命令就能杀死整个
/// 编译器进程（的进程级崩溃面）。装上本 sink 后，出错的 API 调用按
/// Z3 约定返回 0/null 并把错误码留在 context 里，[`Z3Backend::execute`] 在每个
/// 关键调用后检查 `Z3_get_error_code` 并降级为 `SMTResult::Unknown`。
///
/// 刻意不打印：编译器的 stdout/stderr 有稳定的诊断格式，Z3 的裸报文不是诊断。
/// 错误码只进 `tracing::debug!`（排障用），用户可见的 `Unknown.reason` 由
/// [`z3_failure`] 给出用户域措辞——该串会经 `UnprovenReason::BeyondKernel`
/// 落到 E4023 的 `{reason}` 槽。
extern "C" fn z3_error_sink(
    _ctx: super::z3_ffi::Z3_context,
    _code: i32,
) {
}

/// Z3 拒绝调用时的**用户域**失败说明（进 `SMTResult::Unknown` 的 reason）。
///
/// 该串会经 `UnprovenReason::BeyondKernel` 进入 E4023 的 `{reason}` 槽，是
/// **用户可见文案**（`verdict.rs`：BeyondKernel 的载荷由构造方给出用户域措辞），
/// 因此不带错误码、不描述求解器内部机理；错误码交给 `tracing::debug!` 留给排障。
///
/// `code == Z3_OK` 表示「调用返回了空句柄但没给错误码」——同样按未知处理。
fn z3_failure(code: i32) -> String {
    if code == super::z3_ffi::Z3_OK {
        tracing::debug!("Z3 未给错误码但返回空句柄：命令无法构造，按未知降级");
        "求解器未能构造该查询，按未知处理".to_string()
    } else {
        tracing::debug!("Z3 拒绝命令（error code {code}）：按未知降级");
        "求解器无法处理该查询（内部排序或参数不合法），按未知处理".to_string()
    }
}

impl Z3Backend {
    /// 创建 Z3 实例（默认启用跨进程持久化证明缓存策略）。整个编译过程只调用一次。
    pub fn new() -> Result<Self, Z3Error> {
        let z3_version = query_z3_version();
        let disk_cache = DiskProofCache::open_default(z3_version.clone());
        Self::new_with_disk_cache(z3_version, disk_cache)
    }

    /// 创建绑定到指定磁盘缓存目录（或 `None` 仅内存缓存）的 Z3 实例。
    pub fn with_disk_cache_dir(cache_dir: Option<PathBuf>) -> Result<Self, Z3Error> {
        let z3_version = query_z3_version();
        let disk_cache = cache_dir.map(|dir| DiskProofCache::new(dir, z3_version.clone()));
        Self::new_with_disk_cache(z3_version, disk_cache)
    }

    fn new_with_disk_cache(
        z3_version: String,
        disk_cache: Option<DiskProofCache>,
    ) -> Result<Self, Z3Error> {
        unsafe {
            let cfg = super::z3_ffi::Z3_mk_config();
            let ctx = super::z3_ffi::Z3_mk_context(cfg);
            super::z3_ffi::Z3_del_config(cfg);

            if ctx.is_null() {
                return Err(Z3Error::InitFailed("Z3_mk_context returned null".into()));
            }

            // 默认错误处理器在出错时 printf + exit(1)——整台编译器
            // 随一条 ill-sorted 命令终止。换成 sink 后错误变成可检查的 error code。
            super::z3_ffi::Z3_set_error_handler(ctx, Some(z3_error_sink));

            Ok(Z3Backend {
                ctx,
                z3_version,
                cache: RefCell::new(HashMap::new()),
                disk_cache,
                cache_hits: std::cell::Cell::new(0),
                disk_cache_hits: std::cell::Cell::new(0),
                cache_misses: std::cell::Cell::new(0),
            })
        }
    }

    /// 读取当前链接 Z3 的完整版本字符串（用于缓存键盐值）。
    pub fn z3_version(&self) -> &str {
        &self.z3_version
    }

    /// 读取 L2 磁盘持久化缓存命中次数。
    pub fn disk_cache_hits(&self) -> u64 {
        self.disk_cache_hits.get()
    }

    /// 发送 SMT 命令序列，返回求解结果
    pub fn solve(
        &self,
        commands: &[SMTCommand],
        timeout_ms: u64,
    ) -> SMTResult {
        // 计算跨进程稳定的 SHA-256 缓存键（含格式版本 + Z3 版本盐 + 规范 SMT-LIB 序列）。
        let cache_key = compute_proof_cache_key(&self.z3_version, commands);

        // L1 内存缓存命中——直接返回
        if let Some(cached) = self.cache.borrow().get(&cache_key) {
            self.cache_hits.set(self.cache_hits.get() + 1);
            return cached.clone();
        }

        // L2 磁盘持久化缓存命中——回填 L1 并返回
        if let Some(cached) = self.disk_cache.as_ref().and_then(|dc| dc.get(&cache_key)) {
            self.cache_hits.set(self.cache_hits.get() + 1);
            self.disk_cache_hits.set(self.disk_cache_hits.get() + 1);
            let mut cache = self.cache.borrow_mut();
            evict_if_full(&mut cache);
            cache.insert(cache_key, cached.clone());
            return cached;
        }

        self.cache_misses.set(self.cache_misses.get() + 1);

        let result = unsafe {
            let solver = super::z3_ffi::Z3_mk_solver(self.ctx);
            super::z3_ffi::Z3_solver_inc_ref(self.ctx, solver);

            // 设置超时
            let timeout_str = timeout_ms.to_string();
            if let Ok(timeout_param) = CString::new(timeout_str) {
                let key = CString::new("timeout").unwrap();
                super::z3_ffi::Z3_update_param_value(
                    self.ctx,
                    key.as_ptr(),
                    timeout_param.as_ptr(),
                );
            }

            let outcome = self.execute(solver, commands);
            super::z3_ffi::Z3_solver_dec_ref(self.ctx, solver);
            // 任何 Z3 拒绝都按**未知**降级（Solver 契约：未知一律保守方向），
            // 绝不让错误冒泡成进程终止
            outcome.unwrap_or_else(|failure| SMTResult::Unknown { reason: failure })
        };

        // 写入缓存（触顶整体清空，见 CACHE_CAP）——仅确定性结果可入
        //（Unknown 是资源依赖的非确定性结果，缓存它会固化首次求解时的
        // 机器负载，见 should_cache 契约）
        if should_cache(&result) {
            let mut cache = self.cache.borrow_mut();
            evict_if_full(&mut cache);
            cache.insert(cache_key, result.clone());
            drop(cache);
            if let Some(dc) = self.disk_cache.as_ref() {
                dc.put(&cache_key, &result);
            }
        }
        result
    }

    /// 在给定 solver 上执行命令序列。
    ///
    /// `Err(失败说明)` = 某次 Z3 调用被拒绝（排序/参数不合法等），调用方据此
    /// 降级为 `SMTResult::Unknown`。这是的硬屏障：Z3 默认错误处理器
    /// 会 `exit(1)`，装了 sink 之后错误才成为可检查的 error code。
    ///
    /// 每个关键调用后都查 `Z3_get_error_code`：它读的是**最后一次 API 调用**
    /// 的错误码，而 Z3 在**每个 API 入口**复位错误状态（`Z3_get_error_code`
    /// 本身不复位）——所以检查必须**紧跟被检查的那次调用**，中间不插入任何
    /// Z3 调用，否则读到的是「最近一次调用没有错误」。一旦非 `Z3_OK` 立即
    /// 停止：不把空句柄继续喂给下一个 Z3 调用。
    ///
    /// # Safety
    /// 只由 `solve` 在 `unsafe` 块内调用；Z3 context 由外层 `Mutex` 串行化。
    unsafe fn execute(
        &self,
        solver: super::z3_ffi::Z3_solver,
        commands: &[SMTCommand],
    ) -> Result<SMTResult, String> {
        let ctx = self.ctx;

        // 检查点约定（全函数适用）：`Z3_get_error_code` 读的是**最后一次 API
        // 调用**的错误码，Z3 只在 API 入口复位错误状态（该函数自己不复位）——
        // 每个检查点都必须紧跟它要检查的那次调用，中间不插入任何 Z3 调用。

        // 1. 声明常量：排序来自 `DeclareConst`（不再空实现）。同一张表随后交给
        //    `expr_to_z3`，Bool 变量才不会退化成 Int 常量。
        let mut sorts: HashMap<String, SMTSort> = HashMap::new();
        for cmd in commands {
            if let SMTCommand::DeclareConst(name, sort) = cmd {
                sorts.insert(name.clone(), sort.clone());
            }
        }
        for (name, sort) in &sorts {
            let sym = super::z3_ffi::Z3_mk_string_symbol(
                ctx,
                CString::new(name.as_str()).unwrap().as_ptr(),
            );
            let ast = super::z3_ffi::Z3_mk_const(ctx, sym, sort_to_z3(ctx, sort));
            let code = super::z3_ffi::Z3_get_error_code(ctx);
            if code != super::z3_ffi::Z3_OK {
                return Err(z3_failure(code));
            }
            if ast.is_null() {
                return Err(z3_failure(super::z3_ffi::Z3_OK));
            }
        }

        // 2. 断言（假设 + 目标取反）。两次检查各自紧跟 `expr_to_z3` 与
        //    `Z3_solver_assert`（检查点约定见上方）。
        for cmd in commands {
            let SMTCommand::Assert(expr) = cmd else {
                continue;
            };
            let z3_expr = expr_to_z3(ctx, expr, &sorts);
            let code = super::z3_ffi::Z3_get_error_code(ctx);
            if code != super::z3_ffi::Z3_OK {
                return Err(z3_failure(code));
            }
            if z3_expr.is_null() {
                return Err(z3_failure(super::z3_ffi::Z3_OK));
            }
            super::z3_ffi::Z3_solver_assert(ctx, solver, z3_expr);
            let code = super::z3_ffi::Z3_get_error_code(ctx);
            if code != super::z3_ffi::Z3_OK {
                return Err(z3_failure(code));
            }
        }

        // 3. check-sat（检查紧跟该调用，见上方检查点约定）
        let z3_result = super::z3_ffi::Z3_solver_check(ctx, solver);
        let code = super::z3_ffi::Z3_get_error_code(ctx);
        if code != super::z3_ffi::Z3_OK {
            return Err(z3_failure(code));
        }

        Ok(match z3_result {
            super::z3_ffi::Z3_L_FALSE => SMTResult::Unsat,
            super::z3_ffi::Z3_L_TRUE => {
                // sat → 存在反例，解析 model
                let model = super::z3_ffi::Z3_solver_get_model(ctx, solver);
                let assignments = if !model.is_null() {
                    super::z3_ffi::Z3_model_inc_ref(ctx, model);
                    let assignments = parse_model(ctx, model);
                    super::z3_ffi::Z3_model_dec_ref(ctx, model);
                    assignments
                } else {
                    vec![]
                };
                SMTResult::Sat {
                    model: SMTModel { assignments },
                }
            }
            super::z3_ffi::Z3_L_UNDEF => {
                let reason = super::z3_ffi::Z3_solver_get_reason_unknown(ctx, solver);
                let reason_str = if !reason.is_null() {
                    c_str_to_string(reason)
                } else {
                    "timeout or incomplete theory".into()
                };
                SMTResult::Unknown { reason: reason_str }
            }
            _ => SMTResult::Unknown {
                reason: "unexpected Z3 result code".into(),
            },
        })
    }
}

/// 缓存触顶清空判定（#375）：条目数达到 [`CACHE_CAP`] 即整体清空。
/// 独立成函数以便单测覆盖边界（8192 次 Z3 求解在单测里不可接受）。
pub(crate) fn evict_if_full<K>(cache: &mut HashMap<K, SMTResult>) {
    if cache.len() >= CACHE_CAP {
        cache.clear();
    }
}

/// 读取当前链接的 Z3 完整版本字符串（用于跨版本缓存隔离）。
fn query_z3_version() -> String {
    unsafe {
        let raw = super::z3_ffi::Z3_get_full_version();
        if raw.is_null() {
            "unknown-z3".to_string()
        } else {
            c_str_to_string(raw)
        }
    }
}

/// 结果是否可缓存（缓存契约，#375 方向4 补遗）。
///
/// **只有确定性结果可缓存**（`Sat`/`Unsat`：同一查询任何时候求解结论相同）。
/// `Unknown` 是**资源依赖的非确定性结果**（超时/能力外）——缓存它会把
/// 「首次求解时的机器负载」固化为进程级事实：一次超时 → 该查询在本进程
/// 永远 Unknown → 消费端保守降级（E2031 族/回边不切断），同一项目不同
/// 负载下编译诊断不同。这正是求解器单例化的硬前置：进程级缓存一旦共享，
/// 被缓存的 Unknown 还会跨编译/跨测试传播。
///
/// 其余边界（写明的接受项）：
/// - 缓存键 = `Debug` 文本 + timeout 的 u64 哈希，无比对（碰撞概率 ~2⁻⁶⁴ 级，接受）；
///   同一查询不同 timeout 视为不同查询（timeout 入键）。
/// - `cache_stats` 计数在整体清空后**不清零**——命中率是进程累计语义。
/// - 上限管条数不管字节（`Sat` 携带的模型字符串不在计量内）。
pub(crate) fn should_cache(result: &SMTResult) -> bool {
    // Unknown（超时/能力外/异常码）是资源依赖的非确定性结果——不入缓存，
    // 让下一次求解在资源充裕时有机会给出确定结论。
    !matches!(result, SMTResult::Unknown { .. })
}

impl Drop for Z3Backend {
    fn drop(&mut self) {
        unsafe {
            super::z3_ffi::Z3_del_context(self.ctx);
        }
    }
}

/// SMTSort → Z3_sort
unsafe fn sort_to_z3(
    ctx: super::z3_ffi::Z3_context,
    sort: &SMTSort,
) -> super::z3_ffi::Z3_sort {
    match sort {
        SMTSort::Bool => super::z3_ffi::Z3_mk_bool_sort(ctx),
        SMTSort::Int => super::z3_ffi::Z3_mk_int_sort(ctx),
        SMTSort::Real => super::z3_ffi::Z3_mk_real_sort(ctx),
    }
}

/// 字符串是否是十进制整数字面量（可选前导负号 + 纯 ASCII 数字）。
///
/// Atom 通道的数字/变量判据（issue #561）：判据成立即整串原样交给
/// `Z3_mk_numeral`（任意精度），不经任何固定宽度解析——超过 i64 的字面量
/// 不再落自由变量、可 parse 但超 i32 的字面量不再被 `as i32` 截断。
/// 变量名（标识符）不可能全为数字（词法规则），与变量分支无歧义。
fn is_decimal_integer(s: &str) -> bool {
    let digits = s.strip_prefix('-').unwrap_or(s);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// SMTExpr → Z3_ast
unsafe fn expr_to_z3(
    ctx: super::z3_ffi::Z3_context,
    expr: &SMTExpr,
    sorts: &HashMap<String, SMTSort>,
) -> super::z3_ffi::Z3_ast {
    match expr {
        SMTExpr::Atom(s) => {
            if is_decimal_integer(s) {
                // 整数字面量：十进制串原样进 Z3_mk_numeral（任意精度，issue #561）。
                // 原实现 `parse::<i64>` 失败落自由变量（超 i64 字面量被当成变量，
                // #559 直评面 E4018 伪反例机理）、`as i32` 截断（超 i32 字面量
                // 判向失真）——两条失真一并消灭。
                super::z3_ffi::Z3_mk_numeral(
                    ctx,
                    CString::new(s.as_str()).unwrap().as_ptr(),
                    super::z3_ffi::Z3_mk_int_sort(ctx),
                )
            } else if s == "true" {
                super::z3_ffi::Z3_mk_true(ctx)
            } else if s == "false" {
                super::z3_ffi::Z3_mk_false(ctx)
            } else {
                // 变量引用：排序取自 `DeclareConst` 那张表。
                // 未声明者按 Int 兜底（内联查询/独立后端的既有口径）；
                // 声明为 Bool 的变量必须建成 Bool 常量——否则 `not`/`assert`
                // 收到 Int 实参，Z3 会拒绝该命令。
                let sort = sorts.get(s).cloned().unwrap_or(SMTSort::Int);
                let sym = super::z3_ffi::Z3_mk_string_symbol(
                    ctx,
                    CString::new(s.as_str()).unwrap().as_ptr(),
                );
                super::z3_ffi::Z3_mk_const(ctx, sym, sort_to_z3(ctx, &sort))
            }
        }
        SMTExpr::App(op, args) => {
            // 使用 Z3 内置操作创建表达式
            let z3_args: Vec<super::z3_ffi::Z3_ast> =
                args.iter().map(|a| expr_to_z3(ctx, a, sorts)).collect();
            let int_sort = super::z3_ffi::Z3_mk_int_sort(ctx);

            match op.as_str() {
                // 比较运算
                ">" => super::z3_ffi::Z3_mk_gt(ctx, z3_args[0], z3_args[1]),
                ">=" => super::z3_ffi::Z3_mk_ge(ctx, z3_args[0], z3_args[1]),
                "<" => super::z3_ffi::Z3_mk_lt(ctx, z3_args[0], z3_args[1]),
                "<=" => super::z3_ffi::Z3_mk_le(ctx, z3_args[0], z3_args[1]),

                // 逻辑运算
                "and" => {
                    if z3_args.len() == 1 {
                        z3_args[0]
                    } else {
                        super::z3_ffi::Z3_mk_and(ctx, z3_args.len() as u32, z3_args.as_ptr())
                    }
                }
                "or" => {
                    if z3_args.len() == 1 {
                        z3_args[0]
                    } else {
                        super::z3_ffi::Z3_mk_or(ctx, z3_args.len() as u32, z3_args.as_ptr())
                    }
                }
                "not" => super::z3_ffi::Z3_mk_not(ctx, z3_args[0]),

                // 算术运算
                "+" => super::z3_ffi::Z3_mk_add(ctx, z3_args.len() as u32, z3_args.as_ptr()),
                "-" => {
                    if z3_args.len() == 1 {
                        // 一元负号：`Z3_mk_sub` 官方语义是 `args[0] - ... - args[n-1]`，
                        // 单参数退化为恒等——取负必须走 `Z3_mk_unary_minus`
                        //（issue #561：修前负号整体丢失，`(- 5) > 0` 被判成 `5 > 0`）
                        super::z3_ffi::Z3_mk_unary_minus(ctx, z3_args[0])
                    } else {
                        super::z3_ffi::Z3_mk_sub(ctx, z3_args.len() as u32, z3_args.as_ptr())
                    }
                }
                "*" => super::z3_ffi::Z3_mk_mul(ctx, z3_args.len() as u32, z3_args.as_ptr()),
                "div" => super::z3_ffi::Z3_mk_div(ctx, z3_args[0], z3_args[1]),
                "mod" => super::z3_ffi::Z3_mk_mod(ctx, z3_args[0], z3_args[1]),

                // 等式
                "=" => super::z3_ffi::Z3_mk_eq(ctx, z3_args[0], z3_args[1]),
                "distinct" => {
                    super::z3_ffi::Z3_mk_distinct(ctx, z3_args.len() as u32, z3_args.as_ptr())
                }

                // 未知操作：创建未解释函数应用
                _ => {
                    let fn_sym = super::z3_ffi::Z3_mk_string_symbol(
                        ctx,
                        CString::new(op.as_str()).unwrap().as_ptr(),
                    );
                    let mut domain = vec![];
                    for _ in 0..z3_args.len() {
                        domain.push(int_sort);
                    }
                    let func_decl = super::z3_ffi::Z3_mk_func_decl(
                        ctx,
                        fn_sym,
                        z3_args.len() as u32,
                        domain.as_ptr(),
                        int_sort,
                    );
                    super::z3_ffi::Z3_mk_app(ctx, func_decl, z3_args.len() as u32, z3_args.as_ptr())
                }
            }
        }
        SMTExpr::Forall { vars, body } => {
            let z3_body = expr_to_z3(ctx, body, sorts);
            let bound: Vec<super::z3_ffi::Z3_app> = vars
                .iter()
                .map(|(name, sort)| {
                    let sym = super::z3_ffi::Z3_mk_string_symbol(
                        ctx,
                        CString::new(name.as_str()).unwrap().as_ptr(),
                    );
                    let z3_sort = sort_to_z3(ctx, sort);
                    let ast = super::z3_ffi::Z3_mk_const(ctx, sym, z3_sort);
                    super::z3_ffi::Z3_to_app(ctx, ast)
                })
                .collect();
            super::z3_ffi::Z3_mk_forall_const(
                ctx,
                0,
                bound.len() as u32,
                bound.as_ptr(),
                0,
                std::ptr::null(),
                z3_body,
            )
        }
        SMTExpr::Exists { vars, body } => {
            let z3_body = expr_to_z3(ctx, body, sorts);
            let bound: Vec<super::z3_ffi::Z3_app> = vars
                .iter()
                .map(|(name, sort)| {
                    let sym = super::z3_ffi::Z3_mk_string_symbol(
                        ctx,
                        CString::new(name.as_str()).unwrap().as_ptr(),
                    );
                    let z3_sort = sort_to_z3(ctx, sort);
                    let ast = super::z3_ffi::Z3_mk_const(ctx, sym, z3_sort);
                    super::z3_ffi::Z3_to_app(ctx, ast)
                })
                .collect();
            super::z3_ffi::Z3_mk_exists_const(
                ctx,
                0,
                bound.len() as u32,
                bound.as_ptr(),
                0,
                std::ptr::null(),
                z3_body,
            )
        }
    }
}

/// 解析 Z3 model，提取变量赋值
unsafe fn parse_model(
    ctx: super::z3_ffi::Z3_context,
    model: super::z3_ffi::Z3_model,
) -> Vec<(String, String)> {
    let mut assignments = Vec::new();
    let num_consts = super::z3_ffi::Z3_model_get_num_consts(ctx, model);

    for i in 0..num_consts {
        let func_decl = super::z3_ffi::Z3_model_get_const_decl(ctx, model, i);
        let name_sym = super::z3_ffi::Z3_get_decl_name(ctx, func_decl);
        let name = z3_symbol_to_string(ctx, name_sym);

        let interp = super::z3_ffi::Z3_model_get_const_interp(ctx, model, func_decl);
        if !interp.is_null() {
            let value_str = super::z3_ffi::Z3_ast_to_string(ctx, interp);
            let value = c_str_to_string(value_str);
            assignments.push((name, value));
        }
    }

    assignments
}

// --- 辅助函数 ---

/// Z3_symbol → String
unsafe fn z3_symbol_to_string(
    ctx: super::z3_ffi::Z3_context,
    sym: super::z3_ffi::Z3_symbol,
) -> String {
    let ptr = super::z3_ffi::Z3_get_symbol_string(ctx, sym);
    c_str_to_string(ptr)
}

/// Z3_string → String
unsafe fn c_str_to_string(ptr: super::z3_ffi::Z3_string) -> String {
    if ptr.is_null() {
        return "(null)".into();
    }
    CStr::from_ptr(ptr).to_string_lossy().into_owned()
}
