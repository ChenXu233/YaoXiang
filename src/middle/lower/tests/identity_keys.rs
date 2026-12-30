//! lower 类型表的**身份键**守卫（表键归一；类型身份）
//!
//! 判据（本笔已落地的部分）：`struct_definitions` 的**键就是类型身份**
//! （`Nominal`）——同一编译集里的同名类型（a.T / b.T）各占一条；写名只在**一处**
//! 变成键：转调点是自由函数 `written_identity`，**规则本体**是类型层的
//! `types::eval::written_table::resolve_written_in`（有正向条目 ⇒ 该身份；无条目 ⇒
//! `Nominal::flat(写名)`），查询点一律经 `nominal_for_written` 薄包装调用它。
//! 该规则的消费点因此可逐点数清：字段索引/构造器/模式名（query.rs、expr/call.rs、
//! expr/control.rs）、`get_expr_struct_identity` 的两个写名臂、构造期的和类型变体
//! 投影（mod.rs）——没有第二份「正向映射 else 平坦名」。身份不得从名字串反解
//! （02-frontend §类型身份）。
//!
//! 收口：lower 的 `sum_type_variants` 名字键兼容视图已删除，
//! 变体表只剩身份键一项；写名一律在边界经 `nominal_for_written`（唯一解析点）
//! 换成身份后再查，平坦名义不再回退名字键。
//!
//! 判据门（coding-rules 第七部分）：
//! - **条款**：类型身份；02-frontend §类型身份。
//! - **证明**：① 性质——表的键 = 类型身份，写名只在分析边界解析一次；② 为什么必须
//!   成立：键退回写名后同名不同类型共用一格（类型身份禁止的静默混同），别名写名还会在
//!   表里各占一条（同一事实两份）；③ 为什么这是最便宜的观察点：这两张表是 lower 侧
//!   唯一的类型定义面，键形状与写名边界在这里一次即可判定。
//!
//! 文件 ↔ 被测源：`src/middle/lower/mod.rs`（两张表 + `register_struct_definition` +
//! `nominal_for_written` / `sum_variants_for`）、`src/middle/lower/query.rs`
//! （字段索引与变体构造的写名臂）、`src/frontend/core/sema/checker.rs`
//! （`TypeCheckResult` 携带的正向身份映射 = 写名边界唯一输入源）。

use crate::ast::{self, StructField};
use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse_with_probe;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::core::sema::types::TypeCheckResult;
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::module::orchestrator;
use crate::frontend::module::registry::ModuleRegistry;
use crate::frontend::module::ModuleInfo;
use crate::middle::lower::AstToIrGenerator;
use crate::util::span::Span;

/// 单字段结构体的字段表（a.T 的 shapes）。
fn one_field() -> Vec<StructField> {
    vec![StructField::new(
        "v".to_string(),
        false,
        ast::Type::Name {
            name: "Float".to_string(),
            span: Span::dummy(),
        },
    )]
}

/// 两字段结构体的字段表（b.T 的 shapes：x 在前、y 在后）。
fn two_fields() -> Vec<StructField> {
    vec![
        StructField::new(
            "x".to_string(),
            false,
            ast::Type::Name {
                name: "Float".to_string(),
                span: Span::dummy(),
            },
        ),
        StructField::new(
            "y".to_string(),
            false,
            ast::Type::Name {
                name: "Float".to_string(),
                span: Span::dummy(),
            },
        ),
    ]
}

/// 和类型变体定义的最小夹具。
fn variant(name: &str) -> crate::frontend::core::sema::environment::SumVariantDef {
    crate::frontend::core::sema::environment::SumVariantDef {
        name: name.to_string(),
        params: Vec::new(),
    }
}

/// 生成器构造的统一入口（空注册表 + 给定类型检查结果）。
fn generator_with(result: &TypeCheckResult) -> AstToIrGenerator {
    AstToIrGenerator::new_with_type_result(
        result,
        ModuleRegistry::new(),
        Some("main".to_string()),
        TypeLevelNamespace::default(),
    )
}

/// 键即身份：同名结构体各占一条，字段序取各自定义。
#[test]
fn test_lower_struct_table_keys_same_named_definitions_by_identity() {
    // Arrange — 同一生成器登记两个同名类型（不同模块键，字段表不同）
    let type_result = TypeCheckResult::default();
    let a_t = Nominal::item("a", "T").expect("a.T");
    let b_t = Nominal::item("b", "T").expect("b.T");
    let mut generator = generator_with(&type_result);

    // Act — 两张定义同笔进表（写名都是 T，身份不同）
    generator.register_struct_definition(a_t.clone(), one_field());
    generator.register_struct_definition(b_t.clone(), two_fields());

    // Assert — 两条身份条目、字段序各取自己的定义（写名键下只会剩一条）
    assert_eq!(
        generator.struct_definitions.len(),
        2,
        "同名类型必须各占一条身份条目"
    );
    let a_fields = generator
        .struct_fields(&a_t)
        .expect("a.T 的身份条目必须存在");
    assert_eq!(
        a_fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        vec!["v"],
        "a.T 的字段序必须来自 a 的定义"
    );
    let b_fields = generator
        .struct_fields(&b_t)
        .expect("b.T 的身份条目必须存在");
    assert_eq!(
        b_fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        vec!["x", "y"],
        "b.T 的字段序必须来自 b 的定义"
    );
}

/// 同一身份重复登记：覆盖同一格，不产生第二格（别名写名不得各占一条）。
#[test]
fn test_lower_struct_table_dedupes_repeated_registration_of_same_identity() {
    // Arrange — 只有一个身份，两条「同名」登记（模拟定义名 + 别名的重复登记路径）
    let type_result = TypeCheckResult::default();
    let a_t = Nominal::item("a", "T").expect("a.T");
    let mut generator = generator_with(&type_result);

    // Act — 先登记单字段，再以同一身份登记两字段
    generator.register_struct_definition(a_t.clone(), one_field());
    generator.register_struct_definition(a_t.clone(), two_fields());

    // Assert — 一格，内容为最后一次登记（键相同 ⇒ 同一格）
    assert_eq!(
        generator.struct_definitions.len(),
        1,
        "同一身份重复登记必须覆盖同一格（不得产生第二格）"
    );
    let fields = generator.struct_fields(&a_t).expect("同一身份必须仍可查");
    assert_eq!(
        fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        vec!["x", "y"],
        "重复登记后该身份的内容 = 最后一次登记（同键覆盖）"
    );
}

/// 和类型变体表按**身份**取：同名和类型各取自己的变体序，带模块身份不回退裸名；
/// 平坦名义是写名，须先在边界经 `nominal_for_written` 换成登记身份再查。
#[test]
fn test_lower_sum_type_variants_identity_view_resolves_by_identity() {
    // Arrange — 两个同名和类型（a.Color / b.Color）各一组变体，本地键为别名
    let mut type_result = TypeCheckResult::default();
    let a_color = Nominal::item("a", "Color").expect("a.Color");
    let b_color = Nominal::item("b", "Color").expect("b.Color");
    type_result
        .type_identity_by_local_key
        .insert("ColorA".to_string(), a_color.clone());
    type_result
        .type_identity_by_local_key
        .insert("ColorB".to_string(), b_color.clone());
    type_result
        .sum_types
        .insert(a_color.clone(), vec![variant("red"), variant("blue")]);
    type_result
        .sum_types
        .insert(b_color.clone(), vec![variant("green"), variant("cyan")]);

    // Act — 构造期一次装配（本地键 → 身份）
    let generator = generator_with(&type_result);

    // Assert — 身份查询各得自己的变体序；键即身份，所以没有名字回退
    let a_variants = generator
        .sum_variants_for(&a_color)
        .expect("a.Color 的变体必须按身份可查");
    assert_eq!(
        a_variants.iter().map(|v| v.0.as_str()).collect::<Vec<_>>(),
        vec!["red", "blue"],
        "a.Color 的变体序必须来自 a 的声明"
    );
    let b_variants = generator
        .sum_variants_for(&b_color)
        .expect("b.Color 的变体必须按身份可查");
    assert_eq!(
        b_variants.iter().map(|v| v.0.as_str()).collect::<Vec<_>>(),
        vec!["green", "cyan"],
        "b.Color 的变体序必须来自 b 的声明"
    );
    // 表只剩身份键：**未解析**的平坦名义查不到（禁止名字键回退）；
    // 平坦名义是写名，边界解析成登记身份后才能命中。
    let flat = Nominal::flat("ColorA").expect("平坦名合法");
    assert!(
        generator.sum_variants_for(&flat).is_none(),
        "未解析的平坦名义不得命中身份键变体表"
    );
    let resolved = generator
        .nominal_for_written("ColorA")
        .expect("写名 ColorA 必须经边界解析");
    assert_eq!(
        generator
            .sum_variants_for(&resolved)
            .map(|vs| vs.iter().map(|v| v.0.as_str()).collect::<Vec<_>>()),
        Some(vec!["red", "blue"]),
        "边界解析成 a.Color 后必须命中其变体序"
    );
    assert!(
        generator
            .sum_variants_for(&Nominal::flat("NotDeclared").expect("平坦名合法"))
            .is_none(),
        "未登记写名不得命中变体表（不猜模块、不回退名字键）"
    );
    assert!(
        generator
            .sum_variants_for(&Nominal::item("c", "Color").expect("c.Color"))
            .is_none(),
        "带模块的未知身份不得回退裸名（否则同名串味重现）"
    );
}

/// 写名边界：别名与定义名同指一个身份；平坦写名落成平坦键。
#[test]
fn test_lower_nominal_for_written_resolves_alias_and_definition_keys() {
    // Arrange — 同一身份 a.T 以定义名 T 与别名 TB 两个写名登记
    let mut type_result = TypeCheckResult::default();
    let identity = Nominal::item("a", "T").expect("a.T");
    type_result
        .type_identity_by_local_key
        .insert("T".to_string(), identity.clone());
    type_result
        .type_identity_by_local_key
        .insert("TB".to_string(), identity.clone());
    type_result
        .sum_types
        .insert(identity.clone(), vec![variant("red"), variant("blue")]);
    let generator = generator_with(&type_result);

    // Assert — 两个写名都解析到同一身份（边界函数是唯一解析点）
    assert_eq!(
        generator.identity_for_written("T"),
        Some(identity.clone()),
        "定义名键必须解析到身份"
    );
    assert_eq!(
        generator.nominal_for_written("TB"),
        Some(identity.clone()),
        "别名写名必须解析到同一身份（表的键因此只有一条）"
    );
    assert!(
        !generator
            .nominal_for_written("TB")
            .expect("alias key must resolve")
            .module()
            .is_empty(),
        "身份存在时不得回落 flat"
    );
}

/// flat / 幻名：无身份条目的写名落成平坦键；含点写名不是类型写名。
#[test]
fn test_lower_nominal_for_written_keeps_flat_and_phantom_names_flat() {
    // Arrange — typecheck 侧没有任何身份条目（单文件/内建/幻名的形态）
    let type_result = TypeCheckResult::default();
    let mut generator = generator_with(&type_result);
    let flat_local = Nominal::flat("Local").expect("平坦名合法");

    // Act — 登记一个平坦身份的结构体（单文件形态的唯一键形态）
    generator.register_struct_definition(flat_local.clone(), one_field());

    // Assert — 平坦写名 ⇒ 平坦键；. 形态/空名 ⇒ None（不是类型身份）
    assert_eq!(
        generator.nominal_for_written("Local"),
        Some(flat_local.clone()),
        "无身份条目的写名必须落成 Nominal::flat（与 typecheck 侧平坦键口径同源）"
    );
    assert!(
        generator.struct_fields(&flat_local).is_some(),
        "平坦身份同样是表的键（单文件形态因此不需要第二张名字表）"
    );
    assert_eq!(
        generator.nominal_for_written("a.T"),
        None,
        "含点写名不是类型写名（身份不得从名字串反解）"
    );
    assert_eq!(generator.nominal_for_written(""), None, "空名不是类型身份");
    assert_eq!(
        generator.identity_for_written("Local"),
        None,
        "平坦名没有身份条目（边界函数的唯一输入源是 typecheck 正向表）"
    );
}

/// 生产导出构造点（生产唯一导出构造面）：一段源码 → 模块导出面。
fn lib_module(source: &str) -> ModuleInfo {
    let tokens = tokenize(source).expect("lib 源码必须可词法分析");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "lib 源码必须可解析：{:?}",
        parsed.errors
    );
    orchestrator::extract_module_info(
        "lib",
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
}

/// 生产导入入口（生产唯一导入写入面）：入口源码 + 已注册模块集 → 类型检查结果。
fn check_entry(
    source: &str,
    modules: Vec<ModuleInfo>,
) -> TypeCheckResult {
    let tokens = tokenize(source).expect("入口源码必须可词法分析");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "入口源码必须可解析：{:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("entry");
    for module in modules {
        checker.env().module_registry.register(module);
    }
    checker.check_module_collect_all(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
}

/// 生产端 → 运输面 → 边界函数的直驱判据：别名写名必须带定义身份。
///
/// 判据门：**证明**——① 性质：「本单元写名 → 类型身份」由唯一生产者
/// （`TypeEnvironment::add_type`）写就，经 `TypeCheckResult` 原样运到 lower 的
/// 边界函数；别名导入的**第二个写名**在运输中不得丢失（类型身份：身份不得从名字串
/// 反解）。② 为什么必须成立：别名写名只经 `use lib.{T as TB}` 出现一次，运输
/// 丢键后 lower 的构造/变体查询只能回落平路径——同名不同模块的类型因此串味。
/// ③ 为什么这里是最便宜的观察点：它是唯一同时握着生产入口
/// （`extract_module_info` + `add_type`）、运输面（`TypeCheckResult`）与边界函数
/// （`nominal_for_written`）的位置；两端各自单测都证明不了中间那一步没丢。
#[test]
fn test_aliased_import_write_name_keeps_definition_identity_end_to_end() {
    // Arrange — lib 声明 T 并以生产导出构造点产出模块导出面；入口以别名 TB 导入
    let lib = lib_module("T: Type = {\n    x: Int,\n}\n");
    let result = check_entry(
        "use lib.{T as TB}\n\nmain: () -> Void = {\n    t = TB(1)\n}\n",
        vec![lib],
    );

    // Assert — 导入面按 (提供模块, 定义名) 登记，别名导入本身不得有诊断
    assert!(
        result.diagnostics.is_empty(),
        "别名导入的类型必须无诊断：{:?}",
        result.diagnostics
    );

    // Act — 用**这份真实的**类型检查结果构造 lower 消费端
    let generator = generator_with(&result);

    // Assert — 别名写名经运输后仍解析到定义身份（不得落空、不得回落 flat）
    let identity = generator
        .nominal_for_written("TB")
        .expect("别名写名 TB 必须经边界函数解析到定义身份");
    assert_eq!(
        identity.module(),
        "lib",
        "别名写名必须解析到定义模块 lib，实际身份：{}",
        identity.project()
    );
    assert_eq!(
        identity.bare(),
        "T",
        "别名写名必须解析到定义名 T，实际身份：{}",
        identity.project()
    );
}

/// F1 守卫（t30 复审）：整模块导入的**泛型**和类型——写名是裸名（`Shape`），登记身份是
/// `lib.Shape`。边界解析**一次**后，变体表与参数名表必须用**同一个**登记身份命中；
/// 若把未解析的 flat 身份丢给参数名表，参数名为空 ⇒ 载荷类型静默不替换（修复前形态）。
#[test]
fn test_lower_whole_import_sum_type_resolves_once_for_variants_and_param_names() {
    // Arrange — 整模块导入：写名 "Shape" → 身份 lib.Shape；两张表都按身份登记
    let mut result = TypeCheckResult::default();
    let shape = Nominal::item("lib", "Shape").expect("lib.Shape");
    result
        .type_identity_by_local_key
        .insert("Shape".to_string(), shape.clone());
    result.sum_types.insert(
        shape.clone(),
        vec![crate::frontend::core::sema::environment::SumVariantDef {
            name: "Circle".to_string(),
            params: vec![crate::frontend::core::types::MonoType::Int(64)],
        }],
    );
    result
        .sum_type_param_names
        .insert(shape.clone(), vec!["T".to_string()]);
    let generator = generator_with(&result);

    // Act — 边界解析一次，两表同用登记身份
    let resolved = generator
        .nominal_for_written("Shape")
        .expect("整模块导入的写名必须解析到登记身份");
    let variants = generator
        .sum_variants_for(&resolved)
        .expect("变体表必须按登记身份命中");
    let params = generator
        .sum_type_param_names
        .get(&resolved)
        .expect("参数名表必须按**同一个**登记身份命中");

    // Assert — 参数名与载荷都不为空（修复前 control.rs 拿 flat 身份查 ⇒ 这里是空）
    assert_eq!(resolved, shape, "边界解析必须给出登记身份 lib.Shape");
    assert_eq!(
        params,
        &vec!["T".to_string()],
        "整模块导入的泛型和类型参数名不得为空"
    );
    assert!(
        variants.iter().any(|(_, ps)| !ps.is_empty()),
        "泛型和类型的变体载荷不得为空"
    );

    // 反控（修复前缺陷形态）：未解析的 flat 身份查两张表都落空
    let flat = Nominal::flat("Shape").expect("裸名合法");
    assert!(
        generator.sum_variants_for(&flat).is_none(),
        "未解析 flat 身份不得命中变体表"
    );
    assert!(
        !generator.sum_type_param_names.contains_key(&flat),
        "未解析 flat 身份不得命中参数名表——这正是 F1 的缺陷形态"
    );
}

/// F2 守卫（t32 复审）：**驱动 control.rs 的 Union 模式臂**——flat scrutinee（整模块导入
/// 形态的写名）+ 泛型和类型载荷。边界解析成登记身份后参数名表命中 ⇒ 载荷类型按实参
/// 替换成具体类型（Tuple[Int, Int]），嵌套 Tuple 模式可编译；若边界解析退回 flat，
/// 参数名为空 ⇒ 载荷停在 TypeRef(T) ⇒ Tuple 臂直接报 unsupported，本测试变红。
#[test]
fn test_lower_union_pattern_arm_resolves_flat_scrutinee_payload_types() {
    // Arrange — 整模块导入：写名 Shape → 身份 lib.Shape；泛型参数名 T
    let mut result = TypeCheckResult::default();
    let shape = Nominal::item("lib", "Shape").expect("lib.Shape");
    result
        .type_identity_by_local_key
        .insert("Shape".to_string(), shape.clone());
    result.sum_types.insert(
        shape.clone(),
        vec![crate::frontend::core::sema::environment::SumVariantDef {
            name: "Circle".to_string(),
            params: vec![crate::frontend::core::types::MonoType::TypeRef(
                Nominal::flat("T").expect("T"),
            )],
        }],
    );
    result
        .sum_type_param_names
        .insert(shape.clone(), vec!["T".to_string()]);
    let mut generator = generator_with(&result);

    // scrutinee 静态类型：Shape(Tuple[Int, Int])，名义是**平坦**形态（写名）
    let scrutinee = crate::frontend::core::types::MonoType::Generic {
        name: Nominal::flat("Shape").expect("Shape"),
        args: vec![crate::frontend::core::types::MonoType::make_tuple(vec![
            crate::frontend::core::types::MonoType::Int(64),
            crate::frontend::core::types::MonoType::Int(64),
        ])],
    };
    let pattern = ast::Pattern::Union {
        name: "Shape".to_string(),
        variant: "Circle".to_string(),
        pattern: Some(Box::new(ast::Pattern::Tuple(vec![
            ast::Pattern::Wildcard,
            ast::Pattern::Wildcard,
        ]))),
    };
    let mut instructions = Vec::new();
    let mut constants = Vec::new();

    // Act — 驱动 Union 臂（含边界身份解析 + 参数名替换 + 载荷模式递归）
    let outcome = generator.compile_pattern_for_test(
        crate::middle::ir::ir::Operand::Local(0),
        &pattern,
        Some(&scrutinee),
        &mut instructions,
        &mut constants,
    );

    // Assert — 臂编译成功，且载荷按 Tuple[Int, Int] 拆成 0/1 两个字段
    assert!(
        outcome.is_ok(),
        "Union 模式臂必须编译成功（参数名未命中会让载荷停在 TypeRef(T) 并报 unsupported）；实际: {outcome:?}"
    );
    let loaded: Vec<usize> = instructions
        .iter()
        .filter_map(|ins| match ins {
            crate::middle::ir::ir::Instruction::LoadField { field, .. } => Some(*field),
            _ => None,
        })
        .collect();
    assert_eq!(
        loaded,
        vec![0, 1],
        "载荷必须按替换后的 Tuple[Int, Int] 拆成 0/1 两个字段"
    );
}

#[test]
fn test_lower_ast_type_preserves_std_ownership_module_identity_on_fn_signature() {
    // Arrange：经 use std.ownership.{LocalShared, Weak} 导入的句柄名在函数签名注解里
    // 降级为 MonoType 时，必须保留 std.ownership 模块身份（RFC-009 §3.2/§3.3、02-frontend §类型身份）。
    let source = r#"use std.ownership
use std.ownership.{LocalShared, Weak}
make_weak: (x: LocalShared(Int)) -> Weak(LocalShared(Int)) = {
    return ownership.LocalShared.downgrade(&x)
}
"#;
    let tokens = tokenize(source).expect("fixture must tokenize");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "fixture must parse without errors: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("lower_ast_type_identity");
    let checked = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );
    assert!(
        checked.diagnostics.is_empty(),
        "fixture must typecheck cleanly: {:?}",
        checked.diagnostics
    );

    // Act
    let ir = crate::middle::lower::generate_ir(&parsed.module, &checked)
        .expect("IR lowering must succeed");

    // Assert
    let func = ir
        .functions
        .iter()
        .find(|f| f.name == "make_weak")
        .expect("make_weak FunctionIR must exist");
    let expected_local_shared = crate::frontend::core::types::MonoType::Generic {
        name: Nominal::item("std.ownership", "LocalShared").expect("std.ownership.LocalShared"),
        args: vec![crate::frontend::core::types::MonoType::Int(64)],
    };
    let expected_weak = crate::frontend::core::types::MonoType::Generic {
        name: Nominal::item("std.ownership", "Weak").expect("std.ownership.Weak"),
        args: vec![expected_local_shared.clone()],
    };
    assert_eq!(
        func.params,
        vec![expected_local_shared],
        "parameter annotation must carry std.ownership module identity"
    );
    assert_eq!(
        func.return_type, expected_weak,
        "return annotation must carry std.ownership module identity"
    );
}
