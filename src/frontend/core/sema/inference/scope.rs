//! 统一作用域管理
//!
//! 单一职责：管理变量作用域栈
//! 被 StatementChecker 和 ExpressionInferrer 共享使用
//!
//! #295 重构：三链分离模型——
//! - `globals`：模块级绑定（顶层变量/函数名/类型名），所有代码可见
//! - `param_scopes`：函数/lambda 参数层，跨函数边界累积可见（柯里化固化）
//! - `local_scopes`：局部变量层（函数体一层 + 嵌套块层），进入函数时推新层
//!   外层函数的局部变量不在当前 local 链上，参数链与全局链才是跨边界通道。
//!
//! **捕获屏障**（RFC-009 §2.3）：参数链跨边界可见是给**柯里化固化**用的，
//! 但**函数定义体**（嵌套函数）不得借此读外层帧的值——检查函数定义体期间
//! 用 [`ScopeManager::enter_capture_barrier`] 把外层帧的值参数挡在链外
//! （编译期名/类型参数不挡：它们不进运行时帧）。挡掉后按「未解析变量」
//! 走上层既有的 E1001 判定，与「捕获外层局部变量」同码同文案。

use std::collections::{HashMap, HashSet};

use crate::frontend::core::types::identity::DefPath;
use crate::frontend::core::types::PolyType;
use crate::util::span::Span;

/// `x = value` 的绑定动作（spec §4.3「赋值优先」）。
///
/// 规范算法（`x = value` 沿作用域链向外查找）：
///
/// ```text
/// 找到 mut x           → 赋值 OK
/// 找到 x（不可变，存活）→ E2010 不可重新赋值
/// 找不到               → 在当前作用域新声明
/// ```
///
/// `mut x = value` 是**显式新声明**，同作用域撞名 → E2002；
/// 外层存在同名 → E2013（禁止遮蔽）。
///
/// # 「已 moved」分支已删除（2026-09-19）
///
/// spec 旧文有一行「找到 x（已 moved）→ 视为未找到有效绑定，重新声明」。
/// 该分支**不可达且不该存在**：
///
/// - **不可达**：判定依赖 `VarInfo::moved`，而其唯一写入点 `mark_moved` 零调用点，
///   故 `moved` 恒为 `false`。
/// - **不该存在**：move 是**路径相关**的数据流属性（`if c { move p }` 后 `p` 在
///   一条路径上已 move、另一条尚未），一个布尔字段结构上无法表达——它没有
///   分支概念。真正的 move 分析在 `layers/ownership.rs`：构建函数体 CFG，
///   以 `Alive < Moved < Dropped` 格做数据流，分支汇合取 max（保守），
///   读检查点报 E2014/E2018。
///
/// 所以「moved 后可重声明」由**重声明本身**承担：写 `mut x = v` 即新声明；
/// 想复用旧名而不写 `mut`，本来就需要一个能表达「这是新绑定」的记号。
///
/// 本函数是这条规则的**唯一实现**：`StatementChecker` 与 `ExpressionInferrer`
/// 都调它。此前两处各写一份，导致规则不一致（一处有 E2010、一处没有）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingAction {
    /// 同作用域（或跨作用域 mut）重赋值：写回既有绑定
    Reassign,
    /// 新声明：在当前作用域插入
    Declare,
    /// 不可变绑定被重赋值 → E2010
    ImmutableReassign,
    /// 显式 `mut` 重新声明同名（同作用域）→ E2002
    DuplicateDefinition,
    /// 显式 `mut` 声明撞外层同名 → E2013 禁止遮蔽
    Shadowing,
}

impl ScopeManager {
    /// 判定 `name = value` 应走哪个动作（spec §4.3）。
    ///
    /// `is_mut` 是**语句级**的 `mut` 标记（是显式新声明还是赋值）。
    /// `is_declaration_only`：纯注解声明（`x: Int` / `f: () -> Void`，无初值）。
    /// 这类语句是**声明**而非赋值，不参与 §4.3 的「沿作用域链查找」。
    /// （pass2 会预注册它们以供前向引用，若按真实绑定处理会误报 E2010。）
    ///
    /// 返回的动作由调用方执行（写回 / 插入 / 报错）——因为两个检查器的
    /// 写回方式不同（一个走 `assign_var` 带 unify 开关，一个直接 `update_var`）。
    pub fn classify_binding(
        &self,
        name: &str,
        is_mut: bool,
        is_declaration_only: bool,
    ) -> BindingAction {
        // 前向引用占位（pass2 预注册、声明语句未执行）与导入名
        // （`use` 来的 std 导出 / 跨模块符号）都**不算本文件的现有绑定**：
        // 否则顶层 `mut i = 0` 误报 E2013；`ok = ...`（撞 `std.result.ok`）误报 E2010。
        // 屏障无关口径：赋值/声明判定要看见「外层帧的那个绑定」才判得出
        // E2010 / E2013，否则会静默变成新声明（见 get_var_info_impl）。
        let info = self
            .get_var_info_unbarriered(name)
            .filter(|v| !v.forward_declared && !v.imported);
        let in_current = info.is_some() && self.var_in_current_scope(name);
        let anywhere = info.is_some();
        let existing_mut = info.map(|v| v.is_mut).unwrap_or(false);

        // 纯注解声明：总是声明（同作用域真撞名才报 E2002）
        if is_declaration_only {
            if in_current {
                return BindingAction::DuplicateDefinition;
            }
            return BindingAction::Declare;
        }

        if is_mut {
            // `mut x = value`：显式新声明
            if in_current {
                return BindingAction::DuplicateDefinition;
            }
            if anywhere {
                return BindingAction::Shadowing;
            }
            return BindingAction::Declare;
        }

        // `x = value`：赋值优先（spec §4.3）。
        //
        // 「沿作用域链向外查找 x」的两种命中（当前作用域 / 外层作用域）给出相同的
        // 动作——是赋值同一绑定，与在哪一层无关；`mut` 与否只影响 existing_mut 分支。
        // 此前写成 in_current / anywhere 两层嵌套，而两臂内容完全一致（clippy 报
        // identical blocks），是作用域层级的冗余，不是两种语义。
        if anywhere {
            if existing_mut {
                BindingAction::Reassign
            } else {
                BindingAction::ImmutableReassign
            }
        } else {
            BindingAction::Declare
        }
    }
}

/// 作用域中存储的变量信息
#[derive(Debug, Clone)]
pub struct VarInfo {
    pub poly: PolyType,
    pub is_mut: bool,
    /// 变量定义位置的 span（用于 LSP 跳转定义）
    pub definition_span: Span,
    /// 是否只是「前向引用占位」——pass2 预注册的顶层绑定，
    /// 其声明语句还未被 pass3 执行。
    ///
    /// 区别为何必要（spec §4.3）：前向引用要求「使用前名字已可见」，
    /// 但声明判定要求「`mut x = v` 时 x 还未声明」。两者共存靠这个标记：
    /// 占位项在 `classify_binding` 里**不算现有绑定**，
    /// 只有 pass3 执行到声明语句才转成真实绑定。
    pub forward_declared: bool,
    /// 是否来自 `use` 导入（std 导出或跨模块符号）。
    ///
    /// 导入名不是本文件的绑定——spec §4.3 的「沿作用域链查找」只查
    /// 程序自身声明。否则用户写 `ok = ...`（撞 `std.result.ok` 构造器）
    /// 会被误判为重赋值不可变变量 → 误报 E2010。
    pub imported: bool,
    /// 是否为**编译期名**（类型参数）：只有编译期身份，没有运行时帧槽位。
    ///
    /// 判据用途见 [`ScopeManager::enter_capture_barrier`]：嵌套函数体引用
    /// 外层帧的**值**参数要拒（RFC-009 §2.3 隐式捕获），而类型参数不进运行时
    /// 帧、不构成捕获，故不受捕获屏障遮挡。
    pub compile_time_only: bool,
    /// 6.8.5-2a 值环境：非 mut 绑定且初始化式是字面量时登记的**编译期已知值**。
    ///
    /// 挂在 VarInfo（per-binding）而不是按名字的旁表：按名的表在块内遮蔽下会取到
    /// 外层同名绑定的值，把程序特化成另一个常量——静默错值比报错严重。
    pub const_value: Option<crate::frontend::core::types::const_data::ConstValue>,
    /// 该绑定被单值钉住时，它对应的**编译期值 binder 名**（RFC-011 §4.1：`k: N` ⇒
    /// `Some("N")`）；其它绑定为 `None`。
    ///
    /// 为什么不并列保留 `pinned: bool`：钉住身份的唯一用途是「把 `k` 消解回 `N`」
    /// （C3 P3 的钉住消去），binder 名是**同一事实**的完整形态——留 bool 等于
    /// 同一信息两处存，且第二处无法表达消解目标。
    ///
    /// 挂在 VarInfo（per-binding）而不是按名字的旁表：同名**新绑定**（match 臂、
    /// 块内遮蔽）不得继承钉住身份——`match r { k => f(k - 1)(...) }` 的 `k` 是
    /// 运行期值，按名判会把它当编译期证据（t23 F1'：运行期 q=8、按名证据 41）。
    pub pin_binder: Option<String>,
    /// 该绑定的**类型身份**（D-6）：写出注解或构造器名经导入面解析出的类型路径。
    ///
    /// 为什么必须 per-binding：跨单元**同名类型**（`a.Temp` / `b.Temp`）的接收者
    /// 在类型层面都是 `Struct{name:"Temp"}`——静态类型名在导入面里是歧义名，
    /// 只有绑定登记时写出的那个名字能区分它们。挂在 VarInfo 而不是按名旁表：
    /// 块内遮蔽下按名会取到外层同名绑定的身份（与 `const_value` 同一理由）。
    pub type_identity: Option<DefPath>,
    /// 是否由函数声明语法（`name: Fn = ...` / `name: Fn = { ... }`）登记。
    /// 任务边界用它区分模块函数符号与持有闭包的值绑定（后者仍需 TaskSafe 判定）。
    pub function_declaration: bool,
    /// 该绑定作为函数值时指向的泛型函数目标键（`generic_fn_type_bounds` 的键）。
    ///
    /// `g = id` 只在当前绑定上记录函数值目标身份，约束仍由既有 bounds 表持有；
    /// 本地 lambda/普通函数/传入参数目标为 None，不凭裸名回退模块约束。
    pub function_target: Option<String>,
    /// 调用该绑定返回的泛型函数目标键（仅由可证明的直接返回/别名传播）。
    pub return_function_target: Option<String>,
    /// 模块命名空间绑定上的成员名 → 调用该成员返回的泛型函数目标键。
    pub member_return_function_targets: HashMap<String, String>,
    /// lambda 返回值目标依赖的可变绑定名（调用时重查其当前目标以保守取约束）。
    pub return_target_dependencies: Vec<String>,
    /// 静态字面量容器各元素作为函数值时的泛型目标（无目标元素为 None）。
    pub element_function_targets: Vec<Option<String>>,
}

/// 语义定义事件：绑定期单点采集，由 TypeChecker 排空进 SemanticDB（#433/LSP 语义索引）。
///
/// 采集点收敛在 [`ScopeManager`] 的四个 `add_*` 方法——所有绑定登记
/// （顶层绑定、局部变量、参数、导入名）都经它们入链，无需在各登记点散布挂钩。
/// `definition_span` 为 dummy 的事件（前向引用占位、循环变量提升）不入列：
/// 它们没有真实声明位置，引用侧的 `resolves_to` 永远不会指向它们。
#[derive(Debug, Clone)]
pub struct BindingEvent {
    pub name: String,
    pub span: Span,
    /// `poly.body` 为 `Fn` 即 Function，否则 Variable（参数也算 Variable）
    pub kind: crate::frontend::core::sema::semantic_db::DefinitionKind,
    /// 绑定类型的人类可读形态（hover 展示用）
    pub type_info: Option<String>,
}

/// 语义引用事件：一次源码级标识符解析成功（#433/LSP 语义索引）。
///
/// `resolves_to_span` 取命中 `VarInfo` 的 `definition_span`——与定义侧
/// 事件同源，保证 `resolves_to: DefId` 能在 SemanticDB 里命中定义。
/// 缓冲在 [`ScopeManager`] 上：`ExpressionInferrer` 与 `StatementChecker`
/// 共享同一实例，两个 walker 的登记天然汇入同一缓冲。
/// file_path 由排空方（TypeChecker，持有模块路径）补齐，inference 层不持有路径。
#[derive(Debug, Clone)]
pub struct SemanticRefEvent {
    pub name: String,
    /// 标识符出现位置的 span（引用本身的范围）
    pub span: Span,
    /// 命中绑定的定义位置 span
    pub resolves_to_span: Span,
}

/// 分支合并中的日志目标对：`(函数值目标, 返回目标)`。
type FunctionTargetPair = (Option<String>, Option<String>);
/// 分支基线：按绑定身份记录两项目标，供日志重放合并。
type FunctionTargetBaseline = HashMap<(Span, String), FunctionTargetPair>;

/// 作用域管理器（#295 三链模型）
///
/// 管理变量的作用域栈，支持嵌套作用域的进入与退出。
/// 整个类型检查流程共享同一个 ScopeManager 实例。
pub struct ScopeManager {
    /// 模块级绑定：顶层变量、函数名、类型名——所有代码可见
    globals: HashMap<String, VarInfo>,
    /// 参数链：函数/lambda 参数层，跨函数边界累积可见（柯里化固化）
    param_scopes: Vec<HashMap<String, VarInfo>>,
    /// 局部作用域：函数体层 + 嵌套块层；进入函数/lambda 时外层局部层整体移出
    /// （存入 saved_local_scopes），因此外层函数的局部变量不在当前链上（闭包不捕获）
    local_scopes: Vec<HashMap<String, VarInfo>>,
    /// 被 enter_fn 移出的外层局部层栈（嵌套函数支持）
    saved_local_scopes: Vec<Vec<HashMap<String, VarInfo>>>,
    /// 参数链的**捕获屏障**：索引 < 本值的参数层属于**外层函数帧**，其**值**
    /// 绑定对当前函数体不可见（引用它 = 隐式捕获，上层按未解析变量报 E1001）。
    ///
    /// 为什么只挡参数链：局部链在 `enter_fn` 时已整体移出（`saved_local_scopes`），
    /// 外层局部本就不在链上；参数链是唯一的「跨函数边界可见」通道（为柯里化
    /// 固化而设），而**嵌套函数定义**不该借它读对方帧里的值（RFC-009 §2.3：
    /// Lambda 不隐式捕获外层变量）。编译期名（类型参数）不受遮挡——它不进帧。
    param_barrier: usize,
    /// 当前正在检查的语句的键（span 起始 offset）——供 type_ledger 定位变量归属
    current_stmt_key: usize,
    /// 变量类型账本：(定义所在语句的 span offset, 变量名) → 推断类型。
    /// 作用域 pop 后条目保留，供下游（所有权检查）按位置查询（#256）。
    type_ledger: HashMap<(usize, String), PolyType>,
    /// 当前函数上下文名（#335 路径 A）：泛型体内的嵌套泛型调用请求以此为
    /// containing_fn，mono 据此对占位类型实参（TypeRef(参数名)）求值。
    /// None = 上下文未知（eval/REPL 等场景）。
    fn_context: Option<String>,
    /// 当前函数帧的**编译期值参数名**（q=0 binder；RFC-011 §4.1「单值钉住」判据）。
    ///
    /// 用途（6.9.2-B 修复 F1）：泛型体内 `k: N`（N 为编译期值参数）的**声明类型**是
    /// `TypeRef("N")`——运行期它不是常量，但**编译期可求值**（特化时 N 已知）。
    /// 名字集合只能由函数入口登记：它来自 `check_fn_body` 的 `const_subst` 键
    /// （与 `const_binders` 同一来源）。注意绑形参时该类型随后会被 `substitute`
    /// 换成基类型（`k` 最终是 `Int(64)`），故判据必须取替换前形态或登记后的名字表。
    ///
    /// 嵌套函数体用 [`ScopeManager::set_const_binders`] 的返回值保存/恢复
    /// （与 `fn_context` 同款约定）；空表 = 当前帧没有编译期值参数。
    const_binders: Vec<String>,

    /// 语义定义事件（#433）：四个 add_* 方法的采集漏斗
    binding_events: Vec<BindingEvent>,
    /// 语义引用事件（#433）：表达式解析臂经 record_reference 登记
    reference_events: Vec<SemanticRefEvent>,
    /// 任务边界捕获探针使用的写入事件：记录被重赋值或成员写入命中的绑定身份。
    /// 与 LSP 引用事件分离，不改变语义索引输出。
    write_reference_events: Vec<SemanticRefEvent>,
    /// 任务边界探针已记录过的捕获绑定身份（名字 + 定义 span）：同一绑定被
    /// 嵌套/多个 spawn 引用只报告一次；不同绑定（即使同名）各自保留。
    reported_task_capture_bindings: HashSet<(String, Span)>,
    /// 本帧目标元数据写入日志：绑定身份（定义 span + 名字）→ `(函数值目标, 返回目标)`。
    function_target_writes: Vec<(Span, String, Option<String>, Option<String>)>,
}

impl Default for ScopeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ScopeManager {
    /// 创建新的作用域管理器（三链皆空）
    pub fn new() -> Self {
        Self {
            globals: HashMap::new(),
            param_scopes: Vec::new(),
            local_scopes: Vec::new(),
            saved_local_scopes: Vec::new(),
            param_barrier: 0,
            current_stmt_key: 0,
            type_ledger: HashMap::new(),
            fn_context: None,
            const_binders: Vec::new(),
            binding_events: Vec::new(),
            reference_events: Vec::new(),
            write_reference_events: Vec::new(),
            reported_task_capture_bindings: HashSet::new(),
            function_target_writes: Vec::new(),
        }
    }

    /// 取走累积的语义定义事件（#433）：check 收尾时由 TypeChecker 调用一次
    pub fn take_binding_events(&mut self) -> Vec<BindingEvent> {
        std::mem::take(&mut self.binding_events)
    }

    /// 登记一次源码级标识符引用（#433/LSP 语义索引）：在表达式解析臂解析成功处调用。
    ///
    /// `resolves_to_span` 取命中 `VarInfo` 的 `definition_span`；dummy 定义
    /// （导入名等）照登——排空后引用的 `resolves_to` 落空 DefId，跳转按
    /// precise-only 返回 None。
    pub fn record_reference(
        &mut self,
        name: &str,
        span: Span,
        resolves_to_span: Span,
    ) {
        self.reference_events.push(SemanticRefEvent {
            name: name.to_string(),
            span,
            resolves_to_span,
        });
    }

    /// 取走累积的语义引用事件（#433）：check 收尾时由 TypeChecker 调用一次
    pub fn take_reference_events(&mut self) -> Vec<SemanticRefEvent> {
        std::mem::take(&mut self.reference_events)
    }

    /// 记录一次绑定写入（重赋值或成员写入的接收者）及其定义身份。
    pub fn record_write_reference(
        &mut self,
        name: &str,
        span: Span,
        resolves_to_span: Span,
    ) {
        self.write_reference_events.push(SemanticRefEvent {
            name: name.to_string(),
            span,
            resolves_to_span,
        });
    }

    /// 当前已登记的引用事件数（任务边界前后取差集）。
    pub fn reference_event_count(&self) -> usize {
        self.reference_events.len()
    }

    /// 自 `start` 起新增的引用事件。
    pub fn reference_events_since(
        &self,
        start: usize,
    ) -> &[SemanticRefEvent] {
        self.reference_events.get(start..).unwrap_or(&[])
    }

    /// 当前已登记的写入事件数。
    pub fn write_reference_event_count(&self) -> usize {
        self.write_reference_events.len()
    }

    /// 自 `start` 起新增的写入事件。
    pub fn write_reference_events_since(
        &self,
        start: usize,
    ) -> &[SemanticRefEvent] {
        self.write_reference_events.get(start..).unwrap_or(&[])
    }

    /// 记录一次函数声明登记（`name: Fn = ...` / `name: Fn = { ... }`）的绑定。
    /// 任务边界据此排除模块函数符号，顶层 lambda/闭包值绑定保留为可捕获绑定。
    pub fn mark_function_declaration(
        &mut self,
        name: &str,
    ) {
        for scope in self.local_scopes.iter_mut().rev() {
            if let Some(info) = scope.get_mut(name) {
                info.function_declaration = true;
                return;
            }
        }
        for scope in self.param_scopes.iter_mut().rev() {
            if let Some(info) = scope.get_mut(name) {
                info.function_declaration = true;
                return;
            }
        }
        if let Some(info) = self.globals.get_mut(name) {
            info.function_declaration = true;
        }
    }
    /// 记录/清除绑定的函数值目标身份（仅在目标实际变化时留痕）。
    pub fn set_function_target(
        &mut self,
        name: &str,
        target: Option<String>,
    ) {
        let Some(info) = self.var_info_mut_nearest(name) else {
            return;
        };
        let definition_span = info.definition_span;
        info.function_target = target.clone();
        let return_target = info.return_function_target.clone();
        // 即使值未变化也记一条路径写入：分支合流要靠每臂自己的写入判断
        // 「所有路径是否都明确赋了同一个目标」，不能拿上一臂的残留状态替代。
        self.function_target_writes.push((
            definition_span,
            name.to_string(),
            target,
            return_target,
        ));
    }
    /// 分支合流前记录函数值目标变更日志的位置。
    pub fn function_target_checkpoint(&self) -> usize {
        self.function_target_writes.len()
    }

    /// 记录/清除绑定的函数返回值目标身份（与函数值目标共用路径写入日志）。
    pub fn set_return_function_target(
        &mut self,
        name: &str,
        target: Option<String>,
    ) {
        let Some(info) = self.var_info_mut_nearest(name) else {
            return;
        };
        let definition_span = info.definition_span;
        info.return_function_target = target.clone();
        let function_target = info.function_target.clone();
        self.function_target_writes.push((
            definition_span,
            name.to_string(),
            function_target,
            target,
        ));
    }
    /// 给模块命名空间绑定登记可证明的成员返回目标（不改运行时类型面）。
    pub fn set_module_member_return_targets(
        &mut self,
        name: &str,
        targets: HashMap<String, String>,
    ) {
        if let Some(info) = self.var_info_mut_nearest(name) {
            info.member_return_function_targets.extend(targets);
        }
    }
    /// 记录 lambda 返回目标所依赖的可变绑定名（只更新元数据，不引入新约束表）。
    pub fn set_return_target_dependencies(
        &mut self,
        name: &str,
        dependencies: Vec<String>,
    ) {
        if let Some(info) = self.var_info_mut_nearest(name) {
            info.return_target_dependencies = dependencies;
        }
    }
    /// 记录静态容器绑定的元素函数目标元数据（不改运行时容器类型）。
    pub fn set_element_function_targets(
        &mut self,
        name: &str,
        targets: Vec<Option<String>>,
    ) {
        if let Some(info) = self.var_info_mut_nearest(name) {
            info.element_function_targets = targets;
        }
    }
    /// 分支合流前的可见绑定目标基线（身份 → (函数值目标, 返回目标)）。
    pub fn function_target_baseline(
        &self
    ) -> HashMap<(Span, String), (Option<String>, Option<String>)> {
        let mut out = HashMap::new();
        for (name, info) in &self.globals {
            out.insert(
                (info.definition_span, name.clone()),
                (
                    info.function_target.clone(),
                    info.return_function_target.clone(),
                ),
            );
        }
        for scope in &self.param_scopes {
            for (name, info) in scope {
                out.insert(
                    (info.definition_span, name.clone()),
                    (
                        info.function_target.clone(),
                        info.return_function_target.clone(),
                    ),
                );
            }
        }
        for scope in &self.local_scopes {
            for (name, info) in scope {
                out.insert(
                    (info.definition_span, name.clone()),
                    (
                        info.function_target.clone(),
                        info.return_function_target.clone(),
                    ),
                );
            }
        }
        out
    }
    /// 按各分支日志段合并两类目标：所有路径得到同一目标才保留，否则清除。
    pub fn merge_function_target_branches(
        &mut self,
        baseline: &FunctionTargetBaseline,
        segments: &[(usize, usize)],
        scan_start: usize,
    ) {
        let mut touched: Vec<(Span, String)> = Vec::new();
        for (span, name, _, _) in self.function_target_writes.get(scan_start..).unwrap_or(&[]) {
            let key = (*span, name.clone());
            if !touched.contains(&key) {
                touched.push(key);
            }
        }
        for key in touched {
            let mut function_outcomes: Vec<Option<String>> = Vec::with_capacity(segments.len());
            let mut return_outcomes: Vec<Option<String>> = Vec::with_capacity(segments.len());
            for &(start, end) in segments {
                let mut branch_targets: Option<(Option<String>, Option<String>)> = None;
                for (span, name, function_target, return_target) in
                    self.function_target_writes.get(start..end).unwrap_or(&[])
                {
                    if *span == key.0 && name == &key.1 {
                        branch_targets = Some((function_target.clone(), return_target.clone()));
                    }
                }
                let (function_target, return_target) = branch_targets
                    .unwrap_or_else(|| baseline.get(&key).cloned().unwrap_or((None, None)));
                function_outcomes.push(function_target);
                return_outcomes.push(return_target);
            }
            let merge_common = |outcomes: &[Option<String>]| {
                let first = outcomes.first()?.clone();
                outcomes
                    .iter()
                    .all(|outcome| outcome == &first)
                    .then_some(first)
                    .flatten()
            };
            let merged_function = merge_common(&function_outcomes);
            let merged_return = merge_common(&return_outcomes);
            if self.var_info_mut_by_identity(&key).is_some() {
                if let Some(info) = self.var_info_mut_by_identity(&key) {
                    info.function_target = merged_function.clone();
                    info.return_function_target = merged_return.clone();
                }
                self.function_target_writes
                    .push((key.0, key.1, merged_function, merged_return));
            }
        }
    }
    /// 循环等无法证明合流的出口：保守清除自 checkpoint 以来改写的目标身份。
    pub fn invalidate_tentative_function_targets(
        &mut self,
        checkpoint: usize,
    ) {
        let writes = self.function_target_writes.split_off(checkpoint);
        let mut touched: Vec<(Span, String)> = Vec::new();
        for (span, name, _, _) in writes {
            if !touched.contains(&(span, name.clone())) {
                touched.push((span, name));
            }
        }
        for key in touched {
            if self.var_info_mut_by_identity(&key).is_some() {
                if let Some(info) = self.var_info_mut_by_identity(&key) {
                    info.function_target = None;
                    info.return_function_target = None;
                }
                self.function_target_writes.push((key.0, key.1, None, None));
            }
        }
    }
    fn var_info_mut_by_identity(
        &mut self,
        key: &(Span, String),
    ) -> Option<&mut VarInfo> {
        for scope in self.local_scopes.iter_mut().rev() {
            if let Some(info) = scope.get_mut(&key.1) {
                if info.definition_span == key.0 {
                    return Some(info);
                }
            }
        }
        for scope in self.param_scopes.iter_mut().rev() {
            if let Some(info) = scope.get_mut(&key.1) {
                if info.definition_span == key.0 {
                    return Some(info);
                }
            }
        }
        self.globals
            .get_mut(&key.1)
            .filter(|info| info.definition_span == key.0)
    }
    fn var_info_mut_nearest(
        &mut self,
        name: &str,
    ) -> Option<&mut VarInfo> {
        for scope in self.local_scopes.iter_mut().rev() {
            if let Some(info) = scope.get_mut(name) {
                return Some(info);
            }
        }
        for scope in self.param_scopes.iter_mut().rev() {
            if let Some(info) = scope.get_mut(name) {
                return Some(info);
            }
        }
        self.globals.get_mut(name)
    }

    /// 赋值接收者链（字段访问 / 下标）的根变量名；非变量根返回 None。
    pub fn receiver_root_name(expr: &crate::ast::Expr) -> Option<&str> {
        use crate::ast::Expr as E;
        match expr {
            E::Var(name, _) => Some(name.as_str()),
            E::FieldAccess { expr, .. } | E::Index { expr, .. } => Self::receiver_root_name(expr),
            _ => None,
        }
    }

    /// 记录成员/下标写入命中的根绑定写事件（任务边界探针消费）。
    pub fn record_receiver_chain_write(
        &mut self,
        receiver: &crate::ast::Expr,
        write_span: Span,
    ) {
        let Some(name) = Self::receiver_root_name(receiver) else {
            return;
        };
        let Some(definition_span) = self.get_var_info(name).map(|info| info.definition_span) else {
            return;
        };
        self.record_write_reference(name, write_span, definition_span);
    }

    /// 该绑定身份是否已由任务边界捕获探针记录过。
    pub fn task_capture_recorded(
        &self,
        name: &str,
        definition_span: Span,
    ) -> bool {
        self.reported_task_capture_bindings
            .contains(&(name.to_string(), definition_span))
    }

    /// 标记该绑定身份已被任务边界捕获探针记录，后续嵌套 spawn 不重复诊断。
    pub fn mark_task_capture_recorded(
        &mut self,
        name: &str,
        definition_span: Span,
    ) {
        self.reported_task_capture_bindings
            .insert((name.to_string(), definition_span));
    }

    /// 采集一条定义事件；dummy span（占位/提升路径）不产生事件
    fn record_binding(
        &mut self,
        name: &str,
        poly: &PolyType,
        definition_span: Span,
    ) {
        if definition_span.is_dummy() {
            return;
        }
        let kind = if matches!(poly.body, crate::frontend::core::types::MonoType::Fn { .. }) {
            crate::frontend::core::sema::semantic_db::DefinitionKind::Function
        } else {
            crate::frontend::core::sema::semantic_db::DefinitionKind::Variable
        };
        self.binding_events.push(BindingEvent {
            name: name.to_string(),
            span: definition_span,
            kind,
            type_info: Some(format!("{}", poly.body)),
        });
    }

    /// 设置当前正在检查的语句（账本键来源）——由 check_stmt 在入口调用
    pub fn set_current_stmt(
        &mut self,
        span: Span,
    ) {
        self.current_stmt_key = span.start.offset;
    }

    /// 恢复进入嵌套语句前记下的账本键（check_stmt 退出时使用）。
    pub fn set_current_stmt_key(
        &mut self,
        key: usize,
    ) {
        self.current_stmt_key = key;
    }

    /// 设置当前函数上下文名（#335 路径 A）
    pub fn set_fn_context(
        &mut self,
        name: Option<String>,
    ) {
        self.fn_context = name;
    }

    /// 获取当前函数上下文名
    pub fn fn_context(&self) -> Option<&str> {
        self.fn_context.as_deref()
    }

    /// 设置当前函数帧的编译期值参数名，返回**被替换掉的旧表**（调用方保存、退出时恢复）。
    ///
    /// 与 `set_fn_context` 同款约定；嵌套函数体各登记自己的表，不继承外层。
    pub fn set_const_binders(
        &mut self,
        names: Vec<String>,
    ) -> Vec<String> {
        std::mem::replace(&mut self.const_binders, names)
    }

    /// 该名字是否当前函数帧的编译期值参数（`k: N` 的 N）。
    pub fn is_compile_time_binder(
        &self,
        name: &str,
    ) -> bool {
        self.const_binders.iter().any(|n| n == name)
    }

    /// 本帧**编译期符号名**：此刻无值、但按既有判据属于编译期的名字。
    ///
    /// 构成（6.9.2-C1 ②：只投影既有判据，不新增判据）：
    /// ① 本帧 q=0 binder 名（`const_binders`：`N` 这类可在类型位置引用的编译期值参数）；
    /// ② 按**绑定**解析到「单值钉住」的名字（`VarInfo::pin_binder`，遮蔽不继承——t23 F1'）。
    ///
    /// 用途：编期项的自由变量义务（项里出现这些名字 ⇒ 开项，归一化给 `Unproven`）。
    pub fn symbolic_term_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        names.extend(self.const_binders.iter().cloned());
        // 钉住形参按绑定解析：候选名取自可见链，逐个经 `get_var_info` 取最内层绑定
        let mut candidates: Vec<String> = Vec::new();
        candidates.extend(self.globals.keys().cloned());
        for scope in &self.param_scopes {
            candidates.extend(scope.keys().cloned());
        }
        for scope in &self.local_scopes {
            candidates.extend(scope.keys().cloned());
        }
        candidates.sort_unstable();
        candidates.dedup();
        for name in candidates {
            if self.var_pinned(&name) {
                names.push(name);
            }
        }
        names.sort_unstable();
        names.dedup();
        names
    }

    /// 该名字当前解析到的绑定是否**被单值钉住**（`k: N`）——编译期已知。
    ///
    /// 走 [`ScopeManager::get_var_info`]：与值环境取值**同一条按名解析链**
    /// （局部 → 参数 → 全局 + 捕获屏障），故同名遮蔽下拿到的是最内层绑定的
    /// 标记，不会把外层钉住形参的事实套到内层新绑定上。
    pub fn var_pinned(
        &self,
        name: &str,
    ) -> bool {
        self.get_var_info(name)
            .is_some_and(|info| info.pin_binder.is_some())
    }

    /// 该名字当前解析到的绑定被单值钉住时，返回它的**编译期值 binder 名**
    /// （`k: N` ⇒ `Some("N")`）。与 [`Self::var_pinned`] 同一条按名解析链。
    pub fn var_pin_binder(
        &self,
        name: &str,
    ) -> Option<&str> {
        self.get_var_info(name)
            .and_then(|info| info.pin_binder.as_deref())
    }

    /// 变量类型账本（只读）——所有权检查的 Move/Dup 分类用（#256）
    pub fn type_ledger(&self) -> &HashMap<(usize, String), PolyType> {
        &self.type_ledger
    }

    /// 进入一层**捕获屏障**：把当前参数链深度记为屏障（< 该深度的参数层属于
    /// 外层函数帧），返回旧值供 [`Self::restore_capture_barrier`] 恢复。
    ///
    /// 调用时机：检查**函数定义体**之前、`enter_fn` **之前**——此后压入的
    /// 参数层（本函数自己的参数）索引 ≥ 屏障，照常可见。
    ///
    /// 不用于 lambda 表达式体：表达式 lambda 的捕获是 #254 已交付机制
    /// （创建点固化），行为不变。
    pub fn enter_capture_barrier(&mut self) -> usize {
        let prev = self.param_barrier;
        self.param_barrier = self.param_scopes.len();
        prev
    }

    /// 恢复捕获屏障（函数体检查结束时与 [`Self::enter_capture_barrier`] 配对）
    pub fn restore_capture_barrier(
        &mut self,
        prev: usize,
    ) {
        self.param_barrier = prev;
    }

    /// 进入函数体（函数定义 / lambda 表达式）：
    /// 外层函数的局部层整体移出（闭包不捕获），新局部层 + 新参数层（跨边界固化可见）。
    pub fn enter_fn(&mut self) {
        self.param_scopes.push(HashMap::new());
        let outer = std::mem::take(&mut self.local_scopes);
        self.saved_local_scopes.push(outer);
        self.local_scopes = vec![HashMap::new()];
    }

    /// 退出函数体：丢弃当前函数局部层（含防御性未退出的块层），恢复外层局部层
    pub fn exit_fn(&mut self) {
        self.param_scopes.pop();
        if let Some(outer) = self.saved_local_scopes.pop() {
            self.local_scopes = outer;
        } else {
            self.local_scopes.clear();
        }
    }

    /// 进入块作用域（if/while/for body 等）：块不逃逸，局部变量完全穿透
    pub fn enter_block(&mut self) {
        self.local_scopes.push(HashMap::new());
    }

    /// 退出块作用域
    pub fn exit_block(&mut self) {
        if !self.local_scopes.is_empty() {
            self.local_scopes.pop();
        }
    }

    /// 添加局部变量：模块级（local_scopes 空）进 globals，函数体内进当前局部层
    pub fn add_var(
        &mut self,
        name: String,
        poly: PolyType,
        is_mut: bool,
        definition_span: Span,
    ) {
        self.type_ledger
            .insert((self.current_stmt_key, name.clone()), poly.clone());
        self.record_binding(&name, &poly, definition_span);
        // 同一绑定的重新登记（如函数声明体检查前后重写类型）保留声明种类。
        let function_declaration = if self.local_scopes.is_empty() {
            self.globals
                .get(&name)
                .is_some_and(|info| info.function_declaration)
        } else {
            self.local_scopes
                .last()
                .and_then(|scope| scope.get(&name))
                .is_some_and(|info| info.function_declaration)
        };
        let info = VarInfo {
            poly,
            is_mut,
            definition_span,
            forward_declared: false,
            imported: false,
            compile_time_only: false,
            const_value: None,
            pin_binder: None,
            type_identity: None,
            function_declaration,
            function_target: None,
            return_function_target: None,
            member_return_function_targets: HashMap::new(),
            return_target_dependencies: Vec::new(),
            element_function_targets: Vec::new(),
        };
        if self.local_scopes.is_empty() {
            self.globals.insert(name, info);
        } else {
            self.local_scopes.last_mut().unwrap().insert(name, info);
        }
    }

    /// 记下绑定的**类型身份**（D-6）：写出注解/构造器经导入面解析出的类型路径。
    ///
    /// 只写已解析的事实：名字在导入面里歧义或未知 ⇒ 不写（无身份 ⇒ 调用点退回
    /// 静态类型名，与今天一致，不猜）。
    pub fn set_type_identity(
        &mut self,
        name: &str,
        path: DefPath,
    ) {
        for scope in self.local_scopes.iter_mut().rev() {
            if let Some(entry) = scope.get_mut(name) {
                entry.type_identity = Some(path);
                return;
            }
        }
        if let Some(entry) = self.globals.get_mut(name) {
            entry.type_identity = Some(path);
        }
    }

    /// 绑定的类型身份（D-6）：无身份 ⇒ None
    pub fn type_identity(
        &self,
        name: &str,
    ) -> Option<&DefPath> {
        for scope in self.local_scopes.iter().rev() {
            if let Some(entry) = scope.get(name) {
                return entry.type_identity.as_ref();
            }
        }
        self.globals
            .get(name)
            .and_then(|e| e.type_identity.as_ref())
    }

    /// 注入「前向引用占位」：名字可见（供函数体引用后置绑定），
    /// 但 `classify_binding` 不把它当现有绑定。
    ///
    /// 用途：pass2 预注册顶层绑定时调用——前向引用（`main` 中引用后置绑定）
    /// 要求「使用前名字已可见」，而 spec §4.3 的声明判定要求
    /// 「`mut x = v` 时 x 还未声明」。两者靠这个标记共存。
    pub fn add_forward_declared_var(
        &mut self,
        name: String,
        poly: PolyType,
        definition_span: Span,
    ) {
        self.record_binding(&name, &poly, definition_span);
        let info = VarInfo {
            poly,
            is_mut: false,
            definition_span,
            forward_declared: true,
            imported: false,
            compile_time_only: false,
            const_value: None,
            pin_binder: None,
            type_identity: None,
            function_declaration: false,
            function_target: None,
            return_function_target: None,
            member_return_function_targets: HashMap::new(),
            return_target_dependencies: Vec::new(),
            element_function_targets: Vec::new(),
        };
        if self.local_scopes.is_empty() {
            self.globals.insert(name, info);
        } else {
            self.local_scopes.last_mut().unwrap().insert(name, info);
        }
    }

    /// 注入「导入名」：来自 `use` 的符号（std 导出 / 跨模块）。
    /// 可见可调用，但**不是本文件的绑定**——不参与 spec §4.3 的赋值判定。
    pub fn add_imported_var(
        &mut self,
        name: String,
        poly: PolyType,
        definition_span: Span,
    ) {
        self.record_binding(&name, &poly, definition_span);
        let info = VarInfo {
            poly,
            is_mut: false,
            definition_span,
            forward_declared: false,
            imported: true,
            compile_time_only: false,
            const_value: None,
            pin_binder: None,
            type_identity: None,
            function_declaration: false,
            function_target: None,
            return_function_target: None,
            member_return_function_targets: HashMap::new(),
            return_target_dependencies: Vec::new(),
            element_function_targets: Vec::new(),
        };
        if self.local_scopes.is_empty() {
            self.globals.insert(name, info);
        } else {
            self.local_scopes.last_mut().unwrap().insert(name, info);
        }
    }

    /// 添加参数（函数签名参数 / lambda 参数）：进参数链，跨函数边界可见（柯里化固化）
    pub fn add_param(
        &mut self,
        name: String,
        poly: PolyType,
        is_mut: bool,
        definition_span: Span,
    ) {
        self.add_param_kind(name, poly, is_mut, definition_span, false, None);
    }

    /// 添加**被单值钉住**的值参数（`k: N`，N 为本帧编译期值参数）。
    ///
    /// 与 [`ScopeManager::add_param`] 的唯一差异是记下 [`VarInfo::pin_binder`]
    /// （`k: N` ⇒ `"N"`）：该绑定编译期已知（可作证据，且能被消解回 binder）。
    /// 标记随绑定走，同名新绑定不继承。
    pub fn add_pinned_param(
        &mut self,
        name: String,
        poly: PolyType,
        is_mut: bool,
        definition_span: Span,
        binder: String,
    ) {
        self.add_param_kind(name, poly, is_mut, definition_span, false, Some(binder));
    }

    /// 添加**类型参数**（`f: (T: Type) -> ...` 的 T）：同样进参数链（体内类型
    /// 位置引用它要能解析），但标记为[编译期名](VarInfo::compile_time_only)——
    /// 它没有运行时帧槽位，故嵌套函数体引用它**不构成**对外层帧的取值。
    pub fn add_type_param(
        &mut self,
        name: String,
        poly: PolyType,
        definition_span: Span,
    ) {
        self.add_param_kind(name, poly, false, definition_span, true, None);
    }

    /// 参数链入链的唯一实现（值参数与类型参数共用；`compile_time_only` 是差异点）
    fn add_param_kind(
        &mut self,
        name: String,
        poly: PolyType,
        is_mut: bool,
        definition_span: Span,
        compile_time_only: bool,
        pin_binder: Option<String>,
    ) {
        self.type_ledger
            .insert((self.current_stmt_key, name.clone()), poly.clone());
        self.record_binding(&name, &poly, definition_span);
        let info = VarInfo {
            poly,
            is_mut,
            definition_span,
            forward_declared: false,
            imported: false,
            compile_time_only,
            const_value: None,
            pin_binder,
            type_identity: None,
            function_declaration: false,
            function_target: None,
            return_function_target: None,
            member_return_function_targets: HashMap::new(),
            return_target_dependencies: Vec::new(),
            element_function_targets: Vec::new(),
        };
        if let Some(scope) = self.param_scopes.last_mut() {
            scope.insert(name, info);
        } else {
            self.globals.insert(name, info);
        }
    }

    /// 获取变量：局部链（内→外）→ 参数链（内→外）→ 全局
    /// 6.8.5-2a：登记某个绑定的编译期已知值（值环境）。
    ///
    /// 只对**已存在的绑定**生效——调用方保证 name 已经 add_var 入链；找不到
    /// 则什么也不做（前向占位等非常规形态不登记，宁可少特化不可错特化）。
    pub fn set_const_value(
        &mut self,
        name: &str,
        value: crate::frontend::core::types::const_data::ConstValue,
    ) {
        for scope in self.local_scopes.iter_mut().rev() {
            if let Some(info) = scope.get_mut(name) {
                info.const_value = Some(value);
                return;
            }
        }
        for scope in self.param_scopes.iter_mut().rev() {
            if let Some(info) = scope.get_mut(name) {
                info.const_value = Some(value);
                return;
            }
        }
        if let Some(info) = self.globals.get_mut(name) {
            info.const_value = Some(value);
        }
    }

    /// 6.8.5-2a：读某个绑定的编译期已知值（值环境查询，读值口径）。
    ///
    /// 用 get_var_info（含捕获屏障）：屏障外的绑定在当前函数体里读不到值，
    /// 也就不该参与特化。
    pub fn get_var_const_value(
        &self,
        name: &str,
    ) -> Option<&crate::frontend::core::types::const_data::ConstValue> {
        self.get_var_info(name).and_then(|i| i.const_value.as_ref())
    }

    /// 值环境里的**全部**编译期常量绑定（名字 → 值；可见面 = 全局 ∪ 参数链 ∪ 当前
    /// 局部链，由外向内，内层同名后写覆盖——与按名查找的可见性一致）。
    ///
    /// 用途（量词读数 / issue #533，6.9.2-B 的第三类证据）：单值表达式（`k - 1`）的
    /// 编译期求值要把表达式里的自由名绑进既有 `ConstGenericEval`；求值器按名取用，
    /// 故这里给出可绑定的全集，不在调用点逐个反推自由变量。
    ///
    /// **不含** `saved_local_scopes`（`enter_fn` 移出的外层函数局部层）：那些绑定
    /// 在当前函数体里本就不可见，把它们当证据会读到别的帧的值。
    pub fn const_bindings(
        &self
    ) -> Vec<(String, crate::frontend::core::types::const_data::ConstValue)> {
        // 候选名先收齐（各链的全集），再**逐个按名解析到最内层绑定**取值。
        // 不能按链摊平后逐个 push：那样「臂内 `k0`（运行期绑定，无 const_value）」
        // 会被跳过，外层全局 `k0 = 7` 顶上来，把 `k0 - 1` 算成 6——而运行期是 8
        // （t23 F1' 的值环境面）。按名解析到绑定后，最内层没值即该名不参与求值。
        let mut names: Vec<String> = Vec::new();
        names.extend(self.globals.keys().cloned());
        for scope in &self.param_scopes {
            names.extend(scope.keys().cloned());
        }
        for scope in &self.local_scopes {
            names.extend(scope.keys().cloned());
        }
        names.sort_unstable();
        names.dedup();
        names
            .into_iter()
            .filter_map(|name| {
                // 与 `get_var_const_value` 同一条解析链（含捕获屏障）
                let value = self.get_var_info(&name)?.const_value.clone()?;
                Some((name, value))
            })
            .collect()
    }

    pub fn get_var(
        &self,
        name: &str,
    ) -> Option<&PolyType> {
        self.get_var_info(name).map(|info| &info.poly)
    }

    /// 获取变量完整信息（含可变性）：局部 → 参数 → 全局
    ///
    /// 参数链上「外层函数帧」的**值**绑定被捕获屏障挡住（见
    /// [`Self::enter_capture_barrier`]）：按未解析返回，让上层发出与
    /// 「未知变量」同码同文案的 E1001。编译期名（类型参数）不挡。
    ///
    /// 这是**读值**口径（表达式求值 / 语句读）。声明与赋值判定另走
    /// 屏障无关的 `Self::get_var_info_unbarriered`，见其注释。
    pub fn get_var_info(
        &self,
        name: &str,
    ) -> Option<&VarInfo> {
        self.get_var_info_impl(name, true)
    }

    /// 完整信息查询的实现（`respect_param_barrier` 决定是否套捕获屏障）。
    ///
    /// **声明与赋值判定传 `false`**（spec §4.3 的「沿作用域链向外查找」）：
    /// 屏障只表达「读值层面外层帧不可见」，不是「那个绑定不存在」。若让屏障
    /// 参与赋值判定，`n = 5`（n 是外层参数）会从 E2010 变成「静默新声明」，
    /// 而 ir_gen 并无对应的槽位落实——等于新开一条静默通道。
    fn get_var_info_impl(
        &self,
        name: &str,
        respect_param_barrier: bool,
    ) -> Option<&VarInfo> {
        for scope in self.local_scopes.iter().rev() {
            if let Some(info) = scope.get(name) {
                return Some(info);
            }
        }
        for (idx, scope) in self.param_scopes.iter().enumerate().rev() {
            let Some(info) = scope.get(name) else {
                continue;
            };
            if respect_param_barrier && idx < self.param_barrier && !info.compile_time_only {
                // 外层帧的值参数：读它要取对方帧槽位 = 隐式捕获（RFC-009 §2.3）。
                continue;
            }
            return Some(info);
        }
        self.globals.get(name)
    }

    /// 屏障无关的完整信息查询（声明/赋值判定专用，见 [`Self::get_var_info_impl`]）
    fn get_var_info_unbarriered(
        &self,
        name: &str,
    ) -> Option<&VarInfo> {
        self.get_var_info_impl(name, false)
    }

    /// 检查变量是否可变（局部 → 参数 → 全局）
    pub fn var_is_mutable(
        &self,
        name: &str,
    ) -> Option<bool> {
        self.get_var_info(name).map(|info| info.is_mut)
    }

    /// 变量是否在局部/参数作用域中（不含全局）。
    /// 赋值统一判据用：局部程序变量的重赋值强制类型统一（E1002）；
    /// 仅存在于全局（std/模块导出）的名字不走统一——全局导出是不可变导入，
    /// 与其撞名的局部赋值（如 `first = xs[0]` 撞 std.list.first）保持旧覆写行为。
    pub fn var_in_local_scopes(
        &self,
        name: &str,
    ) -> bool {
        self.local_scopes.iter().any(|s| s.contains_key(name))
            || self.param_scopes.iter().any(|s| s.contains_key(name))
    }

    /// 从当前局部层移除变量
    pub fn remove_var(
        &mut self,
        name: &str,
    ) -> bool {
        self.local_scopes
            .last_mut()
            .map(|scope| scope.remove(name).is_some())
            .unwrap_or(false)
    }

    /// 更新变量（局部 → 参数 → 全局找到第一个）；未找到则按 add_var 添加
    pub fn update_var(
        &mut self,
        name: &str,
        poly: PolyType,
    ) {
        self.type_ledger
            .insert((self.current_stmt_key, name.to_string()), poly.clone());
        if !self.set_var_poly_in_scopes(name, poly.clone()) {
            // 未找到：按局部变量添加
            self.add_var(name.to_string(), poly, false, Span::default());
        }
    }

    /// 当前正在检查的语句键（`type_ledger` 定位键）。
    pub fn current_stmt_key(&self) -> usize {
        self.current_stmt_key
    }

    /// 按声明语句键同步更新 `type_ledger` 与可见作用域中的变量 `poly`。
    ///
    /// 供函数体推断结束后回写声明时的函数类型：不依赖当前 `current_stmt_key`
    /// （此时它已指向体内末条语句），也不触发未找到时的 `add_var`。
    pub fn update_var_type_at_declaration(
        &mut self,
        name: &str,
        decl_stmt_key: usize,
        poly: PolyType,
    ) {
        self.type_ledger
            .insert((decl_stmt_key, name.to_string()), poly.clone());
        self.set_var_poly_in_scopes(name, poly);
    }

    /// 按局部 → 参数 → 全局顺序更新第一个同名绑定的 `poly`；返回是否命中。
    fn set_var_poly_in_scopes(
        &mut self,
        name: &str,
        poly: PolyType,
    ) -> bool {
        for scope in self.local_scopes.iter_mut().rev() {
            if let Some(info) = scope.get_mut(name) {
                info.poly = poly;
                return true;
            }
        }
        for scope in self.param_scopes.iter_mut().rev() {
            if let Some(info) = scope.get_mut(name) {
                info.poly = poly;
                return true;
            }
        }
        if let Some(info) = self.globals.get_mut(name) {
            info.poly = poly;
            return true;
        }
        false
    }

    /// 检查变量是否存在于当前局部层
    pub fn var_in_current_scope(
        &self,
        name: &str,
    ) -> bool {
        // 模块级（三链全空）：当前作用域就是 `globals`。
        //
        // 此前只看 `local_scopes`，于是顶层的 `mut d = 1; mut d = 2` 被当成
        // 「外层存在同名」→ 误报 E2013（禁止遮蔽），而正确诊断是 E2002
        //（同作用域重复定义）。函数体内同写法报 E2002，顶层报 E2013——
        // 同一语法两个诊断，因为顶层绑定住在 `globals`。
        if self.at_module_level() {
            return self.globals.contains_key(name);
        }
        self.local_scopes
            .last()
            .is_some_and(|s| s.contains_key(name))
    }

    /// 检查变量是否存在于任何链
    pub fn var_in_any_scope(
        &self,
        name: &str,
    ) -> bool {
        // 声明口径（如 for 变量遮蔽检查）：同 classify_binding，屏障无关。
        self.get_var_info_unbarriered(name).is_some()
    }

    /// 是否在模块级（三链全空 = 无函数边界、无块层，#295）
    pub fn at_module_level(&self) -> bool {
        self.local_scopes.is_empty() && self.param_scopes.is_empty()
    }

    /// 获取所有非全局变量（局部 + 参数，内层覆盖外层）——
    /// 用于函数退出前的 function_local_vars 保存
    pub fn vars(&self) -> HashMap<String, PolyType> {
        let mut result = HashMap::new();
        for scope in &self.param_scopes {
            for (name, info) in scope {
                result.insert(name.clone(), info.poly.clone());
            }
        }
        for scope in &self.local_scopes {
            for (name, info) in scope {
                result.insert(name.clone(), info.poly.clone());
            }
        }
        result
    }

    /// 非全局绑定的**绑定身份**视图（#601）。
    ///
    /// 身份 = 定义位置 + 名字（[`VarInfo::definition_span`] 与语义定义事件同源）：
    /// 不同函数 / 不同块里的同名绑定各是各的条目。按名合并的旧视图
    /// （[`Self::vars`]）因此不再唯一——跨函数同名不同签名的类型事实要在
    /// 身份层面保留，不能由「最后写赢」的名字表顶替。
    ///
    /// 顺序按定义位置升序（源码顺序）：调用方按「最后写入者」合并时结果确定，
    /// 不受 HashMap 迭代序影响。
    pub fn var_bindings(&self) -> Vec<((crate::util::span::Span, String), PolyType)> {
        let mut result: HashMap<(crate::util::span::Span, String), PolyType> = HashMap::new();
        for scope in &self.param_scopes {
            for (name, info) in scope {
                result.insert((info.definition_span, name.clone()), info.poly.clone());
            }
        }
        for scope in &self.local_scopes {
            for (name, info) in scope {
                result.insert((info.definition_span, name.clone()), info.poly.clone());
            }
        }
        let mut ordered: Vec<_> = result.into_iter().collect();
        ordered.sort_by(|((left, left_name), _), ((right, right_name), _)| {
            left.start
                .offset
                .cmp(&right.start.offset)
                .then_with(|| left_name.cmp(right_name))
        });
        ordered
    }
    /// 全局绑定（模块级变量/函数名/类型名）的只读访问
    pub fn globals(&self) -> &HashMap<String, VarInfo> {
        &self.globals
    }

    /// 获取所有非全局变量及可变性（局部 + 参数，内层覆盖外层）
    pub fn vars_with_mut(&self) -> HashMap<String, VarInfo> {
        let mut result = HashMap::new();
        for scope in &self.param_scopes {
            for (name, info) in scope {
                result.insert(name.clone(), info.clone());
            }
        }
        for scope in &self.local_scopes {
            for (name, info) in scope {
                result.insert(name.clone(), info.clone());
            }
        }
        result
    }

    /// 获取当前（最内层）局部层的变量，保留可变性——
    /// 用于 promote_loop_vars_to_parent_scope
    pub fn current_scope_vars(&self) -> HashMap<String, VarInfo> {
        self.local_scopes.last().cloned().unwrap_or_default()
    }

    /// 获取当前局部层深度
    pub fn scope_level(&self) -> usize {
        self.local_scopes.len()
    }
}
