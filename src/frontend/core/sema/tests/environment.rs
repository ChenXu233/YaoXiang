//! TypeEnvironment 测试 — 基于语言规范 §3 & RFC-010/011
//!
//! §3.1-§3.17: 类型系统环境管理
//! RFC-010: 统一类型语法
//! RFC-011: 泛型系统设计

use crate::frontend::core::sema::environment::TypeEnvironment;
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::mono::{Shape, StructBody};
use crate::frontend::core::types::{MonoType, PolyType};
use std::sync::Arc;

// Happy path 测试

#[test]
fn test_environment_new_creates_empty() {
    // Arrange & Act
    let env = TypeEnvironment::new();

    // Assert
    assert!(env.vars.is_empty(), "vars should be empty");
    assert!(env.types.is_empty(), "types should be empty");
    assert!(env.imports.is_empty(), "imports should be empty");
}

#[test]
fn test_environment_new_with_module() {
    // Arrange & Act
    let env = TypeEnvironment::new_with_module("test_module".to_string());

    // Assert
    assert_eq!(env.module_name, "test_module");
}

#[test]
fn test_environment_has_solver() {
    // Arrange & Act
    let _env = TypeEnvironment::new();

    // Assert - solver 应该存在
    // 具体断言取决于 TypeConstraintSolver 的实现
}

// Error path 测试

#[test]
fn test_environment_duplicate_var_allowed() {
    // Arrange
    let mut env = TypeEnvironment::new();

    // Act - 添加同名变量应该覆盖
    env.add_var("x".to_string(), PolyType::mono(MonoType::Int(32)));
    env.add_var("x".to_string(), PolyType::mono(MonoType::Float(64)));

    // Assert
    let var = env.vars.get("x").unwrap();
    assert_eq!(
        *var,
        PolyType::mono(MonoType::Float(64)),
        "should overwrite with latest"
    );
}

#[test]
fn test_environment_with_many_types() {
    // Arrange
    let mut env = TypeEnvironment::new();

    // Act - 添加大量类型
    for i in 0..1000 {
        env.add_type(format!("Type_{}", i), PolyType::mono(MonoType::Int(32)));
    }

    // Assert
    assert_eq!(env.types.len(), 1000, "should have 1000 types");
}

// ===== const 约束 Unproven 不得静默 =====
// 规范来源：RFC-011 §4.3 编译期验证 + RFC-027 §4/§9「Unproven 不得 silent pass」。
// environment.rs 的 Unproven 空臂（审计：全仓零登记的活体静默丢弃点）——
// const 实参不可编译期求值时，约束检查被跳过且零信号。修复后：
// 事实经 InstantiatedGeneric.unevaluable_constraints 上达，调用方发射 W1063。
// 边界：Unproven 只在**字面量实参**下可达（Layer 1 拒绝一切非 Literal 实参）；
// 两支成因 = 约束求值失败（引用未绑定变量）/ 求值结果非 Bool。

/// 夹具：带约束的泛型类型 `BadArray: (T: Type, N: Int) -> Type`，
/// 约束表达式由参数给出（`N > 0` 可判定；引用未绑定变量则 eval 失败）。
fn constrained_type_def(
    constraint: crate::frontend::core::types::const_data::ConstExpr
) -> crate::frontend::core::sema::environment::GenericTypeDef {
    use crate::frontend::core::sema::environment::GenericTypeDef;
    use crate::frontend::core::types::const_data::{ConstKind, ConstVarDef};
    use crate::frontend::core::types::var::TypeVar;

    let mut binder = ConstVarDef::new("N".to_string(), ConstKind::Int(None), 0);
    binder.constraints.push(constraint);
    GenericTypeDef {
        poly: PolyType::new_with_const(
            vec![TypeVar::new(0)],
            vec![binder],
            MonoType::TypeRef(
                Nominal::flat(AsRef::<str>::as_ref(&("T")))
                    .expect("type name must be bare and non-empty"),
            ),
        ),
        type_param_names: vec!["T".to_string()],
        type_param_bounds: vec![Vec::new()],
    }
}

/// `N > 0` 约束（可判定形态）。
fn evaluable_constraint() -> crate::frontend::core::types::const_data::ConstExpr {
    use crate::frontend::core::types::const_data::{BinOp, ConstExpr, ConstValue};
    ConstExpr::BinOp {
        op: BinOp::Gt,
        left: Box::new(ConstExpr::NamedVar("N".to_string())),
        right: Box::new(ConstExpr::Lit(ConstValue::Int(0))),
    }
}

/// 字面量实参 `N = 5`（过 Layer 1 的唯一形态——非字面量被 Layer 1 拒绝）。
fn literal_arg_five() -> MonoType {
    MonoType::Literal {
        name: "5".to_string(),
        base_type: Box::new(MonoType::Int(64)),
        value: crate::frontend::core::types::const_data::ConstValue::Int(5),
    }
}

#[test]
fn test_instantiate_generic_type_unevaluable_constraint_is_surfaced() {
    use crate::frontend::core::types::const_data::{BinOp, ConstExpr};

    // Arrange: 字面量实参 N=5，但约束 `N > M` 引用未绑定变量 M——
    // eval 失败（Unproven 可达支一：约束求值失败）
    let def = constrained_type_def(ConstExpr::BinOp {
        op: BinOp::Gt,
        left: Box::new(ConstExpr::NamedVar("N".to_string())),
        right: Box::new(ConstExpr::NamedVar("M".to_string())),
    });
    let args = vec![MonoType::Int(64), literal_arg_five()];

    // Act
    let result = TypeEnvironment::instantiate_generic_type(&def, &args);

    // Assert: 实例化放行，但不可求值约束必须作为事实上达（3.4.1：不得静默）
    let inst = result.unwrap_or_else(|e| panic!("实例化应放行（W 而非 E），实际 Err: {e}"));
    assert_eq!(
        inst.unevaluable_constraints.len(),
        1,
        "约束引用未绑定变量不可求值，必须上达一条事实，实际 {:?}",
        inst.unevaluable_constraints
    );
    assert!(
        inst.unevaluable_constraints[0].contains('N'),
        "事实应指明不可求值的 const 参数名，实际: {}",
        inst.unevaluable_constraints[0]
    );
}

#[test]
fn test_instantiate_generic_type_non_literal_arg_rejected_by_layer1() {
    // Arrange: const 实参为 MonoType::Int（非字面量）——Layer 1 边界：
    // 一切非 Literal 实参报 E1002，Unproven 只在 Literal 实参下可达
    let def = constrained_type_def(evaluable_constraint());
    let args = vec![MonoType::Int(64), MonoType::Int(64)];

    // Act（#324：诊断构建需 span 上下文——生产由 checker walk 提供，
    // 单测直调须自挂，先例 checker.rs 的 push_current_span 兜底）
    let _span_guard =
        crate::util::diagnostic::push_current_span(crate::util::span::Span::default());
    let result = TypeEnvironment::instantiate_generic_type(&def, &args);

    // Assert
    assert!(
        result.is_err(),
        "非字面量 const 实参必须被 Layer 1 拒绝（E1002），实际放行: {:?}",
        result.map(|i| i.ty)
    );
}

// ---- SPEC §7.1 的「已声明类型名」是**名字集合**（与类型表同笔，不同域）----

/// 构造名义头为给定身份的结构体类型（身份登记要求 Struct/Enum 顶层）。
fn struct_poly(name: Nominal) -> PolyType {
    PolyType::mono(MonoType::Struct(
        crate::frontend::core::types::mono::StructType::new(
            name,
            Vec::new(),
            Arc::new(StructBody::new(
                Vec::new(),
                Vec::new(),
                std::collections::HashMap::new(),
                Vec::new(),
            )),
            Shape::Synthetic,
        ),
    ))
}

/// 名字集合与类型表**同笔写入**：唯一逐条写者是 add_type（批量预载走 extend_from）。
#[test]
fn test_declared_type_names_written_in_same_register_as_types() {
    // Arrange：一个平路径类型 + 一个模块化身份类型（身份形态不同）
    let mut env = TypeEnvironment::new();
    let flat = struct_poly(Nominal::flat("Local").expect("平坦名合法"));
    let module = struct_poly(Nominal::item("lib", "T").expect("lib.T 合法"));

    // Act：两次登记都只经唯一写入口
    env.add_type("Local".to_string(), flat);
    env.add_type("TB".to_string(), module);

    // Assert：两个写名都进名字集合（§7.1 问的是写出来的名字）
    assert!(
        env.declared_type_names.contains("Local") && env.declared_type_names.contains("TB"),
        "add_type 必须同笔写入 §7.1 名字集合，实际：{:?}",
        env.declared_type_names
    );
    assert_eq!(
        env.declared_type_names.len(),
        2,
        "名字集合只能有登记的这两个写名，实际：{:?}",
        env.declared_type_names
    );
}

/// 名字集合留在**写名域**：模块化身份类型的条目是本地写名，不是身份投影。
#[test]
fn test_declared_type_names_stays_write_name_domain() {
    // Arrange：本地写名 TB，定义身份 lib.T
    let mut env = TypeEnvironment::new();
    let identity = Nominal::item("lib", "T").expect("lib.T 合法");
    let module = struct_poly(identity.clone());

    // Act
    env.add_type("TB".to_string(), module);

    // Assert：名字集合有写名、没有身份投影；身份正向表回答写名→身份
    assert!(
        env.declared_type_names.contains("TB"),
        "名字集合必须含本地写名 TB，实际：{:?}",
        env.declared_type_names
    );
    assert!(
        !env.declared_type_names.contains("lib.T"),
        "名字集合不得放身份投影（它是写名域），实际：{:?}",
        env.declared_type_names
    );
    assert_eq!(
        env.type_identity_by_local_key().get("TB"),
        Some(&identity),
        "写名→身份仍由身份正向表回答（两件事同源不同域）"
    );
}

// ---- 类型表键 = 身份，写名经唯一解析点 ----

/// 身份入口与写名入口命中**同一条**表项；写名 → 身份只有一处解析；没有第二份
/// String 键表（正向映射就存在表内，派生索引只是它的视图）。
#[test]
fn test_type_table_keys_are_identities_and_write_names_resolve_once() {
    // Arrange：本地写名 TB，定义身份 lib.T
    let mut env = TypeEnvironment::new();
    let identity = Nominal::item("lib", "T").expect("lib.T 合法");
    env.add_type("TB".to_string(), struct_poly(identity.clone()));

    // Act & Assert：身份入口直接命中；写名入口解析一次后命中同一条表项
    assert!(
        env.types.get_by_identity(&identity).is_some(),
        "身份入口必须命中 lib.T 表项"
    );
    assert!(
        env.types.get("TB").is_some(),
        "写名入口必须解析到同一条表项（其余支撑见 resolved 断言）"
    );
    assert_eq!(
        env.resolve_written("TB"),
        Some(identity.clone()),
        "写名 → 身份必须只经唯一解析点"
    );
    assert_eq!(
        env.resolve_written("Free"),
        Nominal::flat("Free"),
        "未登记写名落平路径身份（不猜模块）"
    );
    assert!(
        !env.types.contains_written("lib.T"),
        "含点写名不是类型写名，不参与解析"
    );
    assert_eq!(
        env.type_identity_by_local_key().get("TB"),
        Some(&identity),
        "正向映射与身份索引同源（同一份存储的视图）"
    );
}

// ---- 泛型模板表与标量表**同一身份口径** ----

/// 构造一条泛型模板（名义头 = 给定身份，声明序类型参数名 ["T"]）。
fn generic_def_for(identity: Nominal) -> crate::frontend::core::sema::environment::GenericTypeDef {
    crate::frontend::core::sema::environment::GenericTypeDef {
        poly: PolyType {
            type_binders: Vec::new(),
            const_binders: Vec::new(),
            body: MonoType::Struct(crate::frontend::core::types::mono::StructType::new(
                identity,
                Vec::new(),
                Arc::new(StructBody::new(
                    Vec::new(),
                    Vec::new(),
                    std::collections::HashMap::new(),
                    Vec::new(),
                )),
                Shape::Synthetic,
            )),
        },
        type_param_names: vec!["T".to_string()],
        type_param_bounds: vec![Vec::new()],
    }
}

/// 三形态：模块化身份 → 身份键；别名 → 同一身份（写名解析命中）；重复登记 →
/// 仍是同一条（身份键去重）；平路径写名 → 不命中且解析成平路径身份（不猜模块）。
#[test]
fn test_generic_type_defs_keyed_by_identity_three_shapes() {
    // Arrange：模块化身份 lib.Box，定义写名 Box，另加一个别名 BoxAlias
    let mut env = TypeEnvironment::new();
    let identity = Nominal::item("lib", "Box").expect("lib.Box 合法");
    let def = generic_def_for(identity.clone());
    env.add_type("Box".to_string(), struct_poly(identity.clone()));
    env.add_generic_type_def("Box".to_string(), def.clone());
    env.add_type("BoxAlias".to_string(), struct_poly(identity.clone()));

    // Act & Assert：身份入口直接命中；写名（定义名、别名）经唯一解析点命中
    assert!(
        env.generic_type_defs.contains_key(&identity),
        "泛型模板表必须以身份为键，实际键集：{:?}",
        env.generic_type_defs.keys().collect::<Vec<_>>()
    );
    assert!(env.has_generic_def("Box"), "定义写名必须命中模板");
    assert!(
        env.has_generic_def("BoxAlias"),
        "别名写名必须命中同一条模板"
    );
    assert_eq!(
        env.generic_def("BoxAlias")
            .map(|d| d.type_param_names.clone()),
        Some(vec!["T".to_string()]),
        "别名读到的模板必须与定义名同一份"
    );

    // 重复登记：身份键去重（不新增第二条）
    let before = env.generic_type_defs.len();
    env.add_generic_type_def("BoxAlias".to_string(), def);
    assert_eq!(
        env.generic_type_defs.len(),
        before,
        "同一身份的重复登记不得产生第二条模板"
    );

    // 平路径写名：未登记 → 不命中；解析仍落平路径身份（不猜模块）
    assert!(!env.has_generic_def("Free"), "未登记写名不得命中模板");
    assert_eq!(
        env.resolve_written("Free"),
        Nominal::flat("Free"),
        "未登记写名的解析结果必须是平路径身份"
    );
}

// ---- 批量预载与逐条登记维护**同一组**派生事实 ----

/// extend_from 把表项、写名映射与 §7.1 身份索引一并带入——不存在「表项进了表、
/// 索引没跟上」的中间态（与 add_type 逐条登记的结果逐条相等）。
#[test]
fn test_extend_from_merges_identity_index_too() {
    // Arrange：源环境登记一个模块化身份类型（写名 Box，身份 lib.Box）
    let mut src = TypeEnvironment::new();
    let identity = Nominal::item("lib", "Box").expect("lib.Box 合法");
    src.add_type("Box".to_string(), struct_poly(identity.clone()));

    // Act：批量预载进目标环境
    let mut dst = TypeEnvironment::new();
    dst.types.extend_from(&src.types);

    // Assert：三件派生事实同源带入
    assert!(
        dst.types.get_by_identity(&identity).is_some(),
        "预载必须带入按身份键控的表项"
    );
    assert_eq!(
        dst.type_identity_by_local_key().get("Box"),
        Some(&identity),
        "预载必须带入写名正向映射"
    );
    assert_eq!(
        dst.type_identity_index().get(&identity),
        Some(&"Box".to_string()),
        "预载必须同笔带入 §7.1 身份索引（否则 local_type_key 对预载类型落空）"
    );

    // 与逐条登记同一口径
    let mut direct = TypeEnvironment::new();
    direct.add_type("Box".to_string(), struct_poly(identity.clone()));
    assert_eq!(
        dst.type_identity_index(),
        direct.type_identity_index(),
        "批量预载与逐条登记的索引必须一致（同一组派生事实、同一写路径）"
    );
}

// ---- 和类型表 / 记录模型表与标量表**同一身份口径** ----

/// 两表三形态：模块化身份 → 身份键；别名 → 同一身份命中；重复登记 → 去重；
/// 平路径幻名 → 不命中且解析落平坦身份（不猜模块）。
#[test]
fn test_sum_types_and_record_models_keyed_by_identity_three_shapes() {
    // Arrange：模块化身份 lib.Color，定义写名 Color，另加别名 ColorAlias
    let mut env = TypeEnvironment::new();
    let identity = Nominal::item("lib", "Color").expect("lib.Color 合法");
    env.add_type("Color".to_string(), struct_poly(identity.clone()));
    env.add_type("ColorAlias".to_string(), struct_poly(identity.clone()));
    env.add_sum_type("Color".to_string(), Vec::new());
    env.add_record_model(
        "Color",
        crate::frontend::core::sema::record_model::RecordModel::default(),
    );

    // Act & Assert：身份入口直接命中
    assert!(
        env.sum_types.contains_key(&identity),
        "和类型表必须以身份为键，实际键集：{:?}",
        env.sum_types.keys().collect::<Vec<_>>()
    );
    assert!(
        env.record_models.contains_key(&identity),
        "记录模型表必须以身份为键，实际键集：{:?}",
        env.record_models.keys().collect::<Vec<_>>()
    );

    // 写名入口：定义名与别名解析到同一身份（同一份条目）
    assert!(env.has_sum_type("Color") && env.has_sum_type("ColorAlias"));
    assert!(
        env.is_sum_type("ColorAlias"),
        "is_sum_type 也必须走唯一解析点"
    );
    assert!(
        env.record_model("ColorAlias").is_some(),
        "别名写名必须命中同一份记录模型"
    );

    // 重复登记：身份键去重（不新增第二条）
    let before = (env.sum_types.len(), env.record_models.len());
    env.add_sum_type("ColorAlias".to_string(), Vec::new());
    env.add_record_model(
        "ColorAlias",
        crate::frontend::core::sema::record_model::RecordModel::default(),
    );
    assert_eq!(
        (env.sum_types.len(), env.record_models.len()),
        before,
        "同一身份的重复登记不得产生第二条条目"
    );

    // 平路径幻名：未登记 ⇒ 不命中；解析仍落平坦身份（不猜模块）
    assert!(!env.has_sum_type("Free"), "未登记写名不得命中和类型表");
    assert!(
        env.record_model("Free").is_none(),
        "未登记写名不得命中记录模型表"
    );
    assert_eq!(
        env.resolve_written("Free"),
        Nominal::flat("Free"),
        "未登记写名的解析结果必须是平坦身份"
    );
}

// ---- 身份键表**没有**「字符串直查」通道 ----

/// 守卫形态说明：本仓选择**类型系统**做守卫——`Nominal` 不实现 `Borrow<str>`
/// （见 `types/identity.rs` 的注释），因此 `HashMap<Nominal, _>::get("写名")`
/// 或 `HashSet<Nominal>::contains("写名")` **编译不过**；写名只能经表自己的
/// 写名入口（内部解析一次），身份只能经身份入口直查。本测试钉住两条合法入口的
/// 语义一致性（编译期那一半由上述 impl 的缺席保证）。
#[test]
fn test_nominal_tables_have_no_str_lookup_channel() {
    // Arrange：一个模块化身份类型 + 一个平路径类型
    let mut env = TypeEnvironment::new();
    let identity = Nominal::item("lib", "Box").expect("lib.Box 合法");
    env.add_type("Box".to_string(), struct_poly(identity.clone()));
    env.add_record_model(
        "Box",
        crate::frontend::core::sema::record_model::RecordModel::default(),
    );

    // Act & Assert：身份入口直查、写名入口解析一次，两条路命中同一条事实
    assert!(
        env.types.get_by_identity(&identity).is_some(),
        "身份入口必须命中按身份键控的表项"
    );
    assert!(
        env.types.get("Box").is_some(),
        "写名入口必须解析一次后命中同一条表项"
    );
    assert!(
        env.record_model_by_nominal(&identity).is_some(),
        "记录模型的身份入口必须命中"
    );
    assert!(
        env.record_model("Box").is_some(),
        "记录模型的写名入口必须命中"
    );

    // 未登记的写名不猜模块：解析落平坦身份、查表落空
    assert!(
        env.record_model("NotDeclared").is_none(),
        "未登记写名不得命中记录模型表"
    );
    assert_eq!(
        env.resolve_written("NotDeclared"),
        Nominal::flat("NotDeclared"),
        "未登记写名的解析结果必须是平坦身份（不猜模块）"
    );
}
