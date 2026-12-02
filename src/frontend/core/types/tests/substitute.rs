//! 类型替换测试 — 补充内联测试未覆盖的容器类型替换路径
//!
//! Substitution: bind, insert, get, contains_var, merge, len, is_empty, bound_vars
//! Substituter: substitute 经过所有容器类型 (Struct, Tuple, Dict, Set, Enum, Range, Arc, Weak, Union, Intersection, AssocType, Fn, Option, Result)

use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::mono::{Shape, StructBody};
use crate::frontend::core::types::substitute::contains_type_vars;
use crate::frontend::core::types::{MonoType, Substituter, Substitution, TypeVar};
use std::collections::HashMap;
use std::sync::Arc;

// ─────────────────────────────────────────────────────────────────────────────
// 借用位的「含类型变量」判据（WBS 6.8.3 病灶 M2 的**承重判据**，单元级）
// ─────────────────────────────────────────────────────────────────────────────
//
// 与 `TypeConstraintSolver::contains_var` 同族：缺 `Ref` 臂时「含类型变量」对借用位
// 恒为假，凡依赖它做判断的地方（occurs check 一类）在借用位整段失灵。端到端用例
// 区分不了这一臂（验证轮实测：去掉 Ref 臂后 2950 条全过），故判据落在函数本身。

#[test]
fn test_contains_type_vars_sees_through_borrow() {
    // Arrange — `&T`（借用包着一个类型变量），以及不含量变量的借用对照
    let tv = MonoType::TypeVar(TypeVar::new(7));
    let borrow_tv = MonoType::Ref {
        mutable: false,
        inner: Box::new(tv),
    };
    let borrow_int = MonoType::Ref {
        mutable: false,
        inner: Box::new(MonoType::Int(64)),
    };

    // Act & Assert ①：`&T` 含类型变量——穿透借用位（删掉 Ref 臂即红）
    assert!(
        contains_type_vars(&borrow_tv),
        "contains_type_vars(&T) 必须为真：Ref 臂缺失时借用位恒判「不含变量」"
    );

    // Assert ②：负对照——`&Int` 不含类型变量（不是「有借用就恒真」）
    assert!(
        !contains_type_vars(&borrow_int),
        "contains_type_vars(&Int) 必须为假：判据只穿借用、不虚构变量"
    );
}

#[test]
fn test_substitution_bind_insert_get() {
    let mut sub = Substitution::new();
    sub.bind(TypeVar::new(0), MonoType::Int(32));
    sub.insert(1, MonoType::make_string());
    assert_eq!(sub.get(&0), Some(&MonoType::Int(32)));
    assert_eq!(sub.get(&1), Some(&MonoType::make_string()));
    assert_eq!(sub.get(&99), None);
}

#[test]
fn test_substitution_contains_var() {
    let mut sub = Substitution::new();
    sub.insert(5, MonoType::Bool);
    assert!(sub.contains_var(&5));
    assert!(!sub.contains_var(&0));
}

#[test]
fn test_substitution_bound_vars_len_is_empty() {
    let mut sub = Substitution::new();
    assert!(sub.is_empty());
    assert_eq!(sub.len(), 0);
    sub.insert(0, MonoType::Bool);
    sub.insert(2, MonoType::Int(32));
    assert!(!sub.is_empty());
    assert_eq!(sub.len(), 2);
    let vars = sub.bound_vars();
    assert!(vars.contains(&0));
    assert!(vars.contains(&2));
}

#[test]
fn test_substituter_substitute_var() {
    let subber = Substituter::new();
    let tv = TypeVar::new(0);
    let result = subber.substitute_var(&MonoType::TypeVar(tv), &tv, &MonoType::Int(32));
    assert_eq!(result, MonoType::Int(32));
    // Non-matching var stays as-is
    let result2 = subber.substitute_var(&MonoType::TypeVar(tv), &TypeVar::new(1), &MonoType::Bool);
    assert_eq!(result2, MonoType::TypeVar(tv));
}

#[test]
fn test_substitute_no_match_returns_original() {
    let subber = Substituter::new();
    let sub = Substitution::new();
    let ty = MonoType::Int(32);
    // No variables in the type → returns clone
    assert_eq!(subber.substitute(&ty, &sub), MonoType::Int(32));
}

#[test]
fn test_substitute_generic_params_too_few() {
    let subber = Substituter::new();
    let tv = TypeVar::new(5);
    let ty = MonoType::TypeVar(tv);
    // args is empty, index 5 > length → lookup returns None → original returned
    let result = subber.substitute_generic_params(&ty, &[]);
    assert_eq!(result, MonoType::TypeVar(tv));
}

#[test]
fn test_substitute_with_map_no_match() {
    let subber = Substituter::new();
    let map = HashMap::new();
    let ty = MonoType::Int(32);
    let result = subber.substitute_with_map(&ty, &map);
    assert_eq!(
        result,
        MonoType::Int(32),
        "no substitution should return original"
    );
}

#[test]
fn test_substitute_generic_params_matching() {
    let subber = Substituter::new();
    let ty = MonoType::make_tuple(vec![
        MonoType::TypeVar(TypeVar::new(0)),
        MonoType::TypeVar(TypeVar::new(1)),
    ]);
    let args = vec![MonoType::Int(32), MonoType::make_string()];
    let result = subber.substitute_generic_params(&ty, &args);
    assert_eq!(
        result,
        MonoType::make_tuple(vec![MonoType::Int(32), MonoType::make_string()])
    );
}

// ─────────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────────
// 类型身份解析（RFC-039 D64：平路径 → (module, 定义名)）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_resolve_nominal_identities_promotes_flat_names_through_resolver() {
    // Arrange — 注解形态的平路径名义引用；解析器给出 std.result.Result
    let ty = MonoType::Fn {
        params: vec![MonoType::TypeRef(
            Nominal::flat("Result").expect("flat name"),
        )],
        return_type: Box::new(MonoType::TypeRef(Nominal::flat("T").expect("flat name"))),
    };
    let identity = Nominal::item("std.result", "Result").expect("identity");

    // Act
    let resolved =
        crate::frontend::core::types::substitute::resolve_nominal_identities(&ty, &|written| {
            (written == "Result").then(|| identity.clone())
        });

    // Assert — 命中名升格为身份，未命中名保持平路径（类型参数不是身份）
    assert!(
        matches!(&resolved, MonoType::Fn { params, .. }
            if params[0] == MonoType::TypeRef(identity)),
        "resolver hit must carry module-qualified identity: {resolved:?}"
    );
    assert!(
        matches!(&resolved, MonoType::Fn { return_type, .. }
            if **return_type == MonoType::TypeRef(Nominal::flat("T").expect("flat name"))),
        "type parameters must stay flat: {resolved:?}"
    );
}

#[test]
fn test_resolve_nominal_identities_keeps_existing_identity() {
    // Arrange — 已经带模块的身份；解析器对同名给出另一个模块（诱导覆盖）
    let existing = Nominal::item("a", "Result").expect("identity");
    let ty = MonoType::TypeRef(existing.clone());

    // Act
    let resolved =
        crate::frontend::core::types::substitute::resolve_nominal_identities(&ty, &|_| {
            Nominal::item("std.result", "Result")
        });

    // Assert — 幂等：既有身份不得被解析器改写（否则 a.Result 在 std 可见面被猜成 std.result）
    assert_eq!(
        resolved,
        MonoType::TypeRef(existing),
        "identity must be idempotent under the resolver"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// rewrite_struct_fields：定义体路径的现状契约（WBS 4.9.11 字段重写收敛）
// ─────────────────────────────────────────────────────────────────────────────
//
// `rewrite_struct_fields` 在表示层改造之前**不是**「只被实例调用」：注册表 / 作用域里的
// 定义体会经 6 条路径进入（call/method.rs:48、call/method.rs:58-59、
// dispatch.rs:548-549、existential.rs:96-97、call/mod.rs:1860-1862、
// environment.rs:869）。本用例钉住**今天的契约**：定义体形态进来时 f 逐字段作用、
// name/methods/interfaces 原样；表示层那一笔先把这 6 条路径改走 body+args 装配，再同笔
// 把该臂改成 no-op + 断言——届时本用例改为「定义体不得进入」的负向判据，是显式的、
// 同笔的测试改写，而不是运行期误炸。

#[test]
fn test_rewrite_struct_fields_rewrites_definition_body_shape() {
    // Arrange — 定义体形态：flat 名 + 字段是未替换的 TypeRef（注册表里登记的就是这样）
    let def_body = crate::frontend::core::types::StructType::new(
        Nominal::flat("P").expect("合法裸名"),
        Vec::new(),
        Arc::new(StructBody::new(
            Vec::new(),
            vec![crate::frontend::core::types::mono::StructFieldInfo {
                name: "x".to_string(),
                ty: MonoType::TypeRef(Nominal::flat("Int").expect("合法裸名")),
                quantity: None,
                is_mut: false,
                has_default: false,
            }],
            HashMap::new(),
            vec![],
        )),
        Shape::Synthetic,
    );

    // Act — f 取内置名解析（与 `resolve_type_refs`/`expand_type` 的 TypeRef 臂同型）
    let out = crate::frontend::core::types::substitute::rewrite_struct_fields(
        &def_body,
        &mut |t| match t {
            MonoType::TypeRef(n) => {
                MonoType::from_builtin_name(n.bare()).unwrap_or_else(|| t.clone())
            }
            other => other.clone(),
        },
    );

    // Assert ①：字段被 f 改写（定义体今天确实被重写，不是 no-op）
    assert_eq!(
        out.instantiated_fields()[0].ty,
        MonoType::Int(64),
        "定义体形态的字段必须被 f 改写：表示层改造之前这是现状契约，改成 no-op 即行为变更"
    );
    // Assert ②：name/methods/interfaces 原样（与旧手写臂同口径）
    assert_eq!(
        out.identity, def_body.identity,
        "rewrite_struct_fields 不得改写 name：身份位由 resolve_nominal_identities 单独负责"
    );
    assert_eq!(
        out.interfaces(),
        def_body.interfaces(),
        "rewrite_struct_fields 不得改写 interfaces：接口实现名是名义名位"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// rewrite_struct_fields：shape / params / args 必须原样保留（S2b 的形参不被清空）
// ─────────────────────────────────────────────────────────────────────────────
//
// 字段重写只关心「字段类型里的出现」；形参表属于定义体、实参属于这一次出现。
// 若重建 body 时把 params 置空，S2b 的声明装配完成后，任何流经本函数的定义体都会
// 静默丢掉形参，`apply_params` 随即退化成恒等臂。

#[test]
fn test_rewrite_struct_fields_preserves_shape_params_args() {
    use crate::frontend::core::types::mono::{ParamSlot, Shape};

    // Arrange — 形参表非空、args 非空、shape = Nominal 的实例
    let body = crate::frontend::core::types::mono::StructBody::new(
        vec![ParamSlot::Type("T".to_string())],
        vec![crate::frontend::core::types::mono::StructFieldInfo {
            name: "x".to_string(),
            ty: MonoType::TypeRef(Nominal::flat("T").expect("合法裸名")),
            quantity: None,
            is_mut: false,
            has_default: false,
        }],
        HashMap::new(),
        vec![],
    );
    let inst = crate::frontend::core::types::StructType::new(
        Nominal::flat("P").expect("合法裸名"),
        vec![MonoType::Int(64)],
        std::sync::Arc::new(body),
        Shape::Nominal,
    );

    // Act — f 把 `T` 换成 `Int(64)`（与 expand_type 的 TypeRef 臂同型）
    let out =
        crate::frontend::core::types::substitute::rewrite_struct_fields(&inst, &mut |t| match t {
            MonoType::TypeRef(n) if n.bare() == "T" => MonoType::Int(64),
            other => other.clone(),
        });

    // Assert ①：已实例化（Nominal + 非空 args）只重写 args，定义体共享不动
    assert_eq!(
        out.args,
        vec![MonoType::Int(64)],
        "Nominal 实例臂只重写 args：定义体是共享的，不得逐字段重建"
    );
    assert!(
        std::sync::Arc::ptr_eq(&out.body, &inst.body),
        "Nominal 实例臂必须复用同一份定义体（Arc::ptr_eq），否则等于又抄一份字段表"
    );
    assert_eq!(
        out.shape,
        Shape::Nominal,
        "shape 必须原样保留，不得降级为 Synthetic"
    );

    // Assert ②：**定义体臂是 no-op**（S5）——字段不重写、params/shape/body 原样保留。
    // 前提是定义体字段在声明期已具体（否则 `rewrite_struct_fields` 的 debug 守卫会喊）。
    let decl = crate::frontend::core::types::StructType::new(
        Nominal::flat("P").expect("合法裸名"),
        Vec::new(),
        std::sync::Arc::new(crate::frontend::core::types::mono::StructBody::new(
            vec![ParamSlot::Type("T".to_string())],
            vec![crate::frontend::core::types::mono::StructFieldInfo {
                name: "x".to_string(),
                ty: MonoType::Int(64),
                quantity: None,
                is_mut: false,
                has_default: false,
            }],
            HashMap::new(),
            vec![],
        )),
        Shape::Nominal,
    );
    // f 在定义体字段上是恒等的（这正是 no-op 的前提；否则 debug 守卫会喊）。
    let out2 =
        crate::frontend::core::types::substitute::rewrite_struct_fields(&decl, &mut |t| match t {
            MonoType::TypeRef(n) if n.bare() == "T" => MonoType::Int(32),
            other => other.clone(),
        });
    assert_eq!(
        out2.body.params.len(),
        1,
        "定义体臂不得丢形参：params 丢了，apply_params 会静默退化成恒等"
    );
    assert_eq!(out2.shape, Shape::Nominal, "定义体臂保留 shape");
    assert_eq!(
        out2.instantiated_fields()[0].ty,
        MonoType::Int(64),
        "定义体臂是 no-op：字段不得被 f 改写（否则每次 expand 都会重造一份字段表）"
    );
    assert!(
        std::sync::Arc::ptr_eq(&out2.body, &decl.body),
        "定义体臂必须复用同一份 body（Arc::ptr_eq）"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// instantiate_struct：实例的 fields() 必须看到**已代入**的字段
// ─────────────────────────────────────────────────────────────────────────────
//
// `fields()` 是 S2a 的临时读口，没有 args 可算；因此实例必须自带代入后的 body。
// 若实例仍挂模板定义体，读者会看到 `TypeRef("T")` 这种模板字段——那正是 4.9.11 要消灭的
// 「每处出现带一份字段表」以外的另一种错：看到的是**别人的**字段表。

#[test]
fn test_instantiate_struct_exposes_substituted_fields() {
    use crate::frontend::core::types::mono::{
        instantiate_struct, ParamSlot, Shape, StructBody, StructType,
    };

    // Arrange — 模板：`Pair: (T: Type) -> Type = { x: T, y: Int }`
    let tmpl_body = StructBody::new(
        vec![ParamSlot::Type("T".to_string())],
        vec![
            crate::frontend::core::types::mono::StructFieldInfo {
                name: "x".to_string(),
                ty: MonoType::TypeRef(Nominal::flat("T").expect("合法裸名")),
                quantity: None,
                is_mut: false,
                has_default: false,
            },
            crate::frontend::core::types::mono::StructFieldInfo {
                name: "y".to_string(),
                ty: MonoType::Int(64),
                quantity: None,
                is_mut: false,
                has_default: false,
            },
        ],
        HashMap::new(),
        vec![],
    );
    let tmpl = StructType::new(
        Nominal::flat("Pair").expect("合法裸名"),
        Vec::new(),
        std::sync::Arc::new(tmpl_body),
        Shape::Nominal,
    );

    // Act — `Pair(String)`
    let inst = instantiate_struct(&tmpl, &[MonoType::make_string()]);

    // Assert ①：`fields()` 读到的是**代入后**的字段，不是模板字段
    assert_eq!(
        inst.instantiated_fields()[0].ty,
        MonoType::make_string(),
        "实例的 fields() 必须看到代入后的字段：挂模板定义体会让读者看到 TypeRef(\"T\")"
    );
    assert_eq!(
        inst.instantiated_fields()[1].ty,
        MonoType::Int(64),
        "与形参无关的字段原样保留"
    );
    // Assert ②：args 记在出现处，实例 body 的形参表已清空（代入已完成）
    assert_eq!(
        inst.args,
        vec![MonoType::make_string()],
        "实参必须记在实例上"
    );
    // Assert ③：实例与模板**共享同一个定义体**——这是 4.9.11 的核心（字段表只有一份）；
    // 形参表当然还在模板体里，代入是读取时算的，不是改写 body。
    assert!(
        std::sync::Arc::ptr_eq(&inst.body, &tmpl.body),
        "实例必须共享模板定义体（Arc::ptr_eq）：另造一份 body 等于又抄一张字段表"
    );
    assert_eq!(
        inst.body.params.len(),
        1,
        "共享体里形参表仍在：代入由 apply_params 在读取时完成"
    );
    assert_eq!(inst.shape, Shape::Nominal, "shape 原样保留");
}

// ─────────────────────────────────────────────────────────────────────────────
// 实例字段随 args 走：body 共享、args 变，字段必须跟着变（TypeVar 解析后的口径）
// ─────────────────────────────────────────────────────────────────────────────
//
// 这是「共享模板 body + instantiated_fields()」的核心不变量：字段表不在实例上落副本，
// 所以类型变量被推断解出（args 从 TypeVar 换成具体类型）之后，读到的字段自动跟随；
// 反之若实例自带一份 body，解出的实参就再也进不到字段里。

#[test]
fn test_instance_fields_follow_resolved_type_var() {
    use crate::frontend::core::types::mono::{ParamSlot, Shape, StructBody, StructType};

    // Arrange — 模板 `Pair: (T: Type) -> Type = { x: T }`
    let body = StructBody::new(
        vec![ParamSlot::Type("T".to_string())],
        vec![crate::frontend::core::types::mono::StructFieldInfo {
            name: "x".to_string(),
            ty: MonoType::TypeRef(Nominal::flat("T").expect("合法裸名")),
            quantity: None,
            is_mut: false,
            has_default: false,
        }],
        HashMap::new(),
        vec![],
    );
    let tmpl = StructType::new(
        Nominal::flat("Pair").expect("合法裸名"),
        Vec::new(),
        std::sync::Arc::new(body),
        Shape::Nominal,
    );

    // Act ①：先用类型变量实例化（推断尚未解出）
    let tv = MonoType::TypeVar(TypeVar::new(7));
    let pending =
        crate::frontend::core::types::mono::instantiate_struct(&tmpl, std::slice::from_ref(&tv));

    // Assert ①：字段读到的是 `T := TypeVar(7)`
    assert_eq!(
        pending.instantiated_fields()[0].ty,
        tv,
        "未解出的类型变量也要代入：字段跟随 args，而不是模板里的 TypeRef(\"T\")"
    );

    // Act ②：推断解出 `T := Int(64)`——只换 args，body 仍是同一份
    let resolved =
        crate::frontend::core::types::mono::instantiate_struct(&tmpl, &[MonoType::Int(64)]);

    // Assert ②：字段跟着解出的实参走
    assert_eq!(
        resolved.instantiated_fields()[0].ty,
        MonoType::Int(64),
        "args 解出后字段必须跟随：实例自带 body 就做不到这一点"
    );
    assert!(
        std::sync::Arc::ptr_eq(&resolved.body, &tmpl.body),
        "解析前后共享的是同一个模板体（Arc::ptr_eq）"
    );
    // Assert ③：先前那个未解出的实例不受影响（读时算，各自独立）
    assert!(
        matches!(pending.instantiated_fields()[0].ty, MonoType::TypeVar(_)),
        "两个实例共享 body 但 args 不同，字段读数必须各自独立"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 共享 body 不被就地改写：装配期写点要分叉（Arc::make_mut）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_shared_body_is_not_mutated_in_place() {
    use crate::frontend::core::types::mono::{ParamSlot, Shape, StructBody, StructType};

    // Arrange — 一个零参模板，实例与之共享 body
    let tmpl = StructType::new(
        Nominal::flat("Plain").expect("合法裸名"),
        Vec::new(),
        std::sync::Arc::new(StructBody::new(
            vec![ParamSlot::Type("T".to_string())],
            Vec::new(),
            HashMap::new(),
            Vec::new(),
        )),
        Shape::Nominal,
    );
    let mut inst =
        crate::frontend::core::types::mono::instantiate_struct(&tmpl, &[MonoType::Int(64)]);

    // Act — 通过可变访问器往接口表里塞一个名字（装配期写点的形态）
    inst.interfaces_mut()
        .push(Nominal::flat("Clone").expect("合法裸名"));

    // Assert — 模板体未被污染（Arc::make_mut 分叉），实例自己的可见
    assert!(
        tmpl.interfaces().is_empty(),
        "共享体的可变访问必须分叉：就地改写会把模板的接口表一起改掉"
    );
    assert_eq!(inst.interfaces().len(), 1, "分叉后实例自己的接口表可见");
}

// ─────────────────────────────────────────────────────────────────────────────
// 生产实例化路径共享 `def.poly.body`（S4 装配单例的钉子）
// ─────────────────────────────────────────────────────────────────────────────
//
// 声明期把形参表装进**一份** body，generic_def 与 types/vars 共用它；实例化走
// `instantiate_struct`（`Arc::clone`）⇒ 实例、def、登记槽三者同一份定义体。
// 这条用例直接调 `instantiate_generic_type`（生产入口），断言 `Arc::ptr_eq`。

#[test]
fn test_instantiate_generic_type_shares_def_body() {
    use crate::frontend::core::sema::environment::{GenericTypeDef, TypeEnvironment};
    use crate::frontend::core::types::mono::{
        ParamSlot, Shape, StructBody, StructFieldInfo, StructType,
    };
    use crate::frontend::core::types::PolyType;

    // Arrange — 声明期装配：`Pair: (T: Type) -> Type = { x: T }`，body 带形参表
    let body = std::sync::Arc::new(StructBody::new(
        vec![ParamSlot::Type("T".to_string())],
        vec![StructFieldInfo {
            name: "x".to_string(),
            ty: MonoType::TypeRef(Nominal::flat("T").expect("合法裸名")),
            quantity: None,
            is_mut: false,
            has_default: false,
        }],
        HashMap::new(),
        vec![],
    ));
    let decl = StructType::new(
        Nominal::flat("Pair").expect("合法裸名"),
        Vec::new(),
        std::sync::Arc::clone(&body),
        Shape::Nominal,
    );
    let def = GenericTypeDef {
        poly: PolyType {
            type_binders: vec![crate::frontend::core::types::TypeVar::new(0)],
            const_binders: Vec::new(),
            body: MonoType::Struct(decl.clone()),
        },
        type_param_names: vec!["T".to_string()],
    };

    // Act — 走生产实例化入口
    let inst = TypeEnvironment::instantiate_generic_type(&def, &[MonoType::Int(64)])
        .expect("Pair(Int) 必须能实例化");

    // Assert — 实例与 def 共用同一份定义体；字段按 args 现算
    match &inst.ty {
        MonoType::Struct(s) => {
            assert!(
                std::sync::Arc::ptr_eq(&s.body, &body),
                "实例必须共享 def.poly.body 那一份定义体（S4 装配单例）：另造一份等于每调用一张字段表"
            );
            assert_eq!(s.args, vec![MonoType::Int(64)], "实参记在出现处");
            assert_eq!(
                s.instantiated_fields()[0].ty,
                MonoType::Int(64),
                "字段按 args 现算"
            );
        }
        other => panic!("Pair(Int) 应实例化成 Struct，实际是 {other:?}"),
    }
}
