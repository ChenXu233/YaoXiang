//! Interpreter executor for YaoXiang bytecode
//!
//! This module implements the main interpreter that executes bytecode.
//! It follows the standard fetch-decode-execute cycle.

use crate::backends::common::value::{
    AsyncState, AsyncValue, FunctionId, FunctionValue, TaskId, ValueType,
};
use crate::backends::common::{compile_time_ffi_error, Heap, HeapValue, RuntimeValue};
use crate::backends::interpreter::ffi::FfiRegistry;
use crate::backends::interpreter::image::Image;
use crate::backends::interpreter::{Frame, PendingCall, ReturnTarget};
use crate::backends::runtime::engine::{
    sv, SyncValue, TaskCancelReason, TaskFailure, TaskMeta, TaskOutcome, TaskResult,
};
use crate::backends::runtime::{Runtime, RuntimeConfig, RuntimeFacadeError};
use crate::backends::{ExecutionState, ExecutorConfig, ExecutorError, ExecutorResult};
use crate::middle::bytecode::{BinaryOp, BytecodeFunction, CompareOp, ConstValue, Reg};
use crate::std::NativeContext;
use crate::tlog;
use crate::util::i18n::MSG;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

/// Maximum call stack depth
const DEFAULT_MAX_STACK_DEPTH: usize = 1024;

#[derive(Debug)]
pub enum InterpreterTask {
    Static {
        func_id: FunctionId,
        args: Vec<RuntimeValue>,
    },
    Native {
        func_name: String,
        args: Vec<RuntimeValue>,
    },
    Dyn {
        func: FunctionValue,
        args: Vec<RuntimeValue>,
    },
}

/// The YaoXiang bytecode interpreter
///
/// The interpreter loads bytecode modules and executes them instruction by instruction.
/// It maintains:
/// - A heap for dynamically allocated objects
/// - A call stack for function calls
/// - A constant pool for literals
pub struct Interpreter {
    /// 只读镜像：常量池、函数表、类型表、vtable（加载期建好，执行期不变）。
    ///
    /// 用 `Arc` 包裹：跨线程任务可直接共享同一份只读数据，
    /// 无需原先 `SendPtr` 裸指针 + `unsafe impl Send` 的绕道。
    pub(super) image: Arc<Image>,
    /// Heap for dynamic allocation
    pub(super) heap: Heap,
    /// Call stack
    pub(super) call_stack: Vec<Frame>,
    /// Current execution state
    pub(super) state: ExecutionState,
    /// 全局槽位（顶层绑定的运行时存储）。生命周期 = 一次 run：
    /// `execute_module` 按模块 globals 段大小初始化，模块初始化序列写入。
    pub(super) global_slots: Vec<RuntimeValue>,
    /// Configuration
    pub(super) config: ExecutorConfig,
    /// Breakpoints
    pub(super) breakpoints: HashMap<usize, ()>,
    /// FFI Registry for native function calls
    pub(super) ffi: FfiRegistry,
    /// Interpreter-side runtime configuration (defaults to current behavior).
    pub(super) runtime_config: RuntimeConfig,
    /// Runtime facade used for task scheduling (Embedded / Standard / Full).
    pub(super) rt: Runtime,
    /// Return value from the last Return/ReturnValue instruction.
    pub(super) last_return_value: RuntimeValue,
}

impl fmt::Debug for Interpreter {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        f.debug_struct("Interpreter")
            .field("image", &self.image)
            .field("heap", &self.heap)
            .field("call_stack", &self.call_stack)
            .field("state", &self.state)
            .field("config", &self.config)
            .field("breakpoints", &self.breakpoints)
            .field("ffi", &self.ffi)
            .field("last_return_value", &self.last_return_value)
            .finish()
    }
}

impl Default for Interpreter {
    fn default() -> Self {
        Self::new()
    }
}

impl Interpreter {
    /// Create a new interpreter with default configuration
    pub fn new() -> Self {
        Self::with_config(ExecutorConfig::default())
    }

    /// 读取全局槽位（顶层绑定的运行时值）。
    ///
    /// 供测试与 REPL 观察模块初始化结果（T1 基础设施的观察口）。
    pub fn global_slot(
        &self,
        idx: usize,
    ) -> Option<&RuntimeValue> {
        self.global_slots.get(idx)
    }

    /// Create an interpreter with custom configuration
    pub fn with_config(config: ExecutorConfig) -> Self {
        let runtime_config = RuntimeConfig::default();
        let rt = Runtime::new(RuntimeConfig {
            mode: runtime_config.mode,
            workers: runtime_config.workers,
        })
        .unwrap_or_else(|_| Runtime::new(RuntimeConfig::default()).unwrap());

        Self {
            image: Arc::new(Image::new()),
            heap: Heap::new(),
            call_stack: Vec::with_capacity(DEFAULT_MAX_STACK_DEPTH),
            state: ExecutionState::default(),
            global_slots: Vec::new(),
            config,
            breakpoints: HashMap::new(),
            ffi: FfiRegistry::with_std(),
            runtime_config,
            rt,
            last_return_value: RuntimeValue::Void,
        }
    }

    pub fn runtime_config(&self) -> &RuntimeConfig {
        &self.runtime_config
    }

    /// 按函数表索引执行，不经克隆。
    ///
    /// `local_count` 由调用方从 `Image` 查出传入（`Frame` 不持有函数体）。
    ///
    /// 以“帧深度回到入栈前”作为结束条件：帧原地驻留后 `call_stack` 可能
    /// 在返回时仍含外层帧（嵌套调用场景），不能以栈空为结束条件。
    pub(super) fn execute_by_id(
        &mut self,
        func_id: u32,
        local_count: usize,
        args: &[RuntimeValue],
    ) -> ExecutorResult<RuntimeValue> {
        self.drive_frame(Frame::with_args(func_id, local_count, args))
    }

    /// 宿主入口的驱动循环：压入 `frame`（宿主帧）并步进到它返回，取其返回值。
    ///
    /// 与解释型调用的分工：
    /// - 本函数只服务**宿主**入口（`execute_module` 的入口/初始化函数、
    ///   `call_function_by_id`、`call_closure`、原生回调）——每次进入消耗一份
    ///   原生栈，但次数由宿主侧控制，不随解释型深度增长；
    /// - 解释型调用走 `start_call` 压帧 + 外层 `step_one` 循环（蹦床），
    ///   故解释型深度不消耗原生栈，深度守卫必然可达。
    fn drive_frame(
        &mut self,
        frame: Frame,
    ) -> ExecutorResult<RuntimeValue> {
        let entry_depth = self.call_stack.len();
        self.push_frame(frame)?;
        // image 的 Arc 克隆提升到驱动循环外：循环内每条指令经共享只读引用
        // 读取，帧（&mut call_stack）与指令（&Image）借用分离，逐指令不再
        // 有原子计数操作，也不再克隆指令变体。
        let image = self.image.clone();
        loop {
            match self.step_one_with_image(&image)? {
                super::debug::StepOutcome::Continue => {}
                super::debug::StepOutcome::Returned => {
                    if self.call_stack.len() <= entry_depth {
                        return Ok(std::mem::replace(
                            &mut self.last_return_value,
                            RuntimeValue::Void,
                        ));
                    }
                }
            }
        }
    }

    /// 为并发任务创建解释器，共享主解释器的只读镜像。
    ///
    /// `image` 是 `Arc<Image>`——只读数据经引用计数共享，任务闭包持有它即可，
    /// 生命周期由 `Arc` 保证（`drive_until` 阻塞到所有任务完成）。
    /// 相比旧实现（裸指针 + 每次任务深拷贝整份函数表），这里零拷贝、零 `unsafe`。
    ///
    /// FFI 注册表按任务新建（它是可变状态，且 `FfiRegistry::with_std` 只注册标准库
    /// 原生函数——任务内调用原生函数沿此路径解析）。
    ///
    /// `config` 由**父执行器**传入：任务内的 E6004 上限与宿主配置同源，
    /// 不再恒取 `ExecutorConfig::default()`（那会让宿主自定义的 `max_stack_depth`
    /// 在任务内被静默忽略）。
    pub(super) fn for_task(
        image: Arc<Image>,
        config: ExecutorConfig,
    ) -> Self {
        let rt = Runtime::new(RuntimeConfig::default()).unwrap();

        Self {
            image,
            heap: Heap::new(),
            call_stack: Vec::with_capacity(DEFAULT_MAX_STACK_DEPTH),
            state: ExecutionState::default(),
            global_slots: Vec::new(),
            config,
            breakpoints: HashMap::new(),
            ffi: FfiRegistry::with_std(),
            runtime_config: RuntimeConfig::default(),
            rt,
            last_return_value: RuntimeValue::Void,
        }
    }

    pub fn set_runtime_config(
        &mut self,
        runtime_config: RuntimeConfig,
    ) {
        self.runtime_config = runtime_config;
        // Rebuild Runtime facade to match new config
        self.rt = Runtime::new(RuntimeConfig {
            mode: self.runtime_config.mode,
            workers: self.runtime_config.workers,
        })
        .unwrap_or_else(|_| Runtime::new(RuntimeConfig::default()).unwrap());
    }

    /// Get mutable reference to the FFI registry for registering native functions
    pub fn ffi_registry_mut(&mut self) -> &mut FfiRegistry {
        &mut self.ffi
    }

    /// Get reference to the FFI registry
    pub fn ffi_registry(&self) -> &FfiRegistry {
        &self.ffi
    }

    /// 获取结构体类型的 vtable。
    ///
    /// vtable 在模块加载期由 `execute_module` 从字节码的编译期 vtables 段一次性构建
    /// （存于 `vtable_cache`），此处仅查表返回——删除了原先每次 CreateStruct 都按
    /// `{type}.` 前缀 O(n) 扫描函数表、并向 functions_by_id 重复追加方法字节码的开销与泄漏。
    pub(super) fn build_vtable(
        &self,
        type_name: &str,
    ) -> Arc<[(String, FunctionValue)]> {
        self.image.vtable(type_name)
    }

    /// Call a YaoXiang function by its FunctionId.
    /// This is used by native functions (like map/filter/reduce) to invoke closures.
    pub fn call_function_by_id(
        &mut self,
        func_id: crate::backends::common::value::FunctionId,
        args: &[RuntimeValue],
    ) -> Result<RuntimeValue, ExecutorError> {
        // 不再克隆函数体：Frame 只持 func_id，指令经 &Image 读取
        let local_count = self.local_count_of(func_id)?;
        self.execute_by_id(func_id.0, local_count, args)
    }

    /// Call a closure function with env as upvalues.
    /// Unlike call_function_by_id which passes env as regular args,
    /// this method sets the env as the new frame's upvalues so that
    /// LoadUpvalue instructions can read them.
    pub fn call_closure(
        &mut self,
        func_id: crate::backends::common::value::FunctionId,
        args: &[RuntimeValue],
        upvalues: &[RuntimeValue],
    ) -> Result<RuntimeValue, ExecutorError> {
        let local_count = self.local_count_of(func_id)?;
        let mut frame = Frame::with_args(func_id.0, local_count, args);
        // Set upvalues from closure env (for LoadUpvalue instructions)
        *frame.upvalues_mut() = upvalues.to_vec();
        self.drive_frame(frame)
    }

    /// Push a frame onto the call stack
    ///
    /// **深度守卫单点**：任何进帧都经此处，超限必然返回
    /// `ExecutorError::StackOverflow { limit }`（limit = 配置上限）。
    /// 由于解释型调用改由显式栈驱动（`start_call` 压帧后交还外层 `step_one`），
    /// 解释型深度不再消耗原生栈——守卫因此必然可达，不会先爆进程栈。
    pub(super) fn push_frame(
        &mut self,
        frame: Frame,
    ) -> ExecutorResult<()> {
        if self.call_stack.len() >= self.config.max_stack_depth {
            let stack = self.capture_stack();
            return Err(ExecutorError::stack_overflow(
                self.config.max_stack_depth,
                stack,
            ));
        }
        // func_id 越界的帧进不了栈：这是全解释器唯一的 func_id 校验点。
        // 生产路径上所有 func_id 都经 local_count_of 验证后取得，此检查
        // 防的是宿主/测试直接构造 Frame 的旁路；执行期（step_one）因此
        // 免除逐指令重验（错误类型 C：非法帧从「第一条指令时报错」提前
        // 到「进帧时报错」，成功程序零差）。
        let fid = frame.func_id as usize;
        if fid >= self.image.functions_by_id.len() {
            let stack = self.capture_stack();
            return Err(ExecutorError::function_not_found(
                format!("Frame holds invalid func_id {fid}"),
                stack,
            ));
        }
        self.call_stack.push(frame);
        Ok(())
    }

    /// 函数表查询：范围校验 + `local_count`。
    ///
    /// 解释型调用（`start_call`）与宿主入口（`call_function_by_id` /
    /// `call_closure`）共用这一处，「函数不存在」只有一份判定。
    fn local_count_of(
        &self,
        func_id: crate::backends::common::value::FunctionId,
    ) -> ExecutorResult<usize> {
        let idx = func_id.0 as usize;
        if idx >= self.image.functions_by_id.len() {
            let stack = self.capture_stack();
            return Err(ExecutorError::function_not_found(
                format!(
                    "Function with id {} not found (total functions: {})",
                    idx,
                    self.image.functions_by_id.len()
                ),
                stack,
            ));
        }
        Ok(self.image.functions_by_id[idx].local_count)
    }

    /// 解析一组实参：把待定的 Async 值就地求值后再入帧。
    ///
    /// 非 Async 值零拷贝直通（共享引用计数或标量按位复制，O(1)）；只有
    /// Async 槽位才走 force_value_clone 的求值克隆。此前逐值无条件 clone
    /// 是对已验槽位的不信任重拷，实参转交的热路径成本翻倍。
    pub(super) fn resolve_args(
        &mut self,
        args: &[RuntimeValue],
    ) -> ExecutorResult<Vec<RuntimeValue>> {
        let mut resolved = Vec::with_capacity(args.len());
        for arg in args {
            if matches!(arg, RuntimeValue::Async(_)) {
                resolved.push(self.force_value_clone(arg)?);
            } else {
                resolved.push(arg.clone());
            }
        }
        Ok(resolved)
    }

    /// 消费已收集的实参 Vec：非 Async 值直接移动，Async 值就地强制。
    pub(super) fn resolve_args_owned(
        &mut self,
        mut args: Vec<RuntimeValue>,
    ) -> ExecutorResult<Vec<RuntimeValue>> {
        for arg in &mut args {
            if matches!(arg, RuntimeValue::Async(_)) {
                let pending = std::mem::replace(arg, RuntimeValue::Void);
                *arg = self.force_value_clone(&pending)?;
            }
        }
        Ok(args)
    }

    /// native 实参在纯非 Async 时直接借用原切片；只有需要强制时才分配 Vec。
    pub(super) fn resolve_native_args<'a>(
        &mut self,
        args: &'a [RuntimeValue],
    ) -> ExecutorResult<std::borrow::Cow<'a, [RuntimeValue]>> {
        if args.iter().any(|arg| matches!(arg, RuntimeValue::Async(_))) {
            Ok(std::borrow::Cow::Owned(self.resolve_args(args)?))
        } else {
            Ok(std::borrow::Cow::Borrowed(args))
        }
    }

    /// 按寄存器表收集实参（Embedded 直通臂用）：零所有权拷贝地读取槽位值。
    ///
    /// `RuntimeValue` 的容器变体本就是 `Arc` 句柄、标量按位复制——这里的
    /// `clone` 是引用计数 +1 与 i64/f64 拷贝，不是深拷贝；相比旧路径省掉的
    /// 是 `Vec<Vec>` 中转与 `unwrap_or(Void)` 的兜底分配。
    #[inline]
    pub(super) fn slot_args(
        &self,
        fi: usize,
        regs: &[crate::middle::bytecode::Reg],
    ) -> ExecutorResult<Vec<RuntimeValue>> {
        Ok(regs
            .iter()
            .map(|r| {
                self.call_stack[fi]
                    .get_slot(r.0 as usize)
                    .cloned()
                    .unwrap_or(RuntimeValue::Void)
            })
            .collect())
    }

    /// 发起一次解释型调用：压入被调帧，返回值落点记进该帧。
    ///
    /// 这是解释型调用的**唯一**进栈路径（蹦床）：调用者不进入宿主驱动循环，
    /// 控制权回到外层 `step_one`；被调返回时由 `return_from_frame` 把返回值
    /// 写回调用者帧的 dst 槽。原生栈因此在解释型深度方向上恒定。
    pub(super) fn start_call(
        &mut self,
        call: PendingCall,
    ) -> ExecutorResult<()> {
        let local_count = self.local_count_of(call.func_id)?;
        let PendingCall {
            func_id,
            args,
            upvalues,
            target,
        } = call;
        let mut frame = Frame::with_owned_args(func_id.0, local_count, args);
        *frame.upvalues_mut() = upvalues;
        frame.set_return_target(target);
        self.push_frame(frame)
    }

    /// 依次发起一组解释型调用：首个立即压帧，其余排进调用者帧待被调返回后逐个启动。
    ///
    /// 用于一条指令发起多个调用的形态（`Spawn` 多闭包 / `SpawnFromList` 列表闭包）：
    /// 此前它们在单个指令体内顺序递归调用，现在改为「排队 + 返回路径续跑」，
    /// 顺序语义不变而深度不消耗原生栈。
    pub(super) fn start_calls(
        &mut self,
        calls: Vec<PendingCall>,
    ) -> ExecutorResult<()> {
        let mut rest = calls.into_iter();
        let Some(first) = rest.next() else {
            // 空调用列表（退化指令：如闭包列表为空的 `Spawn`）——本指令不挂起
            // 调用者，按 IPC 语义越过它（与旧实现无条件 `advance()` 一致）。
            if let Some(caller) = self.call_stack.last_mut() {
                caller.advance();
            }
            return Ok(());
        };
        // 本函数只由指令体调用，调用者帧此刻必在栈顶。
        let caller = self.call_stack.last_mut().ok_or_else(|| {
            ExecutorError::runtime_only("start_calls 无调用者帧（解释器内部错误）".to_string())
        })?;
        for call in rest {
            caller.push_pending_call(call);
        }
        self.start_call(first)
    }

    /// 被调帧返回：弹栈 → 按 `return_target` 派发返回值 → 续跑调用者的待启动调用。
    ///
    /// 返回值写回调用者帧（弹栈后的栈顶）的 dst 槽——「谁压的帧谁接返回值」；
    /// 宿主入口帧（`ReturnTarget::Host`）仍经 `last_return_value` 交还宿主循环。
    ///
    /// # ip 推进时机（与原递归实现对齐）
    ///
    /// 调用者的 ip 不提前越过调用指令：被调帧运行期间，调用者 ip 停在调用点上
    /// （栈帧捕获因此能定位到调用处）；被调返回时才在此推进——还有排队的调用
    /// （多调用指令）就先启动下一个，全部返回后才 `advance()`。
    pub(super) fn return_from_frame(
        &mut self,
        value: RuntimeValue,
    ) -> ExecutorResult<()> {
        let Some(frame) = self.call_stack.pop() else {
            return Ok(());
        };
        let return_target = frame.return_target();
        match return_target {
            ReturnTarget::Host => {
                self.last_return_value = value;
            }
            ReturnTarget::Discard => {}
            ReturnTarget::CallerSlot(slot) => {
                if let Some(caller) = self.call_stack.last_mut() {
                    caller.set_slot(slot as usize, value);
                } else {
                    // 栈空说明调用者不存在（被调帧必由调用者压入）——按宿主返回值兜底。
                    self.last_return_value = value;
                }
            }
        }
        if matches!(return_target, ReturnTarget::Host) {
            // 宿主入口帧：控制权交还 `drive_frame` 的循环；调用者帧的 ip 由它
            // 自己执行的指令推进（本次返回与它无关）。
            return Ok(());
        }
        // 解释型调用帧：调用者（= 弹栈后的栈顶）正停在该调用指令上，此刻推进。
        let next = self
            .call_stack
            .last_mut()
            .and_then(|caller| caller.pop_pending_call());
        match next {
            Some(call) => self.start_call(call),
            None => {
                if let Some(caller) = self.call_stack.last_mut() {
                    caller.advance();
                }
                Ok(())
            }
        }
    }

    /// Get the current frame
    pub fn current_frame(&mut self) -> Option<&mut Frame> {
        self.call_stack.last_mut()
    }

    /// Get the current function
    pub fn current_function(&self) -> Option<&BytecodeFunction> {
        self.call_stack
            .last()
            .and_then(|f| self.image.function(f.func_id as usize))
    }

    /// Capture the current call stack as a vector of StackFrame
    ///
    /// 帧原地驻留后，当前执行的帧就在 `call_stack` 末尾，无需额外补入
    /// （旧实现把帧从栈上弹出，故需 `current_frame_info` 补回——那个补丁
    /// 在新语义下会导致当前帧被重复计入，已删除）。
    pub fn capture_stack(&self) -> Vec<crate::backends::StackFrame> {
        self.call_stack
            .iter()
            .rev()
            .map(|frame| crate::backends::StackFrame {
                function_name: self
                    .image
                    .function_name(frame.func_id as usize)
                    .unwrap_or("<unknown>")
                    .to_string(),
                ip: frame.ip,
            })
            .collect()
    }

    /// #281：checked 整数运算——溢出报 E6007（不再静默 wrap / panic），正常路径写 dst 槽
    ///
    /// 收帧索引而非 `&mut Frame`：帧留在 `call_stack` 上，每次访问是
    /// 瞬时借用，与 `&mut self`（堆/运行时）顺序执行不冲突。
    fn int_op(
        &mut self,
        fi: usize,
        dst: Reg,
        op_name: &str,
        l: i64,
        r: i64,
        f: impl FnOnce(i64, i64) -> Option<i64>,
    ) -> ExecutorResult<()> {
        match f(l, r) {
            Some(v) => {
                self.call_stack[fi].set_slot(dst.0 as usize, RuntimeValue::Int(v));
                Ok(())
            }
            None => Err(ExecutorError::runtime(
                format!("integer overflow in `{l} {op_name} {r}`"),
                self.capture_stack(),
            )),
        }
    }

    /// Load a constant by index.
    ///
    /// 编译期 FFI 描述值（LibraryRef / ExternRef，RFC-026 §1.1/1.2）没有运行时
    /// 数据表示——返回可定位错误（文案单一来源：
    /// [`crate::backends::common::value::compile_time_ffi_error`]），与 .42 写侧
    /// （`src/middle/bytecode/file.rs`）对齐。病史：此函数曾对这两个变体
    /// `todo!()`，解释器直接 panic。
    pub(super) fn load_constant(
        &self,
        idx: u16,
    ) -> ExecutorResult<RuntimeValue> {
        self.image
            .constants
            .get(idx as usize)
            .map(|c| match c {
                ConstValue::Void => Ok(RuntimeValue::Void),
                ConstValue::Bool(b) => Ok(RuntimeValue::Bool(*b)),
                ConstValue::Int(i) => Ok(RuntimeValue::Int((*i) as i64)),
                ConstValue::Float(f) => Ok(RuntimeValue::Float(*f)),
                ConstValue::Char(c) => Ok(RuntimeValue::Char((*c) as u32)),
                ConstValue::String(s) => Ok(RuntimeValue::String(s.as_str().into())),
                ConstValue::Bytes(b) => Ok(RuntimeValue::Bytes(b.as_slice().into())),
                // #492：原生函数作值——名字即身份（运行时按名分发到 FFI 注册表）
                ConstValue::NativeFn(name) => {
                    Ok(RuntimeValue::NativeFunction(name.as_str().into()))
                }
                ConstValue::LibraryRef { mechanism, lib } => Err(compile_time_ffi_error(&format!(
                    "LibraryRef(mechanism={mechanism}, lib={lib})"
                ))),
                ConstValue::ExternRef {
                    mechanism,
                    lib,
                    symbol,
                } => Err(compile_time_ffi_error(&format!(
                    "ExternRef(mechanism={mechanism}, lib={lib}, symbol={symbol})"
                ))),
            })
            .expect("constant index out of bounds")
    }

    pub(super) fn make_async_pending(
        &self,
        task_id: TaskId,
    ) -> RuntimeValue {
        RuntimeValue::Async(Box::new(AsyncValue {
            state: Box::new(AsyncState::Pending(task_id)),
            value_type: ValueType::Void,
        }))
    }

    pub(super) fn deps_from_args(
        &self,
        args: &[RuntimeValue],
    ) -> Vec<TaskId> {
        let mut deps = Vec::new();
        for arg in args {
            let RuntimeValue::Async(av) = arg else {
                continue;
            };
            if let AsyncState::Pending(id) = av.state.as_ref() {
                deps.push(*id);
            }
        }
        deps
    }

    pub(super) fn schedule_task(
        &mut self,
        task: InterpreterTask,
        meta: TaskMeta,
    ) -> ExecutorResult<TaskId> {
        // 只读镜像经 Arc 共享给任务闭包：零拷贝、零 unsafe。
        // （旧实现用 SendPtr 裸指针 + 任务内深拷贝整份函数表。）
        let image = Arc::clone(&self.image);
        // 任务解释器继承父执行器配置：配置是父执行器的只读快照，
        // 逐任务克隆一份即可；任务内的栈守卫上限因此与宿主配置同源。
        let task_config = self.config.clone();
        let task_fn: crate::backends::runtime::TaskFn = Box::new(move |_spawn_handle| {
            let mut task_interp = Interpreter::for_task(image, task_config);
            task_interp.execute_scheduled_task_from_data(task)
        });

        let id = self.rt.spawn(meta, task_fn).map_err(|e| {
            let stack = self.capture_stack();
            // 保留 typed SpawnError 跨越 VM 调度边界；公开诊断码/可见类型仍由 D1 裁决。
            ExecutorError::Spawn(e, Some(stack))
        })?;
        Ok(id)
    }

    pub(super) fn drive_dag_until(
        &mut self,
        target: Option<TaskId>,
    ) -> ExecutorResult<()> {
        self.rt.drive_until(target).map_err(|e| {
            let stack = self.capture_stack();
            match e {
                RuntimeFacadeError::Engine(error) => ExecutorError::Scheduler(error, Some(stack)),
                other => ExecutorError::runtime(format!("{other}"), stack),
            }
        })
    }

    pub(super) fn execute_scheduled_task_from_data(
        &mut self,
        task: InterpreterTask,
    ) -> TaskResult {
        let exec_result = match task {
            InterpreterTask::Static { func_id, args } => self.call_static_by_id(func_id, &args),
            InterpreterTask::Native { func_name, args } => {
                self.call_native_by_name(&func_name, &args)
            }
            InterpreterTask::Dyn { func, args } => {
                let mut resolved = Vec::with_capacity(args.len());
                for arg in &args {
                    match self.force_value_clone(arg) {
                        Ok(v) => resolved.push(v),
                        // 错误按值入通道（不再 format! 成字符串）
                        Err(e) => return Err(TaskFailure::from_error(e)),
                    }
                }
                // #254：闭包 env 同时作为 upvalues（LoadUpvalue 读）与 args 前段
                // （LoadArg 读）。此前只传 args 不设 upvalues → 闭包体 LoadUpvalue
                // 读到 Void → E6007。
                let mut final_args = func.env.clone();
                final_args.extend(resolved);
                self.call_closure(func.func_id, &final_args, &func.env)
            }
        };

        match exec_result {
            Ok(v) => Ok(sv(v)),
            //  / issue #448：错误**按值**跨任务边界（结构化），
            // 码身份（E6001/E6003/E6004/E6008…）由此保真；此前先 format! 成
            // 字符串，接收方一律落 E6007。
            Err(e) => Err(TaskFailure::from_error(e)),
        }
    }

    pub(super) fn format_cancel_reason(
        &self,
        task_id: TaskId,
        reason: &TaskCancelReason,
    ) -> String {
        let task = self.format_task_id(task_id);
        match reason {
            TaskCancelReason::Explicit => format!("Task {task} cancelled"),
            TaskCancelReason::DependencyFailed { primary, others } => {
                let mut deps = Vec::with_capacity(1 + others.len());
                deps.push(*primary);
                deps.extend(others.iter().copied());

                let mut msg = format!("Task {task} cancelled: dependency failed");
                let summaries: Vec<String> = deps
                    .iter()
                    .map(|dep| self.format_dependency_summary(*dep))
                    .collect();
                if !summaries.is_empty() {
                    msg.push_str(&format!("; causes: {}", summaries.join("; ")));
                }
                msg
            }
            TaskCancelReason::DependencyCancelled { primary, others } => {
                let mut deps = Vec::with_capacity(1 + others.len());
                deps.push(*primary);
                deps.extend(others.iter().copied());

                let mut msg = format!("Task {task} cancelled: dependency cancelled");
                let summaries: Vec<String> = deps
                    .iter()
                    .map(|dep| self.format_dependency_summary(*dep))
                    .collect();
                if !summaries.is_empty() {
                    msg.push_str(&format!("; causes: {}", summaries.join("; ")));
                }
                msg
            }
        }
    }

    fn format_task_id(
        &self,
        task_id: TaskId,
    ) -> String {
        format!("{task_id:?}")
    }

    fn format_dependency_summary(
        &self,
        task_id: TaskId,
    ) -> String {
        let task = self.format_task_id(task_id);
        match self.rt.outcome(task_id) {
            Some(TaskOutcome::Err(failure)) => {
                // 结构化错误优先按原样展示，其余退回调度层消息渲染
                match failure.downcast_ref::<ExecutorError>() {
                    Some(original) => format!("{task}: {original}"),
                    None => format!("{task}: {}", self.format_sync_value(failure.payload())),
                }
            }
            Some(TaskOutcome::Cancelled(reason)) => {
                format!(
                    "{task}: cancelled ({})",
                    self.format_cancel_reason_brief(&reason)
                )
            }
            Some(TaskOutcome::Ok(_)) => format!("{task}: ok"),
            None => format!("{task}: pending"),
        }
    }

    fn format_cancel_reason_brief(
        &self,
        reason: &TaskCancelReason,
    ) -> String {
        match reason {
            TaskCancelReason::Explicit => "explicit".to_string(),
            TaskCancelReason::DependencyFailed { primary, others } => {
                if others.is_empty() {
                    format!("dependency failed {primary:?}")
                } else {
                    format!("dependency failed {primary:?} (+{} others)", others.len())
                }
            }
            TaskCancelReason::DependencyCancelled { primary, others } => {
                if others.is_empty() {
                    format!("dependency cancelled {primary:?}")
                } else {
                    format!(
                        "dependency cancelled {primary:?} (+{} others)",
                        others.len()
                    )
                }
            }
        }
    }

    fn format_sync_value(
        &self,
        payload: &SyncValue,
    ) -> String {
        if let Some(rv) = payload.downcast_ref::<RuntimeValue>() {
            return rv.to_string();
        }
        if let Some(s) = payload.downcast_ref::<String>() {
            return s.clone();
        }
        if let Some(s) = payload.downcast_ref::<Arc<str>>() {
            return s.to_string();
        }
        if let Some(s) = payload.downcast_ref::<&'static str>() {
            return s.to_string();
        }
        "Unknown task payload".to_string()
    }

    pub(super) fn force_value_in_place(
        &mut self,
        value: &mut RuntimeValue,
    ) -> ExecutorResult<()> {
        let RuntimeValue::Async(av) = value else {
            return Ok(());
        };

        match av.state.as_ref() {
            AsyncState::Ready(inner) => {
                *value = (**inner).clone();
                Ok(())
            }
            AsyncState::Error(err) => {
                let stack = self.capture_stack();
                Err(ExecutorError::runtime(
                    format!("Async error: {err:?}"),
                    stack,
                ))
            }
            AsyncState::Pending(task_id) => {
                self.drive_dag_until(Some(*task_id))?;
                let outcome = self.rt.outcome(*task_id).ok_or_else(|| {
                    let stack = self.capture_stack();
                    ExecutorError::runtime(format!("Task has no outcome: {task_id:?}"), stack)
                })?;

                match outcome {
                    TaskOutcome::Ok(payload) => {
                        let rv = payload
                            .downcast_ref::<RuntimeValue>()
                            .cloned()
                            .unwrap_or(RuntimeValue::Void);
                        *value = rv;
                        Ok(())
                    }
                    TaskOutcome::Err(failure) => {
                        let stack = self.capture_stack();
                        //  / issue #448：结构化错误**按值保真**跨任务边界——
                        // 码身份（E6001/E6003/E6004/E6008…）与消息不再被降级成 E6007。
                        // 仅当载荷不是解释器错误（调度层消息）时退回旧的字符串渲染。
                        match failure.downcast_ref::<ExecutorError>() {
                            Some(original) => Err(original.clone().with_stack(stack)),
                            None => Err(ExecutorError::runtime(
                                self.format_sync_value(failure.payload()),
                                stack,
                            )),
                        }
                    }
                    TaskOutcome::Cancelled(reason) => {
                        let stack = self.capture_stack();
                        let message = self.format_cancel_reason(*task_id, &reason);
                        Err(ExecutorError::Cancelled {
                            task_id: *task_id,
                            reason: reason.clone(),
                            message,
                            stack: Some(stack),
                        })
                    }
                }
            }
        }
    }

    pub(super) fn force_slot(
        &mut self,
        fi: usize,
        reg: Reg,
    ) -> ExecutorResult<RuntimeValue> {
        // 先取值再 force：若先借出槽位再调 &mut self 会与 call_stack 借用冲突
        let mut v = self.call_stack[fi]
            .get_slot(reg.0 as usize)
            .cloned()
            .unwrap_or(RuntimeValue::Void);
        self.force_value_in_place(&mut v)?;
        Ok(v)
    }

    pub(super) fn force_value_clone(
        &mut self,
        value: &RuntimeValue,
    ) -> ExecutorResult<RuntimeValue> {
        let mut cloned = value.clone();
        self.force_value_in_place(&mut cloned)?;
        Ok(cloned)
    }

    pub(super) fn call_native_by_name(
        &mut self,
        func_name: &str,
        call_args: &[RuntimeValue],
    ) -> ExecutorResult<RuntimeValue> {
        let resolved = self.resolve_native_args(call_args)?;
        let interp_ptr = std::ptr::addr_of_mut!(*self);
        let mut call_fn = move |func: &RuntimeValue,
                                args: &[RuntimeValue]|
              -> Result<RuntimeValue, ExecutorError> {
            if let RuntimeValue::Function(fv) = func {
                // SAFETY: The interpreter lives as long as the callback.
                let interpreter = unsafe { &mut *interp_ptr };
                // #294：闭包 env 前置到实参——curry 最内层用 LoadArg 读外层参数，
                // 与 CallDyn 指令路径一致（此前只传实参 → 外层参数读到 Void/错位）
                let mut final_args = fv.env.clone();
                final_args.extend_from_slice(args);
                interpreter.call_function_by_id(fv.func_id, &final_args)
            } else {
                Err(ExecutorError::type_error(
                    "Expected function value".to_string(),
                    vec![],
                ))
            }
        };
        let result = {
            let mut ctx = NativeContext::with_call_fn(&mut self.heap, &mut call_fn);
            self.ffi.call(func_name, resolved.as_ref(), &mut ctx)
        };
        result.map_err(|e| e.with_stack(self.capture_stack()))
    }

    pub(super) fn call_native_with_ffi_meta(
        &mut self,
        func_name: &str,
        mechanism: &str,
        lib: &str,
        symbol: &str,
        call_args: &[RuntimeValue],
    ) -> ExecutorResult<RuntimeValue> {
        // If no mechanism is specified (old format), fall back to direct name lookup
        if mechanism.is_empty() {
            return self.call_native_by_name(func_name, call_args);
        }
        let resolved = self.resolve_native_args(call_args)?;
        let interp_ptr = std::ptr::addr_of_mut!(*self);
        let mut call_fn = move |func: &RuntimeValue,
                                args: &[RuntimeValue]|
              -> Result<RuntimeValue, ExecutorError> {
            if let RuntimeValue::Function(fv) = func {
                // SAFETY: The interpreter lives as long as the callback.
                let interpreter = unsafe { &mut *interp_ptr };
                // #294：闭包 env 前置到实参——curry 最内层用 LoadArg 读外层参数，
                // 与 CallDyn 指令路径一致（此前只传实参 → 外层参数读到 Void/错位）
                let mut final_args = fv.env.clone();
                final_args.extend_from_slice(args);
                interpreter.call_function_by_id(fv.func_id, &final_args)
            } else {
                Err(ExecutorError::type_error(
                    "Expected function value".to_string(),
                    vec![],
                ))
            }
        };
        let result = {
            let mut ctx = NativeContext::with_call_fn(&mut self.heap, &mut call_fn);
            self.ffi.call_with_mechanism(
                mechanism,
                lib,
                symbol,
                func_name,
                resolved.as_ref(),
                &mut ctx,
            )
        };
        result.map_err(|e| e.with_stack(self.capture_stack()))
    }

    /// 按函数表索引调用字节码函数（**任务入口**：Standard/Full 模式的任务闭包
    /// 经 `execute_scheduled_task_from_data` 走这里；Embedded 模式的 CallStatic
    /// 已改走蹦床 `start_call`，不再经此）。
    pub(super) fn call_static_by_id(
        &mut self,
        func_id: FunctionId,
        call_args: &[RuntimeValue],
    ) -> ExecutorResult<RuntimeValue> {
        let resolved = self.resolve_args(call_args)?;
        self.call_function_by_id(func_id, &resolved)
    }

    /// Execute a binary operation
    pub(super) fn exec_binary_op(
        &mut self,
        dst: Reg,
        lhs: Reg,
        rhs: Reg,
        op: BinaryOp,
        fi: usize,
    ) -> ExecutorResult<()> {
        // 标量直通臂：操作数槽位已是 Int/Int 时零 clone 就地运算（含溢出/除零
        // 检查，判据与下方通用路径逐项一致；溢出情形直接落穿通用路径，错误文本
        // 与错误码仍由 int_op 单点生成）。非 Int 组合一律回落通用路径——那里
        // 保留 force_slot 的 Async 强制与全部类型对，行为零变化。
        // 依据：BinaryOp 的操作数由前端类型检查保证为标量/容器，Async 只出现在
        // codegen 显式产出的槽位（Spawn/Call 链），直通臂按值匹配 Int 即天然安全。
        {
            let frame = &self.call_stack[fi];
            if let (Some(RuntimeValue::Int(a)), Some(RuntimeValue::Int(b))) = (
                frame.get_slot(lhs.0 as usize),
                frame.get_slot(rhs.0 as usize),
            ) {
                let (a, b) = (*a, *b);
                let fast = match op {
                    BinaryOp::Add => a.checked_add(b),
                    BinaryOp::Sub => a.checked_sub(b),
                    BinaryOp::Mul => a.checked_mul(b),
                    BinaryOp::Div if b != 0 => a.checked_div(b),
                    BinaryOp::Rem if b != 0 => crate::util::arith::floor_mod_i64(a, b),
                    BinaryOp::Shl => a.checked_shl(b as u32),
                    BinaryOp::Sar => a.checked_shr(b as u32),
                    BinaryOp::Shr => (a as u64).checked_shr(b as u32).map(|v| v as i64),
                    BinaryOp::And => Some(a & b),
                    BinaryOp::Or => Some(a | b),
                    BinaryOp::Xor => Some(a ^ b),
                    // Div/Rem 的 b == 0 与一切 checked 失败：落穿通用路径，
                    // 复用既有的 division_by_zero / int_op 错误构造（单点）
                    _ => None,
                };
                if let Some(v) = fast {
                    self.call_stack[fi].set_slot(dst.0 as usize, RuntimeValue::Int(v));
                    return Ok(());
                }
            }
        }
        let a = self.force_slot(fi, lhs)?;
        let b = self.force_slot(fi, rhs)?;

        let result = match (op, a, b) {
            (BinaryOp::Add, RuntimeValue::Int(l), RuntimeValue::Int(r)) => {
                tlog!(debug, MSG::DebugAddingNumbers, &l, &r);
                tlog!(debug, MSG::VmI64Add, &l, &r);
                // #281：溢出报 E6007，不再静默 wrap（debug 曾直接 panic）
                return self.int_op(fi, dst, "+", l, r, i64::checked_add);
            }
            (BinaryOp::Sub, RuntimeValue::Int(l), RuntimeValue::Int(r)) => {
                return self.int_op(fi, dst, "-", l, r, i64::checked_sub)
            }
            (BinaryOp::Mul, RuntimeValue::Int(l), RuntimeValue::Int(r)) => {
                return self.int_op(fi, dst, "*", l, r, i64::checked_mul)
            }
            (BinaryOp::Div, RuntimeValue::Int(l), RuntimeValue::Int(r)) => {
                if r == 0 {
                    let stack = self.capture_stack();
                    // #282：携带触发表达式文本
                    return Err(ExecutorError::division_by_zero(format!("{l} / {r}"), stack));
                }
                // #281：i64::MIN / -1 溢出（原 release 下 panic）
                return self.int_op(fi, dst, "/", l, r, i64::checked_div);
            }
            (BinaryOp::Rem, RuntimeValue::Int(l), RuntimeValue::Int(r)) => {
                if r == 0 {
                    let stack = self.capture_stack();
                    // #282：携带触发表达式文本
                    return Err(ExecutorError::division_by_zero(format!("{l} % {r}"), stack));
                }
                // RFC-011b：`%` 为 floor 取模（结果符号跟随除数，Python 语义）——
                // 语言参考优先级表早已写「乘除取模」，截断余数是违反文档的实现缺陷。
                // 溢出（MIN % -1）由共享实现返回 None → int_op 报整数溢出。
                return self.int_op(fi, dst, "%", l, r, crate::util::arith::floor_mod_i64);
            }
            (BinaryOp::And, RuntimeValue::Int(l), RuntimeValue::Int(r)) => RuntimeValue::Int(l & r),
            (BinaryOp::Or, RuntimeValue::Int(l), RuntimeValue::Int(r)) => RuntimeValue::Int(l | r),
            (BinaryOp::Xor, RuntimeValue::Int(l), RuntimeValue::Int(r)) => RuntimeValue::Int(l ^ r),
            (BinaryOp::Shl, RuntimeValue::Int(l), RuntimeValue::Int(r)) => {
                // #281：移位量 >= 64 原为 panic（Rust 语义），改报错
                return self.int_op(fi, dst, "<<", l, r, |a, b| a.checked_shl(b as u32));
            }
            (BinaryOp::Sar, RuntimeValue::Int(l), RuntimeValue::Int(r)) => {
                // 右移运算符（有符号）：算术右移，高位补符号位。
                return self.int_op(fi, dst, ">>", l, r, |a, b| a.checked_shr(b as u32));
            }
            (BinaryOp::Shr, RuntimeValue::Int(l), RuntimeValue::Int(r)) => {
                // 逻辑右移（无符号右移形态；前端今天不产出）：高位补零。
                return self.int_op(fi, dst, ">>>", l, r, |a, b| {
                    (a as u64).checked_shr(b as u32).map(|v| v as i64)
                });
            }
            (BinaryOp::Add, RuntimeValue::Float(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Float(l + r)
            }
            (BinaryOp::Sub, RuntimeValue::Float(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Float(l - r)
            }
            (BinaryOp::Mul, RuntimeValue::Float(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Float(l * r)
            }
            (BinaryOp::Div, RuntimeValue::Float(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Float(l / r)
            }
            (BinaryOp::Rem, RuntimeValue::Float(l), RuntimeValue::Float(r)) => {
                // RFC-011b：floor 取模（符号随除数），与整数臂共享同一实现
                RuntimeValue::Float(crate::util::arith::floor_mod_f64(l, r))
            }
            // RFC-011b：Int~Float 混合算术（typecheck 层 widening 的运行时对应）
            // ——Int 侧提升为 f64 后运算，与 std.time sleep 的既有先例一致
            (BinaryOp::Add, RuntimeValue::Int(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Float(l as f64 + r)
            }
            (BinaryOp::Add, RuntimeValue::Float(l), RuntimeValue::Int(r)) => {
                RuntimeValue::Float(l + r as f64)
            }
            (BinaryOp::Sub, RuntimeValue::Int(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Float(l as f64 - r)
            }
            (BinaryOp::Sub, RuntimeValue::Float(l), RuntimeValue::Int(r)) => {
                RuntimeValue::Float(l - r as f64)
            }
            (BinaryOp::Mul, RuntimeValue::Int(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Float(l as f64 * r)
            }
            (BinaryOp::Mul, RuntimeValue::Float(l), RuntimeValue::Int(r)) => {
                RuntimeValue::Float(l * r as f64)
            }
            (BinaryOp::Div, RuntimeValue::Int(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Float(l as f64 / r)
            }
            (BinaryOp::Div, RuntimeValue::Float(l), RuntimeValue::Int(r)) => {
                RuntimeValue::Float(l / r as f64)
            }
            (BinaryOp::Rem, RuntimeValue::Int(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Float(crate::util::arith::floor_mod_f64(l as f64, r))
            }
            (BinaryOp::Rem, RuntimeValue::Float(l), RuntimeValue::Int(r)) => {
                RuntimeValue::Float(crate::util::arith::floor_mod_f64(l, r as f64))
            }
            (BinaryOp::Add, RuntimeValue::String(l), RuntimeValue::String(r)) => {
                let mut result = (*l).to_string();
                result.push_str(&r);
                RuntimeValue::String(result.into())
            }
            (BinaryOp::Add, RuntimeValue::List(lhs_handle), RuntimeValue::List(rhs_handle)) => {
                let mut merged = Vec::new();

                if let HeapValue::List(items) = &*lhs_handle.lock() {
                    merged.extend(items.iter().cloned());
                }
                if let HeapValue::List(items) = &*rhs_handle.lock() {
                    merged.extend(items.iter().cloned());
                }

                let handle = self.heap.allocate(HeapValue::List(merged));
                RuntimeValue::List(handle)
            }
            _ => {
                let stack = self.capture_stack();
                return Err(ExecutorError::type_error(
                    format!("type mismatch in binary operation {:?}", op),
                    stack,
                ));
            }
        };

        self.call_stack[fi].set_slot(dst.0 as usize, result);
        Ok(())
    }

    /// Execute a comparison
    pub(super) fn exec_compare(
        &mut self,
        dst: Reg,
        lhs: Reg,
        rhs: Reg,
        cmp: CompareOp,
        fi: usize,
    ) -> ExecutorResult<()> {
        let a = self.force_slot(fi, lhs)?;
        let b = self.force_slot(fi, rhs)?;

        let result = match (cmp, &a, &b) {
            // Integer comparison
            (CompareOp::Eq, RuntimeValue::Int(l), RuntimeValue::Int(r)) => {
                RuntimeValue::Bool(l == r)
            }
            (CompareOp::Ne, RuntimeValue::Int(l), RuntimeValue::Int(r)) => {
                RuntimeValue::Bool(l != r)
            }
            (CompareOp::Lt, RuntimeValue::Int(l), RuntimeValue::Int(r)) => {
                RuntimeValue::Bool(l < r)
            }
            (CompareOp::Le, RuntimeValue::Int(l), RuntimeValue::Int(r)) => {
                RuntimeValue::Bool(l <= r)
            }
            (CompareOp::Gt, RuntimeValue::Int(l), RuntimeValue::Int(r)) => {
                RuntimeValue::Bool(l > r)
            }
            (CompareOp::Ge, RuntimeValue::Int(l), RuntimeValue::Int(r)) => {
                RuntimeValue::Bool(l >= r)
            }
            // Float comparison
            (CompareOp::Eq, RuntimeValue::Float(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Bool(l == r)
            }
            (CompareOp::Ne, RuntimeValue::Float(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Bool(l != r)
            }
            (CompareOp::Lt, RuntimeValue::Float(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Bool(l < r)
            }
            (CompareOp::Le, RuntimeValue::Float(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Bool(l <= r)
            }
            (CompareOp::Gt, RuntimeValue::Float(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Bool(l > r)
            }
            (CompareOp::Ge, RuntimeValue::Float(l), RuntimeValue::Float(r)) => {
                RuntimeValue::Bool(l >= r)
            }
            // Bool comparison
            (CompareOp::Eq, RuntimeValue::Bool(l), RuntimeValue::Bool(r)) => {
                RuntimeValue::Bool(l == r)
            }
            (CompareOp::Ne, RuntimeValue::Bool(l), RuntimeValue::Bool(r)) => {
                RuntimeValue::Bool(l != r)
            }
            (CompareOp::Lt, RuntimeValue::Bool(l), RuntimeValue::Bool(r)) => {
                RuntimeValue::Bool(l < r)
            }
            (CompareOp::Le, RuntimeValue::Bool(l), RuntimeValue::Bool(r)) => {
                RuntimeValue::Bool(l <= r)
            }
            (CompareOp::Gt, RuntimeValue::Bool(l), RuntimeValue::Bool(r)) => {
                RuntimeValue::Bool(l > r)
            }
            (CompareOp::Ge, RuntimeValue::Bool(l), RuntimeValue::Bool(r)) => {
                RuntimeValue::Bool(l >= r)
            }
            // String comparison
            (CompareOp::Eq, RuntimeValue::String(l), RuntimeValue::String(r)) => {
                RuntimeValue::Bool(l == r)
            }
            (CompareOp::Ne, RuntimeValue::String(l), RuntimeValue::String(r)) => {
                RuntimeValue::Bool(l != r)
            }
            (CompareOp::Lt, RuntimeValue::String(l), RuntimeValue::String(r)) => {
                RuntimeValue::Bool(l < r)
            }
            (CompareOp::Le, RuntimeValue::String(l), RuntimeValue::String(r)) => {
                RuntimeValue::Bool(l <= r)
            }
            (CompareOp::Gt, RuntimeValue::String(l), RuntimeValue::String(r)) => {
                RuntimeValue::Bool(l > r)
            }
            (CompareOp::Ge, RuntimeValue::String(l), RuntimeValue::String(r)) => {
                RuntimeValue::Bool(l >= r)
            }
            // #304：vec 类容器（Tuple/List/Array）Eq/Ne 结构相等——
            // Handle 的 PartialEq 是 Arc 身份，容器的 == 需要按内容递归。
            // Range 借 Tuple 载体后 `r == r2` 是用户可写形态，不能落兜底类型错误。
            (
                CompareOp::Eq,
                RuntimeValue::Tuple(_) | RuntimeValue::List(_) | RuntimeValue::Array(_),
                RuntimeValue::Tuple(_) | RuntimeValue::List(_) | RuntimeValue::Array(_),
            ) => RuntimeValue::Bool(Self::runtime_value_deep_eq(&a, &b)),
            (
                CompareOp::Ne,
                RuntimeValue::Tuple(_) | RuntimeValue::List(_) | RuntimeValue::Array(_),
                RuntimeValue::Tuple(_) | RuntimeValue::List(_) | RuntimeValue::Array(_),
            ) => RuntimeValue::Bool(!Self::runtime_value_deep_eq(&a, &b)),
            // RFC-011b：Struct Eq/Ne 逐字段结构相等——Equal 自动派生的运行时
            // 路径（显式 equal 实例化在 IR 层派发为方法调用，不到这里）
            (CompareOp::Eq, RuntimeValue::Struct(_), RuntimeValue::Struct(_)) => {
                RuntimeValue::Bool(Self::runtime_value_deep_eq(&a, &b))
            }
            (CompareOp::Ne, RuntimeValue::Struct(_), RuntimeValue::Struct(_)) => {
                RuntimeValue::Bool(!Self::runtime_value_deep_eq(&a, &b))
            }
            // RFC-010：和类型值 Eq/Ne——类型身份 + 变体序 + 载荷递归
            (CompareOp::Eq, RuntimeValue::Enum { .. }, RuntimeValue::Enum { .. }) => {
                RuntimeValue::Bool(Self::runtime_value_deep_eq(&a, &b))
            }
            (CompareOp::Ne, RuntimeValue::Enum { .. }, RuntimeValue::Enum { .. }) => {
                RuntimeValue::Bool(!Self::runtime_value_deep_eq(&a, &b))
            }
            // #302：Range 结构相等（三标量按值比较，PartialEq 已实现）
            (CompareOp::Eq, RuntimeValue::Range(_), RuntimeValue::Range(_)) => {
                RuntimeValue::Bool(a == b)
            }
            (CompareOp::Ne, RuntimeValue::Range(_), RuntimeValue::Range(_)) => {
                RuntimeValue::Bool(a != b)
            }
            // 类型不匹配的比较：硬错误，禁止静默返回 false
            // （同函数算术分支已报错，保持一致；类型检查器应先拦截，此处为底线防御）
            //
            // #500：操作数带 Void 时追加初始化顺序 hint。运行期 Void 的主来源是
            // LoadGlobal 读尚未写入的全局槽（exec_reg 的 unwrap_or(Void)），环内
            // 模块初始化顺序不可判定（编译期 W1007）时正落到这里。Void 的另一
            // 历史来源——Eq/Neq 编译期放行的异型比较——其「异型与跨类型静态
            // Void 值」面已由 #549（2026-11-20 用户裁决甲案）收口：infer_equality
            // 非记录形态走「两侧同型」纪律编译期拒绝；**同型 Void 比较（如
            // void == void，unify 专属臂放行）与 Any 槽位运行期异型值仍可达
            // 本兜底臂**（本批 multifile 夹具 f(a:Any,b:Any) 传 (1,"a") 即实证）；
            // hint 按观测陈述措辞（usually / if）不变，未初始化读仍是其覆盖场景。
            // 无 Void 操作数时消息逐字不变。
            (op, l, r) => {
                let stack = self.capture_stack();
                let mut message =
                    format!("type mismatch in comparison {:?}: {:?} vs {:?}", op, l, r);
                if matches!(l, RuntimeValue::Void) || matches!(r, RuntimeValue::Void) {
                    message.push_str(
                        "; a Void operand usually means a top-level value was read before initialization — if this happened during module initialization, check the initialization order inside the import cycle (compile-time warning W1007 reports that cycle)",
                    );
                }
                return Err(ExecutorError::type_error(message, stack));
            }
        };

        self.call_stack[fi].set_slot(dst.0 as usize, result);
        Ok(())
    }

    /// RFC-010: 和类型身份——委托到 `TypeId::for_sum_name`（纯函数，无实例状态）。
    ///
    /// 见 `TypeId::for_sum_name` 的文档：身份必须是**名字的确定性函数**，
    /// 不能是「本解释器首次构造顺序」，否则跨 spawn / 跨解释器比较会静默判不等。
    pub(super) fn intern_sum_type(
        &self,
        name: &str,
    ) -> crate::backends::common::value::TypeId {
        crate::backends::common::value::TypeId::for_sum_name(name)
    }

    /// #304：递归结构相等——vec 类容器（Tuple/List/Array）按内容逐元素比较，
    /// 其余变体走既有 PartialEq（Handle 身份、标量值等）。
    // ponytail: 递归无环检查——自引用容器（经 Arc/Weak 回指）会栈溢出，
    // 真实代码罕见；需要时加 visited 集合。
    pub(super) fn runtime_value_deep_eq(
        a: &RuntimeValue,
        b: &RuntimeValue,
    ) -> bool {
        fn items_eq(
            a: &crate::backends::common::heap::Handle,
            b: &crate::backends::common::heap::Handle,
        ) -> Option<bool> {
            // 同一分配快速路径
            if a == b {
                return Some(true);
            }
            let (ga, gb) = (a.lock(), b.lock());
            let (ia, ib) = (
                match &*ga {
                    crate::backends::common::HeapValue::Tuple(v)
                    | crate::backends::common::HeapValue::List(v)
                    | crate::backends::common::HeapValue::Array(v) => v,
                    _ => return None,
                },
                match &*gb {
                    crate::backends::common::HeapValue::Tuple(v)
                    | crate::backends::common::HeapValue::List(v)
                    | crate::backends::common::HeapValue::Array(v) => v,
                    _ => return None,
                },
            );
            if ia.len() != ib.len() {
                return Some(false);
            }
            Some(
                ia.iter()
                    .zip(ib.iter())
                    .all(|(x, y)| Interpreter::runtime_value_deep_eq(x, y)),
            )
        }
        match (a, b) {
            (RuntimeValue::Tuple(x), RuntimeValue::Tuple(y))
            | (RuntimeValue::List(x), RuntimeValue::List(y))
            | (RuntimeValue::Array(x), RuntimeValue::Array(y)) => {
                items_eq(x, y).unwrap_or_else(|| a == b)
            }
            // RFC-010：和类型递归（类型身份 + 变体序 + 载荷）
            (
                RuntimeValue::Enum {
                    type_id: tx,
                    variant_id: vx,
                    payload: px,
                },
                RuntimeValue::Enum {
                    type_id: ty,
                    variant_id: vy,
                    payload: py,
                },
            ) => tx == ty && vx == vy && Self::runtime_value_deep_eq(px, py),
            // RFC-011b：Struct 逐字段递归（fields 是堆上 Tuple 载体）
            (RuntimeValue::Struct(fx), RuntimeValue::Struct(fy)) => {
                if fx.type_id != fy.type_id {
                    return false;
                }
                items_eq(&fx.fields, &fy.fields).unwrap_or(false)
            }
            _ => a == b,
        }
    }
}
