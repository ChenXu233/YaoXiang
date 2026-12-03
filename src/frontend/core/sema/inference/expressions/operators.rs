//! 运算符族（WBS S14.3）：二元 / 一元 / 相等推断与运算符派发查询。
//!
//! 与 `super`（`expressions/mod.rs`）的分界：本文件放「运算符判据与派发」；
//! 字面量与 λ 在 `core.rs`，表达式总分派在 `dispatch.rs`。`E1002_ARITH_EXPECTED`
//! 与 `StatementChecker` 的二元臂共用，由 `mod.rs` 重导出保持单一来源。

use crate::ast::{BinOp, UnOp};
use crate::frontend::core::sema::judgement::decide;
use crate::frontend::core::types::MonoType;
use crate::util::diagnostic::{ErrorCodeDefinition, Result};

use super::ExpressionInferrer;
use super::{never_short_circuit, read_view, NeverShortCircuit};
use crate::frontend::core::types::identity::Nominal;

impl<'a> ExpressionInferrer<'a> {
    /// 推断二元操作符表达式类型
    ///
    /// RFC-011b: 算术运算双路——白名单快路径（含 Int~Float 混合 widening）
    /// 先行，miss 后查接口实现登记表：native 条目取登记结果类型（如
    /// `Add(Int, Float, Float)`），用户条目额外记录 OperatorDispatch 供
    /// ir_gen 派发方法调用。都 miss 报 E1002 并提示需实现对应接口。
    pub fn infer_binary(
        &mut self,
        op: &BinOp,
        left: &MonoType,
        right: &MonoType,
        span: crate::util::span::Span,
        receiver: &crate::ast::Expr,
    ) -> Result<MonoType> {
        // 底部类型 vacuous（issue #469 处 3）：绑定失败毒化登记（`Never` 占位）
        // 或不可达表达式里的运算不施加任何类型约束——unify 的爆炸原理
        // （`solver.rs` 的 `Never <: T`）在运算位的同款延伸。毒化的引用参与
        // 算术/比较时必须静默通过，否则 E1001 消了、E1002 又冒出来。
        // 判据收敛为共享纯函数 `never_short_circuit`（issue #509 残留④，与
        // StatementChecker 二元运算臂同源）；结果取另一侧的具体形态，两侧都
        // 是 Never 时无信息可依，由调用方发 fresh var 推迟。
        if let Some(verdict) = never_short_circuit(left, right) {
            return Ok(match verdict {
                NeverShortCircuit::Both => self.solver.new_var(),
                NeverShortCircuit::TakeRight => right.clone(),
                NeverShortCircuit::TakeLeft => left.clone(),
            });
        }
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
                // RFC-009 读透明：借用值参与算术按 inner 类型判定（读穿透）
                let l = read_view(left);
                let r = read_view(right);
                if let Some(t) = super::arithmetic_result_ty(self.solver, &l, &r) {
                    Ok(t)
                } else {
                    // 未绑定类型变量（无标注 lambda 参数等）：把变量与**另一侧的
                    // 具体类型**统一，结果取该具体类型。这样 `x * 2` 里
                    // `x: TypeVar` 会被绑成 `Int`，`fn(x: Int) -> Int` 的返回类型
                    // 得以定型（调用方 `map(.., f: (item: T) -> R)` 的 `R` 才能解出）。
                    //
                    // 仅当**两侧都是**未绑定变量时才真的无法判定，返回 fresh 推迟
                    // ——此时无具体类型可依，强行 unify 会把两个独立参数错误地
                    // 绑在一起（破坏 `fn(Any, Any)` 的独立性）。
                    let (lv, rv) = (
                        matches!(left, MonoType::TypeVar(_)),
                        matches!(right, MonoType::TypeVar(_)),
                    );
                    if lv && !rv {
                        let _ = self.solver.unify(left, right);
                        return Ok(self.solver.resolve_type(right));
                    }
                    if rv && !lv {
                        let _ = self.solver.unify(left, right);
                        return Ok(self.solver.resolve_type(left));
                    }
                    if lv && rv {
                        return Ok(self.solver.new_var());
                    }
                    // RFC-011b：登记表查询（用户实例化的运算符重载）
                    if let Some(result) = self.query_operator_dispatch(op, &l, &r, span, receiver) {
                        return Ok(result);
                    }
                    // 类型层不认的组合宁拒不静默：fresh var 兜底会让
                    // `1 + "a"` 纸面通过、运行期错译（#271 同款纪律）
                    Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[&l, &r]);
                        ErrorCodeDefinition::type_mismatch(
                            // 接受集文面与 StatementChecker 同源（issue #509 残留③，
                            // 基文见 expressions::E1002_ARITH_EXPECTED）；本臂 miss
                            // 后仍查接口派发，保留既有后缀
                            &format!("{E1002_ARITH_EXPECTED}或实现对应算术接口"),
                            &format!("{} 与 {}", names[0], names[1]),
                        )
                        .build()
                    })
                }
            }
            BinOp::Mod => {
                let l = read_view(left);
                let r = read_view(right);
                if let (MonoType::Int(_), MonoType::Int(_)) = (&l, &r) {
                    Ok(l)
                } else if let (MonoType::Float(_), MonoType::Float(_)) = (&l, &r) {
                    Ok(l)
                } else if let (MonoType::Int(_), MonoType::Float(_))
                | (MonoType::Float(_), MonoType::Int(_)) = (&l, &r)
                {
                    // RFC-011b：混合 widening，结果恒 Float
                    Ok(MonoType::Float(64))
                } else if matches!(left, MonoType::TypeVar(_))
                    || matches!(right, MonoType::TypeVar(_))
                {
                    // 未绑定类型变量延后判定（同 Add/Sub/Mul/Div 臂注释）
                    Ok(self.solver.new_var())
                } else {
                    // RFC-011b：登记表查询（用户实例化的 % 重载）
                    if let Some(result) = self.query_operator_dispatch(op, &l, &r, span, receiver) {
                        return Ok(result);
                    }
                    Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[&l, &r]);
                        ErrorCodeDefinition::type_mismatch(
                            // #509 残留③同族登记：Mod 的白名单接受集与 Add 族不同
                            // （Int/Float，无 String/List），不与 E1002_ARITH_EXPECTED
                            // 收敛——同一常量承载两个接受集才是错。文面单点，无拷贝。
                            "Int/Float（两侧同型）或实现 Modulo 接口",
                            &format!("{} 与 {}", names[0], names[1]),
                        )
                        .build()
                    })
                }
            }
            BinOp::Eq | BinOp::Neq | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                // 比较两侧必须同型：`unify` 失败即报错，不再丢弃。
                //
                // 此前 `let _ = unify(...)` 吞掉错误，`1 < "x"` / `1 < 2.5`
                // 编译期放行、运行期报 E6007；而常量折叠路径（ir_gen）却能
                // 折出结果——同一表达式写在顶层能折、写在函数体内就炸（B9）。
                // RFC-011b 只承诺混合**算术**（Add/Sub/Mul/Div），比较保持
                // 「两侧同型」的原生快路径，故此处按纪律拒绝。
                if let Err(failure) = decide(
                    self.solver,
                    left,
                    right,
                    Some(span),
                    self.type_defs,
                    self.dep_env,
                ) {
                    return Err(failure.or_site({
                        let names = crate::frontend::core::types::mono::render_type_names(&[
                            &self.solver.resolve_type(left),
                            &self.solver.resolve_type(right),
                        ]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
                            .at(span)
                            .build()
                    }));
                }
                Ok(MonoType::Bool)
            }
            BinOp::And | BinOp::Or => {
                if let (MonoType::Bool, MonoType::Bool) = (left, right) {
                    Ok(MonoType::Bool)
                } else {
                    Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[left, right]);
                        ErrorCodeDefinition::logical_operand_type_mismatch(&names[0], &names[1])
                            .build()
                    })
                }
            }
            BinOp::Range => {
                // #300 I 项：表达式级入口（infer_expr BinOp 臂）已拦截，此处仅为
                // 直接调用 infer_binary 的路径兜底——无表达式形状可查，按基础形态处理
                let elem_ty = if left == right {
                    left.clone()
                } else {
                    let _ = self.solver.unify(left, right);
                    left.clone()
                };
                Ok(MonoType::Generic {
                    name: Nominal::flat(AsRef::<str>::as_ref(&("Range")))
                        .expect("type name must be bare and non-empty"),
                    args: vec![elem_ty],
                })
            }
            // #285: 位运算/移位仅限 Int（SPEC §2.2 级 7/8）
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => {
                if let (MonoType::Int(_), MonoType::Int(_)) = (left, right) {
                    Ok(left.clone())
                } else {
                    Err(ErrorCodeDefinition::type_mismatch("Int", &format!("{}", left)).build())
                }
            }
            BinOp::Assign => Ok(MonoType::Void),
        }
    }
    /// RFC-011b: 算术运算的登记表查询。命中用户实例化时记录 OperatorDispatch
    /// （ir_gen 据此生成 `Call "Type.method"`），native 命中直接取登记结果类型
    /// （运算符保持原生指令，不走方法调用）。
    fn query_operator_dispatch(
        &mut self,
        op: &BinOp,
        l: &MonoType,
        r: &MonoType,
        span: crate::util::span::Span,
        receiver: &crate::ast::Expr,
    ) -> Option<MonoType> {
        use crate::frontend::core::sema::operator_interfaces as ops;
        let iface = ops::arithmetic_interface(op)?;
        let hit = ops::query_operator_template(
            self.interface_impl_registry,
            self.generic_type_defs,
            self.solver,
            iface,
            &[l.clone(), r.clone()],
        );
        let (entry, remaining) = match hit {
            Some(hit) => hit,
            None => {
                // RFC-011b：约束形参延迟派发——操作数是带匹配约束的
                // 当前函数类型形参（TypeRef("T")）→ 记形参名派发，ir_gen
                // 发 `Call "T.add"`，mono 特化时按类型实参改写
                if let Some(pn) = self.constrained_operand_param(op, l, r) {
                    let method = ops::spec(iface)
                        .map(|s| s.method.to_string())
                        .unwrap_or_else(|| "add".to_string());
                    // 约束形参名不是类型身份：名字就是形参占位 `T.add`，mono 特化
                    // 时按类型实参改写（不经导入面——形参名不在类型名空间里）
                    let dispatch_name = format!("{pn}.{method}");
                    // 约束形参延迟派发：结果位就是形参自身（mono 特化时改写）。
                    let result_ty = MonoType::TypeRef(
                        Nominal::flat(AsRef::<str>::as_ref(&(pn)))
                            .expect("type name must be bare and non-empty"),
                    );
                    self.operator_dispatches.push(ops::OperatorDispatch {
                        span,
                        type_name: pn.clone(),
                        method,
                        dispatch_name,
                        negate: false,
                        result_type: Some(result_ty.clone()),
                    });
                    return Some(result_ty);
                }
                return None;
            }
        };
        let result_ty = remaining.first()?.clone();
        if !entry.native {
            let type_name = entry.impl_type.clone();
            let method = entry
                .methods
                .first()
                .cloned()
                .unwrap_or_else(|| "add".to_string());
            let dispatch_name = super::operator_dispatch_name(
                self.scope,
                self.import_face,
                receiver,
                &type_name,
                &method,
            );
            self.operator_dispatches.push(ops::OperatorDispatch {
                span,
                type_name,
                method,
                dispatch_name,
                negate: false,
                result_type: Some(result_ty.clone()),
            });
        }
        Some(result_ty)
    }
    /// 约束形参判定：操作数是 TypeRef("T") 且 T 带与运算符匹配的约束接口
    /// → 返回形参名（延迟派发）
    fn constrained_operand_param(
        &self,
        op: &BinOp,
        l: &MonoType,
        r: &MonoType,
    ) -> Option<String> {
        use crate::frontend::core::sema::operator_interfaces as ops;
        let iface = ops::arithmetic_interface(op)?;
        let constraints = self.current_fn_param_constraints.as_ref()?;
        for operand in [l, r] {
            if let MonoType::TypeRef(pn) = operand {
                if constraints.get(pn.bare()).map(|s| s.as_str()) == Some(iface) {
                    return Some(pn.clone().bare().to_string());
                }
            }
        }
        None
    }
    /// RFC-011b: `==` / `!=` 的类型判定与派发记录。
    ///
    /// 非记录形态按比较「两侧同型」纪律判定（issue #549，2026-11-20 用户裁决
    /// 甲案；与 `infer_binary` 排序比较臂同款 `decide` 入口）：两侧 unify 失败
    /// 报 E1002，不再吞错误放行异型比较。放行面按既有规则收窄——`Any`/`Never`
    /// 侧走 unify 顶部/底部类型规则放行（std/test.yx 的 `Any == Any` 槽位），
    /// TypeVar 一侧延后判定（泛型体内合法），借用操作数按 RFC-009 读穿透剥层
    /// （std/list.yx 的 `list[i] == item` 形态 (A, &A) 剥借用后同型）。至少一侧
    /// 为记录类型时进接口判定：显式 `Equal(T, T)` 实例化优先（记 OperatorDispatch
    /// 供 ir_gen 派发方法调用），否则结构推导——全字段可比且不含 `&mut` 线性
    /// 令牌则原生逐字段比较，失败报 E1101（指明拖后腿的字段）。
    pub fn infer_equality(
        &mut self,
        op: &BinOp,
        left_ty: &MonoType,
        right_ty: &MonoType,
        span: crate::util::span::Span,
        receiver: &crate::ast::Expr,
    ) -> Result<MonoType> {
        use crate::frontend::core::sema::operator_interfaces as ops;
        let negate = matches!(op, BinOp::Neq);
        let l = read_view(left_ty);
        let r = read_view(right_ty);

        // 未定型类型变量一侧：延后判定（保持既有行为，泛型体内合法）
        if matches!(left_ty, MonoType::TypeVar(_)) || matches!(right_ty, MonoType::TypeVar(_)) {
            let _ = self.solver.unify(left_ty, right_ty);
            return Ok(MonoType::Bool);
        }

        let l_record = self.as_user_record(&l);
        let r_record = self.as_user_record(&r);

        // RFC-010：和类型相等 = 类型身份 + 变体序 + 载荷（RFC-010「运行时表示与相等」），
        // **不走结构推导**——和类型的字段全是变体构造器（函数），结构推导必然判
        // 「字段不可比较」而拒绝。此前 `Color.green() == Color.green()`（两侧都是
        // 构造器产物 Generic）走本函数的早退分支能过，但 `mk() == Color.green()`
        // （一侧是注解形态 TypeRef，经 type_defs 落成 Struct）会掉进结构推导报
        // E1101——同一表达式因变量来源不同而结果不同。名义命中即放行。
        //
        // 同名还必须**实参兼容**：`Option(Int).none() == Option(String).none()`
        // 名义都是 "Option"，只比名字会静默判等（实为不同类型身份的变体）。
        let l_sum = self.as_sum_type_name(&l);
        let r_sum = self.as_sum_type_name(&r);
        if let (Some(ln), Some(rn)) = (&l_sum, &r_sum) {
            if ln == rn {
                if self.solver.unify(left_ty, right_ty).is_err() {
                    return Err({
                        let names = crate::frontend::core::types::mono::render_type_names(&[
                            &self.solver.resolve_type(left_ty),
                            &self.solver.resolve_type(right_ty),
                        ]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
                            .at(span)
                            .build()
                    });
                }
                return Ok(MonoType::Bool);
            }
            // 不同名和类型（如 Maybe vs Color）：身份不同，不可比
            return Err({
                let names = crate::frontend::core::types::mono::render_type_names(&[
                    &self.solver.resolve_type(left_ty),
                    &self.solver.resolve_type(right_ty),
                ]);
                ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
                    .at(span)
                    .build()
            });
        }

        if l_record.is_none() && r_record.is_none() {
            // 「两侧同型」纪律（issue #549，2026-11-20 用户裁决甲案）：与
            // infer_binary 排序比较臂（Lt/Le/Gt/Ge）同款——两侧 unify 失败即报
            // E1002，不再吞错误放行异型比较。此前 `let _ = unify(...)` 恒放行，
            // `1 == "a"` / `1 == 2.5` / `[1] == ["x"]` 编译期全绿、运行期才落
            // E6007（#500 查证实测）；容器异型族（`(1,2) == [1,2]` 等）运行
            // 成功打印 false——D59 D 类（改变原先成功程序的可观察行为），经
            // 用户裁决全量对齐。判定走 `decide`（与排序比较臂同一入口）：失败
            // 且 ground 时仍给 RFC-027 判等一次机会；操作数取读视图（RFC-009
            // 比较读穿透），诊断文面与排序比较臂同族同文（resolve 后的两侧
            // 原始形态，E1002）。
            if let Err(failure) = decide(
                self.solver,
                &l,
                &r,
                Some(span),
                self.type_defs,
                self.dep_env,
            ) {
                return Err(failure.or_site({
                    let names = crate::frontend::core::types::mono::render_type_names(&[
                        &self.solver.resolve_type(left_ty),
                        &self.solver.resolve_type(right_ty),
                    ]);
                    ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
                        .at(span)
                        .build()
                }));
            }
            return Ok(MonoType::Bool);
        }

        // 显式 Equal 实例化优先（登记表查询，名义结构匹配；
        // native 条目只含基础类型，Struct 查询命中的必为用户条目）
        if let Some(entry) = ops::query_exact_template(
            self.interface_impl_registry,
            self.generic_type_defs,
            self.solver,
            ops::EQUAL_INTERFACE,
            &[l.clone(), r.clone()],
        ) {
            let type_name = entry.impl_type.clone();
            let method = entry
                .methods
                .first()
                .cloned()
                .unwrap_or_else(|| "equal".to_string());
            let dispatch_name = super::operator_dispatch_name(
                self.scope,
                self.import_face,
                receiver,
                &type_name,
                &method,
            );
            self.operator_dispatches.push(ops::OperatorDispatch {
                span,
                type_name,
                method,
                dispatch_name,
                negate,
                // `equal` 的返回位是 Bool；`!=` 取反后仍是 Bool。
                result_type: Some(MonoType::Bool),
            });
            return Ok(MonoType::Bool);
        }

        // 同名记录 → 结构推导（递归字段，&mut 拒绝）
        if let (Some(ls), Some(rs)) = (&l_record, &r_record) {
            if ls.identity == rs.identity {
                match self.struct_comparable(&MonoType::Struct(ls.clone()), 0) {
                    Ok(()) => return Ok(MonoType::Bool),
                    Err(field_desc) => {
                        return Err(ErrorCodeDefinition::type_does_not_implement_interface(
                            &format!("{}（字段 {} 不可比较）", ls.identity, field_desc),
                            ops::EQUAL_INTERFACE,
                        )
                        .at(span)
                        .build());
                    }
                }
            }
        }

        // 异型 / 单侧记录 / 字段不可比
        let name = l_record
            .as_ref()
            .or(r_record.as_ref())
            .map(|s| s.identity.clone())
            .unwrap_or_else(|| {
                Nominal::flat(AsRef::<str>::as_ref(&("Struct")))
                    .expect("type name must be bare and non-empty")
            });
        // 显示口径（D64 补条款）：name 与 l/r 同属一条诊断的类型集合——name 是
        // 记录名（l 或 r 的名义头），用 TypeRef 视图参与同一冲突判定，显示等价。
        let name_ty = MonoType::TypeRef(name);
        let names = crate::frontend::core::types::mono::render_type_names(&[&name_ty, &l, &r]);
        Err(ErrorCodeDefinition::type_does_not_implement_interface(
            &format!("{}（{} 与 {}）", names[0], names[1], names[2]),
            ops::EQUAL_INTERFACE,
        )
        .at(span)
        .build())
    }
    /// RFC-010: 和类型名义名——`Generic`/`Struct`/`TypeRef` 三形态统一判定入口。
    ///
    /// 和类型的相等判定不得依赖 `as_user_record`（它只认 Struct/TypeRef，
    /// 会把 Generic 形态的构造器产物漏掉），故单立此查询。判定口径与
    /// `check_match_expr` / `match_scrutinee_sum_type` 同源（三形态 + 类型镜像）。
    fn as_sum_type_name(
        &self,
        ty: &MonoType,
    ) -> Option<String> {
        match ty {
            MonoType::Generic { name, .. } if self.sum_variants(name).is_some() => {
                Some(name.clone().bare().to_string())
            }
            MonoType::Struct(s) if self.sum_variants(&s.identity).is_some() => {
                Some(s.identity.clone().bare().to_string())
            }
            MonoType::TypeRef(n) => {
                if self.sum_variants(n).is_some() {
                    Some(n.clone().bare().to_string())
                } else {
                    // 注解形态经类型镜像复核（与 match 的和类型判定同款）
                    match self.type_def(n).map(|p| &p.body) {
                        Some(MonoType::Struct(st)) if self.sum_variants(&st.identity).is_some() => {
                            Some(st.identity.bare().to_string())
                        }
                        _ => None,
                    }
                }
            }
            _ => None,
        }
    }
    /// RFC-011b: 解析为用户记录类型（Struct 或 type_defs 可解析的 TypeRef）
    fn as_user_record(
        &self,
        ty: &MonoType,
    ) -> Option<crate::frontend::core::types::StructType> {
        match ty {
            MonoType::Struct(s) => Some(s.clone()),
            MonoType::TypeRef(name) => match self.type_def(name).map(|p| &p.body) {
                Some(MonoType::Struct(s)) => Some(s.clone()),
                _ => None,
            },
            _ => None,
        }
    }
    /// RFC-011b Equal 结构推导：类型是否可比（基础类型、String、可比记录/
    /// 元组/列表；`&mut` 线性令牌读一次即消耗，不可比）。返回 Err(首个不可比
    /// 字段的描述)。
    fn struct_comparable(
        &self,
        ty: &MonoType,
        depth: usize,
    ) -> Result<(), String> {
        if depth > 16 {
            return Err("类型嵌套过深（疑似循环引用）".to_string());
        }
        // &mut 线性令牌：读一次即消耗，无法同时取出两个值来比——
        // 必须在 read_view 穿透之前判定（穿透会把 &mut T 剥成 T）
        if let MonoType::Ref {
            mutable: true,
            inner,
        } = ty
        {
            return Err(format!("&mut {}", inner));
        }
        let ty = read_view(ty);
        match &ty {
            MonoType::Int(_)
            | MonoType::Float(_)
            | MonoType::Bool
            | MonoType::Char
            | MonoType::Void
            | MonoType::Never => Ok(()),
            MonoType::Struct(s) => {
                for field_info in s.instantiated_fields() {
                    self.struct_comparable(&field_info.ty, depth + 1)
                        .map_err(|d| format!("{}: {}", field_info.name, d))?;
                }
                Ok(())
            }
            MonoType::Generic { name, args } if name == "String" || name == "Bytes" => {
                let _ = args;
                Ok(())
            }
            MonoType::Generic { name, args } if name == "Range" => args
                .iter()
                .try_for_each(|a| self.struct_comparable(a, depth + 1)),
            MonoType::Generic { name, args }
                if name == "List" || name == "Array" || name == "Vec" || name == "Tuple" =>
            {
                args.iter()
                    .try_for_each(|a| self.struct_comparable(a, depth + 1))
                    .map_err(|d| format!("{}<{}>", name, d))
            }
            MonoType::TypeRef(name) => {
                // 内建名（字段经 from_builtin_name 已物化；此处兜底别名形态）
                if crate::frontend::core::types::MonoType::from_builtin_name(name.bare()).is_some()
                {
                    return Ok(());
                }
                match self.type_def(name).map(|p| &p.body) {
                    Some(resolved) => self.struct_comparable(resolved, depth + 1),
                    _ => Err(name.clone().bare().to_string()),
                }
            }
            other => Err(other.to_string()),
        }
    }
    /// 推断一元操作符表达式类型
    pub fn infer_unary(
        &mut self,
        op: &UnOp,
        expr: &MonoType,
    ) -> Result<MonoType> {
        match op {
            UnOp::Neg => Ok(expr.clone()),
            UnOp::Pos => Ok(expr.clone()),
            UnOp::Not => {
                if *expr == MonoType::Bool {
                    Ok(MonoType::Bool)
                } else {
                    Err(
                        ErrorCodeDefinition::logical_not_type_mismatch(&format!("{}", expr))
                            .build(),
                    )
                }
            }
            UnOp::Deref => {
                if let MonoType::TypeRef(inner) = expr {
                    let inner_type = inner.bare().trim_start_matches('*').to_string();
                    Ok(MonoType::TypeRef(
                        Nominal::flat(AsRef::<str>::as_ref(&(inner_type)))
                            .expect("type name must be bare and non-empty"),
                    ))
                } else {
                    Err(ErrorCodeDefinition::invalid_deref(&format!("{}", expr)).build())
                }
            }
        }
    }
}

/// E1002 的 expected 参数——Add/Sub/Mul/Div 白名单接受集的描述文（issue #509
/// 残留③）。
///
/// 两个遍历器（`ExpressionInferrer::infer_binary` 与 `StatementChecker` 的
/// 二元运算臂）报告的是**同一个接受集**，文面必须同源——各自硬编一份即
/// 「同一行为 ≥2 处复制」（禁令三 A，#509 前正是两份拷贝且带后缀漂移）。
/// `StatementChecker` 臂用基文；`ExpressionInferrer` 臂保持既有文面、拼接
/// 「或实现对应算术接口」后缀（本常量只收公共部分，两处输出逐字节不变）。
pub(in crate::frontend::core::sema::inference) const E1002_ARITH_EXPECTED: &str =
    "Int/Float/String/List（两侧同型）";
