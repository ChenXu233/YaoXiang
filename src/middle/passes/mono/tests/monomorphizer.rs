//! Monomorphizer 核心逻辑测试 — 对应 src/middle/passes/mono/mod.rs
//!
//! RFC-011 §3: 零成本抽象与单态化
//! RFC-011 §4: 泛型函数特化
//! RFC-011 §4.4: 泛型类型单态化（Issue #197）
//! 规范: docs/src/rfc/accepted/011-generic-type-system.md
//!
//! 覆盖:
//! - `Monomorphizer::specialize_function` 单态化泛型函数
//! - `Monomorphizer::specialize_type` 单态化泛型类型
//! - 类型侧单态化的去重缓存
//! - 类型参数数量不匹配时的错误路径
//! - 泛型 enum variant 单态化（Variant 类型体替换）
//! - 嵌套泛型 BFS 引用扫描（如 List(List(Int))）
//! - 小写参数名类型参数判定（靠名单不靠大小写启发式）

use crate::frontend::core::sema::MonoType;
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::mono::UniverseLevel;
use crate::frontend::core::types::var::TypeVar;
use crate::middle::ir::ir::{
    BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, LocalSlot, ModuleIR, Operand,
    TypeDeclBody, TypeDeclField, ValueInfo,
};
use crate::middle::passes::mono::instance::{GenericFunctionId, InstantiationRequest};
use crate::middle::passes::mono::Monomorphizer;
use crate::util::span::Span;

// ==================== 辅助函数 ====================

/// 创建简单的泛型 identity 函数 IR
/// fn identity<T>(x: T) -> T { return x; }
fn make_identity_ir() -> FunctionIR {
    let param_type = MonoType::TypeVar(TypeVar::new(0));
    FunctionIR {
        def: None,
        name: "identity".to_string(),
        params: vec![param_type.clone()],
        return_type: param_type.clone(),
        generic_params: Some(vec!["T".to_string()]),
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Load {
                        dst: Operand::Local(0),
                        src: Operand::Arg(0),
                        span: Span::dummy(),
                    },
                    Instruction::Ret {
                        value: Some(Operand::Local(0)),
                        span: Span::dummy(),
                    },
                ],
                successors: Vec::new(),
            }],
            entry: 0,
            locals: vec![LocalSlot::temp(param_type.clone())],
            values: Vec::new(),
            value_slots: Vec::new(),
        },
    }
}

/// 创建泛型 Pair 类型定义 IR: `Pair: (T: Type) -> Type = { first: T, second: T }`
/// 字段名按传入顺序排列，便于断言。
fn make_pair_type_ir(fields: &[&str]) -> FunctionIR {
    let decl_fields: Vec<TypeDeclField> = fields
        .iter()
        .map(|name| TypeDeclField {
            name: (*name).to_string(),
            ty: MonoType::TypeRef(
                Nominal::flat(AsRef::<str>::as_ref(&("T")))
                    .expect("type name must be bare and non-empty"),
            ),
            quantity: None,
            is_mut: false,
            has_default: false,
            is_method: false,
        })
        .collect();

    FunctionIR {
        def: None,
        name: "Pair".to_string(),
        params: vec![MonoType::MetaType {
            universe_level: UniverseLevel::type1(),
            type_params: Vec::new(),
        }],
        return_type: MonoType::MetaType {
            universe_level: UniverseLevel::type1(),
            type_params: Vec::new(),
        },
        generic_params: Some(vec!["T".to_string()]),
        body: FunctionBody::TypeDecl {
            body: TypeDeclBody {
                fields: decl_fields,
                // 旧路径 `type_from_ast(Struct) = Void`：构造器/类型表项在语料里恒为 Void
                self_type: MonoType::Void,
                identity: crate::frontend::core::types::identity::Nominal::anonymous(),
                predicate_constraint: None,
            },
        },
    }
}

/// 创建单基本块的函数 IR——`main`/`wrapper` 等测试夹具的公共骨架。
fn make_fn_ir(
    name: &str,
    params: Vec<MonoType>,
    return_type: MonoType,
    generic_params: Option<Vec<String>>,
    instructions: Vec<Instruction>,
    locals: Vec<LocalSlot>,
) -> FunctionIR {
    FunctionIR {
        def: None,
        name: name.to_string(),
        params,
        return_type,
        generic_params,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions,
                successors: Vec::new(),
            }],
            entry: 0,
            locals,
            values: Vec::new(),
            value_slots: Vec::new(),
        },
    }
}

/// 创建 `main` 函数 IR（无参数、非泛型）。
fn make_main_ir(
    return_type: MonoType,
    instructions: Vec<Instruction>,
    locals: Vec<LocalSlot>,
) -> FunctionIR {
    make_fn_ir("main", vec![], return_type, None, instructions, locals)
}

/// 创建只含给定函数的模块 IR。
fn module_with(functions: Vec<FunctionIR>) -> ModuleIR {
    ModuleIR {
        functions,
        ..Default::default()
    }
}

/// 创建默认源码位置的 `Call` 指令（func 为常量函数名）。
fn call_instr(
    dst: Option<Operand>,
    func_name: &str,
    args: Vec<Operand>,
) -> Instruction {
    call_instr_at(dst, func_name, args, Span::default())
}

/// 创建带指定源码位置的 `Call` 指令（func 为常量函数名）。
fn call_instr_at(
    dst: Option<Operand>,
    func_name: &str,
    args: Vec<Operand>,
    span: Span,
) -> Instruction {
    Instruction::Call {
        dst,
        func: Operand::Const(ConstValue::String(func_name.to_string())),
        args,
        span,
        def: None,
    }
}

/// 创建对 `identity` 的调用指令（结果写入 Local(0)，源码位置默认）。
fn identity_call(arg: Operand) -> Instruction {
    call_instr(Some(Operand::Local(0)), "identity", vec![arg])
}

/// 创建 `Ret` 指令（`value` 为 None 时无返回值）。
fn ret_instr(value: Option<Operand>) -> Instruction {
    Instruction::Ret {
        value,
        span: Span::dummy(),
    }
}

/// 创建单类型参数的实例化请求（`params` 为泛型参数名）。
fn request(
    name: &str,
    params: &[&str],
    arg: MonoType,
    span: Span,
) -> InstantiationRequest {
    let params: Vec<String> = params.iter().map(|p| p.to_string()).collect();
    InstantiationRequest::new(
        GenericFunctionId::new(name.to_string(), params),
        vec![crate::frontend::core::types::mono::GenericArg::Type(arg)],
        span,
    )
}

/// 创建对 `identity` 的单类型参数实例化请求（源码位置为默认值）。
fn identity_request(arg: MonoType) -> InstantiationRequest {
    request("identity", &["T"], arg, Span::default())
}

/// `instr` 是否为「调用名为 `expected` 的函数」的 `Call` 指令。
fn is_call_to(
    instr: &Instruction,
    expected: &str,
) -> bool {
    matches!(
        instr,
        Instruction::Call { func: callee, .. }
        if *callee == Operand::Const(ConstValue::String(expected.to_string()))
    )
}

/// 从模块中按名字取出函数。
fn find_fn<'a>(
    module: &'a ModuleIR,
    name: &str,
    msg: &str,
) -> &'a FunctionIR {
    module
        .functions
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("{msg}"))
}

/// 创建 `line` 行上 `start_col`~`end_col` 的源码区间。
fn span_at(
    line: usize,
    start_col: usize,
    start_offset: usize,
    end_col: usize,
    end_offset: usize,
) -> Span {
    Span::new(
        crate::util::span::Position {
            line,
            column: start_col,
            offset: start_offset,
        },
        crate::util::span::Position {
            line,
            column: end_col,
            offset: end_offset,
        },
    )
}

/// `List<inner>` 泛型类型。
fn list_of(inner: MonoType) -> MonoType {
    MonoType::Generic {
        name: Nominal::flat(AsRef::<str>::as_ref(&("List")))
            .expect("type name must be bare and non-empty"),
        args: vec![inner],
    }
}

/// `TypeRef(name)`——泛型体内引用参数名时的占位类型。
fn type_ref(name: &str) -> MonoType {
    MonoType::TypeRef(
        Nominal::flat(AsRef::<str>::as_ref(&(name))).expect("type name must be bare and non-empty"),
    )
}

/// 把请求登记到 `container` 名下的占位（deferred）桶。
fn defer_request(
    mono: &mut Monomorphizer,
    container: &str,
    req: InstantiationRequest,
) {
    mono.deferred
        .entry(container.to_string())
        .or_default()
        .push(req);
}

/// 创建 `grow<T>` 函数 IR：单基本块内以 `List(T)` 局部变量递归调用自身。
fn make_grow_ir() -> FunctionIR {
    let t = MonoType::TypeVar(TypeVar::new(0));
    make_fn_ir(
        "grow",
        vec![t.clone()],
        t.clone(),
        Some(vec!["T".to_string()]),
        vec![
            call_instr(Some(Operand::Local(1)), "grow", vec![Operand::Local(0)]),
            ret_instr(Some(Operand::Local(1))),
        ],
        vec![LocalSlot::temp(list_of(t))],
    )
}

/// 创建 `main` 函数 IR：两处 `identity` 调用（span 各异）+ 无值 `Ret`。
fn main_with_two_identity_calls(
    span_int: Span,
    span_str: Span,
) -> FunctionIR {
    let calls = vec![
        (span_int, Operand::Const(ConstValue::Int(42)), 0),
        (
            span_str,
            Operand::Const(ConstValue::String("hello".to_string())),
            1,
        ),
    ];
    let locals = vec![
        LocalSlot::temp(MonoType::Int(64)),
        LocalSlot::temp(MonoType::make_string()),
    ];
    let instructions: Vec<Instruction> = calls
        .into_iter()
        .map(|(span, arg, dst)| {
            call_instr_at(Some(Operand::Local(dst)), "identity", vec![arg], span)
        })
        .chain(std::iter::once(ret_instr(None)))
        .collect();
    make_main_ir(MonoType::Void, instructions, locals)
}

/// 创建泛型类型定义 IR：`TypeName: (param: Type) -> Type = { fields...: param }`。
fn make_generic_type_decl_ir(
    type_name: &str,
    param: &str,
    fields: &[&str],
) -> FunctionIR {
    let decl_fields: Vec<TypeDeclField> = fields
        .iter()
        .map(|name| TypeDeclField {
            name: (*name).to_string(),
            ty: MonoType::TypeRef(
                Nominal::flat(AsRef::<str>::as_ref(&(param)))
                    .expect("type name must be bare and non-empty"),
            ),
            quantity: None,
            is_mut: false,
            has_default: false,
            is_method: false,
        })
        .collect();

    FunctionIR {
        def: None,
        name: type_name.to_string(),
        params: vec![MonoType::MetaType {
            universe_level: UniverseLevel::type1(),
            type_params: Vec::new(),
        }],
        return_type: MonoType::MetaType {
            universe_level: UniverseLevel::type1(),
            type_params: Vec::new(),
        },
        generic_params: Some(vec![param.to_string()]),
        body: FunctionBody::TypeDecl {
            body: TypeDeclBody {
                fields: decl_fields,
                // 旧路径 `type_from_ast(Struct) = Void`：构造器/类型表项在语料里恒为 Void
                self_type: MonoType::Void,
                identity: crate::frontend::core::types::identity::Nominal::anonymous(),
                predicate_constraint: None,
            },
        },
    }
}

/// 取出 `FunctionBody::TypeDecl` 的字段表（IR 原生收窄载体，6.6.12 起）。
///
/// 判据不变：仍是「类型体里有哪些字段、顺序如何」；取值面从语法层 `StructField`
/// 换成 IR 原生 `TypeDeclField`（字段类型已是 `MonoType`，不再有 AST 往返）。
fn type_decl_fields(body: &FunctionBody) -> &[TypeDeclField] {
    let FunctionBody::TypeDecl { body } = body else {
        panic!("body 应是 TypeDecl");
    };
    &body.fields
}

// ==================== specialize_function 测试 ====================

#[test]
fn test_specialize_identity_with_int() {
    // Arrange
    let mut mono = Monomorphizer::new();
    mono.generic_functions
        .insert("identity".to_string(), make_identity_ir());

    let req = InstantiationRequest::new(
        GenericFunctionId::new("identity".to_string(), vec!["T".to_string()]),
        vec![crate::frontend::core::types::mono::GenericArg::Type(
            MonoType::Int(64),
        )],
        Span::default(),
    );

    // Act - 新签名 Result<Option<_>, Diagnostic>（#519 E1106）：命中路径
    // 不会 Err，expect 只是把签名变化从断言面剥掉，下方判据保持原样
    let result = mono
        .specialize_function(&req)
        .expect("特化不应遇到约束派发改写错误（E1106）");

    // Assert
    assert!(result.is_some(), "特化应该成功");
    let func = result.unwrap();
    assert_eq!(func.name, "identity(int64)");
    assert_eq!(func.params.len(), 1);
    assert_eq!(func.params[0], MonoType::Int(64), "参数类型应为 Int(64)");
    assert_eq!(func.return_type, MonoType::Int(64), "返回类型应为 Int(64)");
    assert_eq!(
        func.locals()[0].ty,
        MonoType::Int(64),
        "局部变量类型应为 Int(64)"
    );
    assert!(func.generic_params.is_none(), "泛型标记应已清除");
    assert_eq!(func.blocks().len(), 1);
    assert_eq!(func.blocks()[0].instructions.len(), 2);
}

/// 7b.2：特化时值表 `ty` 随类型实参替换；定义块与槽映射原样投影。
#[test]
fn test_specialize_substitutes_value_types_and_keeps_slots() {
    // Arrange：identity 的体带一个 TypeVar 类型的值 + 槽映射
    let mut mono = Monomorphizer::new();
    let mut generic = make_identity_ir();
    if let FunctionBody::Code {
        values,
        value_slots,
        ..
    } = &mut generic.body
    {
        values.push(ValueInfo {
            ty: MonoType::TypeVar(TypeVar::new(0)),
            debug_name: None,
            defining_block: 0,
        });
        value_slots.push(1);
    }
    mono.generic_functions
        .insert("identity".to_string(), generic);
    let req = InstantiationRequest::new(
        GenericFunctionId::new("identity".to_string(), vec!["T".to_string()]),
        vec![crate::frontend::core::types::mono::GenericArg::Type(
            MonoType::Int(64),
        )],
        Span::default(),
    );

    // Act
    let result = mono
        .specialize_function(&req)
        .expect("特化不应报错")
        .expect("特化应成功");

    // Assert
    assert_eq!(result.values().len(), 1, "值表条目数必须原样保留");
    assert_eq!(
        result.values()[0].ty,
        MonoType::Int(64),
        "值表的 TypeVar 必须按类型实参替换"
    );
    assert_eq!(
        result.values()[0].defining_block,
        0,
        "defining_block 原样投影（块未重编号）"
    );
    assert_eq!(
        result.value_slots().to_vec(),
        vec![1],
        "值 → 槽映射原样复制（7b.2 过渡映射）"
    );
}

/// lower 的体占位名与声明泛型参数名不一致时，仍然按结构同一性替换：
/// 声明 `A`、体值表写 `Vec(T)` 的 push 在 `A = Int` 下必须得到
/// `Vec(Int)` / `Int`，不能把 `T` 留成悬空名字。
#[test]
fn test_specialize_infers_body_placeholder_from_signature() {
    // Arrange
    let a = MonoType::TypeRef(Nominal::flat("A").expect("A is bare"));
    let t = MonoType::TypeRef(Nominal::flat("T").expect("T is bare"));
    let vec_a = MonoType::Generic {
        name: Nominal::flat("Vec").expect("Vec is bare"),
        args: vec![a.clone()],
    };
    let vec_t = MonoType::Generic {
        name: Nominal::flat("Vec").expect("Vec is bare"),
        args: vec![t.clone()],
    };
    let mut generic = make_identity_ir();
    generic.name = "push".to_string();
    generic.generic_params = Some(vec!["A".to_string()]);
    generic.params = vec![vec_a.clone(), a.clone()];
    generic.return_type = vec_a;
    if let FunctionBody::Code { locals, values, .. } = &mut generic.body {
        *locals = vec![LocalSlot::temp(vec_t.clone()), LocalSlot::temp(t.clone())];
        *values = vec![
            ValueInfo {
                ty: vec_t,
                debug_name: None,
                defining_block: 0,
            },
            ValueInfo {
                ty: t,
                debug_name: None,
                defining_block: 0,
            },
        ];
    }
    let mut mono = Monomorphizer::new();
    mono.generic_functions.insert("push".to_string(), generic);
    let req = InstantiationRequest::new(
        GenericFunctionId::new("push".to_string(), vec!["A".to_string()]),
        vec![crate::frontend::core::types::mono::GenericArg::Type(
            MonoType::Int(64),
        )],
        Span::default(),
    );

    // Act
    let result = mono
        .specialize_function(&req)
        .expect("特化不应报错")
        .expect("特化应成功");

    // Assert
    let vec_int = MonoType::Generic {
        name: Nominal::flat("Vec").expect("Vec is bare"),
        args: vec![MonoType::Int(64)],
    };
    assert_eq!(
        result.params[0], vec_int,
        "参数里的 Vec(A) 必须变成 Vec(Int)"
    );
    assert_eq!(result.return_type, vec_int, "返回类型必须变成 Vec(Int)");
    let FunctionBody::Code { locals, values, .. } = &result.body else {
        panic!("specialized body must be code");
    };
    assert_eq!(
        locals[0].ty, vec_int,
        "体 local 的 Vec(T) 必须变成 Vec(Int)"
    );
    assert_eq!(
        values[0].ty, vec_int,
        "体 value 的 Vec(T) 必须变成 Vec(Int)"
    );
    assert_eq!(
        values[1].ty,
        MonoType::Int(64),
        "体 value 的 T 必须变成 Int"
    );
}

/// 7b.3：特化克隆函数体时块与块级出边原样投影——块未重编号，`successors`
/// 不必重建（块级 CFG 在 lowering 已定，特化不改控制流）。
#[test]
fn test_specialize_preserves_block_successors() {
    // Arrange：identity 的体改成两块（块 0 跳转进块 1），块 0 有块级出边
    let mut mono = Monomorphizer::new();
    let mut generic = make_identity_ir();
    if let FunctionBody::Code { blocks, .. } = &mut generic.body {
        blocks[0].instructions = vec![
            Instruction::Load {
                dst: Operand::Local(0),
                src: Operand::Arg(0),
                span: Span::dummy(),
            },
            Instruction::Jmp {
                target: 2,
                span: Span::dummy(),
            },
        ];
        blocks[0].successors = vec![1];
        blocks.push(BasicBlock {
            label: 1,
            instructions: vec![Instruction::Ret {
                value: Some(Operand::Local(0)),
                span: Span::dummy(),
            }],
            successors: Vec::new(),
        });
    }
    mono.generic_functions
        .insert("identity".to_string(), generic);
    let req = InstantiationRequest::new(
        GenericFunctionId::new("identity".to_string(), vec!["T".to_string()]),
        vec![crate::frontend::core::types::mono::GenericArg::Type(
            MonoType::Int(64),
        )],
        Span::default(),
    );

    // Act
    let result = mono
        .specialize_function(&req)
        .expect("特化不应报错")
        .expect("特化应成功");

    // Assert
    assert_eq!(result.blocks().len(), 2, "特化必须原样保留块数");
    assert_eq!(
        result.blocks()[0].successors,
        vec![1],
        "块 0 的块级出边必须原样投影（块未重编号）"
    );
    assert!(
        result.blocks()[1].successors.is_empty(),
        "块 1 的块级出边必须原样投影（空）"
    );
}

#[test]
fn test_specialize_missing_generic_function_returns_none() {
    // Arrange
    let mono = Monomorphizer::new();
    let req = InstantiationRequest::new(
        GenericFunctionId::new("nonexistent".to_string(), vec!["T".to_string()]),
        vec![crate::frontend::core::types::mono::GenericArg::Type(
            MonoType::Int(64),
        )],
        Span::default(),
    );

    // Act
    let result = mono.specialize_function(&req);

    // Assert - Ok(None) = 既有「无特化义务」信号；Err 只留给约束派发改写未命中
    assert!(
        matches!(result, Ok(None)),
        "不存在的泛型函数应返回 Ok(None)，得到: {result:?}"
    );
}

// ==================== #335 路径 A：fire_deferred / 占位求值测试 ====================

/// 占位请求（TypeRef(参数名) 实参）在所在泛型函数特化时按 name_map 求值入队
#[test]
fn test_fire_deferred_evaluates_placeholder_args() {
    // Arrange
    let mut mono = Monomorphizer::new();
    mono.generic_functions
        .insert("identity".to_string(), make_identity_ir());

    // 占位请求：g 的实参为所在泛型函数 f 的参数名 T（TypeRef 形态）
    let req = InstantiationRequest::new(
        GenericFunctionId::new("identity".to_string(), vec!["T".to_string()]),
        vec![crate::frontend::core::types::mono::GenericArg::Type(
            MonoType::TypeRef(
                Nominal::flat(AsRef::<str>::as_ref(&("T")))
                    .expect("type name must be bare and non-empty"),
            ),
        )],
        Span::default(),
    );
    mono.deferred.entry("f".to_string()).or_default().push(req);

    // name_map：f 特化时 T → int64
    let name_map: std::collections::HashMap<String, MonoType> =
        [("T".to_string(), MonoType::Int(64))].into_iter().collect();

    // Act
    mono.fire_deferred("f", "f(int64)", &name_map, 1);

    // Assert：求值后的请求入队，占位被替换为具体类型
    assert_eq!(mono.pending_queue.len(), 1, "占位请求应求值入队");
    let fired = mono.pending_queue.front().unwrap();
    // 6.9.2-C1：请求存 `GenericArg`，断言取**类型位投影**（语义不变：占位被求值成 int64）
    assert_eq!(
        fired.type_args(),
        vec![MonoType::Int(64)],
        "TypeRef(\"T\") 占位应被 name_map 求值为 int64"
    );
    assert_eq!(fired.containing_fn.as_deref(), Some("f(int64)"));
    assert_eq!(fired.depth, 1);
}

// ==================== replace_call_sites 测试 ====================

#[test]
fn test_replace_call_sites_replaces_generic_call_in_main() {
    // Arrange
    let mut mono = Monomorphizer::new();
    mono.generic_functions
        .insert("identity".to_string(), make_identity_ir());

    let main_func = make_main_ir(
        MonoType::Void,
        vec![
            identity_call(Operand::Const(ConstValue::Int(42))),
            ret_instr(Some(Operand::Local(0))),
        ],
        vec![LocalSlot::temp(MonoType::Int(64))],
    );
    let mut module = module_with(vec![main_func]);
    mono.site_requests = vec![identity_request(MonoType::Int(64))];

    // Act
    mono.replace_call_sites(&mut module);

    // Assert
    let main_func = &module.functions[0];
    assert!(
        is_call_to(&main_func.blocks()[0].instructions[0], "identity(int64)"),
        "Call 指令的 func 应该被替换为特化函数名 identity(int64)"
    );
}

// ==================== monomorphize 端到端测试 ====================

#[test]
fn test_monomorphize_end_to_end_specializes_and_replaces_calls() {
    // Arrange
    let identity = make_identity_ir();
    let main_func = make_main_ir(
        MonoType::Int(64),
        vec![
            identity_call(Operand::Const(ConstValue::Int(42))),
            ret_instr(Some(Operand::Local(0))),
        ],
        vec![LocalSlot::temp(MonoType::Int(64))],
    );
    let module = module_with(vec![identity, main_func]);
    let mut mono = Monomorphizer::new();
    let requests = [identity_request(MonoType::Int(64))];

    // Act
    let mut result = mono.monomorphize(&module, &requests).unwrap();

    // Assert: mono 输出保留全部原件 + 实例 ⇒ 3 个函数（main / identity(int64) / identity）
    assert_eq!(
        result.functions.len(),
        3,
        "mono 不再按名删原件（删除职责归 DCE）：实际 {:?}",
        result.functions.iter().map(|f| &f.name).collect::<Vec<_>>()
    );

    // Assert: main 中的调用应被替换为 identity(int64)
    let main_out = find_fn(&result, "main", "模块中应存在 main 函数");
    assert!(
        is_call_to(&main_out.blocks()[0].instructions[0], "identity(int64)"),
        "main 中的调用应被替换为 identity(int64)"
    );

    // Assert: 特化函数存在且泛型标记已清除
    let specialized = find_fn(&result, "identity(int64)", MISSING_SPECIALIZED);
    assert!(
        specialized.generic_params.is_none(),
        "特化函数的泛型标记应已清除"
    );

    // Assert: 删除职责归 DCE——全部调用点已改写成实例名 ⇒ 原件不可达、被删
    crate::middle::passes::dce::eliminate(&mut result).expect("DCE 不应失败");
    assert!(
        !result.functions.iter().any(|f| f.name == "identity"),
        "全部调用点改写后原件不可达，应由 DCE 删除；实际 {:?}",
        result.functions.iter().map(|f| &f.name).collect::<Vec<_>>()
    );
    assert!(
        result.functions.iter().any(|f| f.name == "identity(int64)"),
        "实例必须存活（main 的调用点已指向它）"
    );
}

/// 「identity(int64) 特化函数应存在」的失败文案。
const MISSING_SPECIALIZED: &str = "应该存在 identity(int64) 特化函数";

/// 机制（3.4.8-R1+ / #542-D3）：mono 不再按泛型名删原件——**保留全部原件**，
/// 删除职责归 post-mono DCE。同一泛型的两个调用点里只要有一个没有请求键
///（请求因符号化实参进 deferred 桶未排水，或该调用点从未产出请求），该站点
/// 仍按原名引用原件；DCE 的 Call 名字边据此判活 ⇒ 原件保留、站点不悬空
///（运行期不会 E6006）。
///
/// 规范：RFC-011 §4 泛型函数特化与 §7 可达性删除。实证现场：
/// src/std/tests/list_ops.yx:53 的 `list.is_empty(list.empty(Int))`——该泛型的
/// 请求只存在于同一函数内的另一调用点。
#[test]
fn test_monomorphize_keeps_original_generic_when_call_site_lacks_request_key() {
    // Arrange：泛型 std.list.is_empty + main 里两个调用点（仅前者有请求键）
    let requested_span = span_at(10, 5, 100, 12, 107);
    let unrequested_span = span_at(20, 5, 200, 12, 207);
    let generic = make_fn_ir(
        "std.list.is_empty",
        vec![MonoType::Generic {
            name: Nominal::flat(AsRef::<str>::as_ref(&("Vec")))
                .expect("type name must be bare and non-empty"),
            args: vec![MonoType::TypeVar(TypeVar::new(0))],
        }],
        MonoType::Bool,
        Some(vec!["A".to_string()]),
        vec![ret_instr(Some(Operand::Const(ConstValue::Bool(true))))],
        vec![],
    );
    let main_func = make_main_ir(
        MonoType::Void,
        vec![
            call_instr_at(None, "std.list.is_empty", vec![], requested_span),
            call_instr_at(None, "std.list.is_empty", vec![], unrequested_span),
            ret_instr(None),
        ],
        vec![],
    );
    let module = module_with(vec![generic, main_func]);
    let mut covered_request = request(
        "std.list.is_empty",
        &["A"],
        MonoType::Int(64),
        requested_span,
    );
    covered_request.containing_fn = Some("main".to_string());
    let requests = [covered_request];

    // Act
    let mut result = Monomorphizer::new()
        .monomorphize(&module, &requests)
        .expect("单态化不应失败");

    // Assert 1：有请求键的调用点改写成特化名
    let main_out = find_fn(&result, "main", "模块中应存在 main 函数");
    assert!(
        is_call_to(
            &main_out.blocks()[0].instructions[0],
            "std.list.is_empty(int64)"
        ),
        "有请求键的调用点应改写成特化名 std.list.is_empty(int64)"
    );
    // Assert 2：无请求键的调用点保持原名（该调用点不在改写映射里）
    assert!(
        is_call_to(&main_out.blocks()[0].instructions[1], "std.list.is_empty"),
        "无请求键的调用点应保持原名 std.list.is_empty"
    );
    // Assert 3：mono 输出保留全部原件（删除职责已归 DCE）
    assert!(
        result
            .functions
            .iter()
            .any(|f| f.name == "std.list.is_empty"),
        "mono 输出必须保留原件（按名删 + 恢复闸已由 post-mono DCE 接管）"
    );
    // Assert 4：DCE 后原件仍在——未覆盖调用点仍按原名引用它（名字边判活）
    crate::middle::passes::dce::eliminate(&mut result).expect("DCE 不应失败");
    assert!(
        result
            .functions
            .iter()
            .any(|f| f.name == "std.list.is_empty"),
        "DCE 后原件必须保留：未覆盖的按名调用点仍引用它（否则运行期 E6006）"
    );
}

/// 泛型 `std.list.is_empty` 被一个指定形态的站点（`MakeClosure`）按名
/// 引用，且该站点在请求集合里有键（span 对齐）——用于钉「非改写面形态的引用面」。
/// 返回（模块, 请求）。
///
/// 注意本夹具的站点**不是**柯里包装体（`main` 的直接调用序列），故不经过逐实例
/// 柯里层克隆路径（`emit_curry_layer_clones`，6.9.2-C2b P1）：那条路只改写「实例
/// 体里形如 `[MakeClosure, Ret]` 的包装层目标」，对函数值 / 普通按名引用不适用。
fn non_rewritable_ref_case(
    reference: Instruction,
    reference_span: Span,
) -> (ModuleIR, Vec<InstantiationRequest>) {
    let generic = make_fn_ir(
        "std.list.is_empty",
        vec![MonoType::Generic {
            name: Nominal::flat(AsRef::<str>::as_ref(&("Vec")))
                .expect("type name must be bare and non-empty"),
            args: vec![MonoType::TypeVar(TypeVar::new(0))],
        }],
        MonoType::Bool,
        Some(vec!["A".to_string()]),
        vec![ret_instr(Some(Operand::Const(ConstValue::Bool(true))))],
        vec![],
    );
    let main_func = make_main_ir(
        MonoType::Void,
        vec![reference, ret_instr(None)],
        vec![LocalSlot::temp(MonoType::Bool)],
    );
    let mut req = request(
        "std.list.is_empty",
        &["A"],
        MonoType::Int(64),
        reference_span,
    );
    req.containing_fn = Some("main".to_string());
    (module_with(vec![generic, main_func]), vec![req])
}

/// 指令形态不对称（3.4.8-R1+++ / #542-D3）：调用点改写面只覆盖 `Call`；
/// 只被 `MakeClosure` 按名引用的泛型原件**不经过改写面**，但它也不是死码——
/// post-mono DCE 的第 5 类根（MakeClosure 目标是无条件根）保住它。mono 侧只保留
/// 全部原件、不判死；DCE 按边判活后原件仍在 ⇒ 站点不悬空。
///
/// 6.9.2-C2b 起 `MakeClosure` 的**柯里包装层**目标另有逐实例克隆路径
///（`emit_curry_layer_clones`）；本夹具不是包装体，钉的是「函数值 / 匿名闭包目标」
/// 这条更宽的根面。
#[test]
fn test_dce_keeps_generic_referenced_only_by_make_closure() {
    // Arrange：仅 MakeClosure 站点按名引用，且该站点有对齐的请求键
    let reference_span = span_at(10, 5, 100, 12, 107);
    let reference = Instruction::MakeClosure {
        dst: Operand::Local(0),
        func: "std.list.is_empty".to_string(),
        def: None,
        env: vec![],
        span: reference_span,
    };
    let (module, requests) = non_rewritable_ref_case(reference, reference_span);

    // Act
    let mut result = Monomorphizer::new()
        .monomorphize(&module, &requests)
        .expect("单态化不应失败");
    crate::middle::passes::dce::eliminate(&mut result).expect("DCE 不应失败");

    // Assert：原件保留（MakeClosure 目标是无条件根；删除即悬空）
    assert!(
        result
            .functions
            .iter()
            .any(|f| f.name == "std.list.is_empty"),
        "MakeClosure 是 DCE 的无条件根：原件必须保留（否则闭包目标悬空）"
    );
}

/// 帮助函数：静态按名目标（`Call` 的字符串 func）。
fn static_target_name(instr: &Instruction) -> Option<&str> {
    match instr {
        Instruction::Call {
            func: Operand::Const(ConstValue::String(name)),
            ..
        } => Some(name),
        _ => None,
    }
}

/// 帮助函数：静态调用的实参表。
fn static_call_args(instr: &Instruction) -> Option<&Vec<Operand>> {
    match instr {
        Instruction::Call { args, .. } => Some(args),
        _ => None,
    }
}

/// #541 第一半：静态调用站点**进入调用点改写面**——用同一份映射键、同一份改名
/// 操作（名字 + 清 DefId），且改写目标真在输出函数表里。
///
/// 前身是 t3 的 tripwire（断言「未覆盖形态一律计未覆盖、原件必须保留」）：当时
/// 扫描面覆盖而改写面落空，「有键→判覆盖→原件被删」⇒ 站点悬空（运行期 E6006）。
/// 本条把那个 tripwire 换成性质判据：改写面覆盖的形态集合与
/// [`Monomorphizer::rewritten_call_target`] 一致。
#[test]
fn test_static_call_site_is_rewritten_to_specialized_name() {
    // Arrange：泛型 std.list.is_empty + main 里一个静态调用站点（有对齐请求键）
    let reference_span = span_at(20, 5, 200, 12, 207);
    let reference = call_instr_at(
        None,
        "std.list.is_empty",
        vec![Operand::Local(0)],
        reference_span,
    );
    let (module, requests) = non_rewritable_ref_case(reference, reference_span);

    // Act
    let result = Monomorphizer::new()
        .monomorphize(&module, &requests)
        .expect("单态化不应失败");

    // Assert 1：站点被改写成特化名
    let main_out = find_fn(&result, "main", "模块中应存在 main 函数");
    let site = &main_out.blocks()[0].instructions[0];
    assert_eq!(
        static_target_name(site),
        Some("std.list.is_empty(int64)"),
        "静态调用站点必须被改写成特化名（#541）；实际: {:?}",
        static_target_name(site)
    );
    // Assert 2：改名同时清 DefId（翻译器优先 DefId，只改名不改 def = 静默失效）
    match site {
        Instruction::Call { def, .. } => assert!(
            def.is_none(),
            "改写后 Call 的 DefId 必须清空（与 set_static_target_name 同纪律）"
        ),
        other => panic!("站点应仍是 Call；实际: {other:?}"),
    }
    // Assert 3：站点指到的实例在函数表里（无悬空）
    assert!(
        result
            .functions
            .iter()
            .any(|f| f.name == "std.list.is_empty(int64)"),
        "改写后的目标必须在输出函数表里；实际函数表: {:?}",
        result.functions.iter().map(|f| &f.name).collect::<Vec<_>>()
    );
}

/// #541 第二半：调用站点的 **q=0 实参按被调计划裁剪**——与改写面同一份
/// `ConstErasePlan`（同一位置集合），且**只裁一次**（无双重擦除）。
///
/// 夹具：泛型 `g` 的被擦除实例（q=0 形参 + 柯里包装体形状），`main` 用一个
/// 静态调用传两个实参（q=0 位 + 普通位）。修复前三处不同进同退：站点不改名
/// （第一半红）且实参不裁（本半红）——被调删了形参位而站点仍传两个 ⇒ 帧前段错位。
#[test]
fn test_call_site_drops_erased_const_arg_once() {
    // Arrange：泛型 g（q=0 形参 + 包装体）与 main 的静态调用站点
    use crate::frontend::core::types::const_data::{ConstExpr as CE, ConstValue as CoreCV};
    use crate::frontend::core::types::mono::GenericArg;
    let call_span = span_at(30, 5, 300, 12, 307);
    let wrapper_ty = MonoType::Fn {
        params: vec![MonoType::Int(64)],
        return_type: Box::new(MonoType::Int(64)),
    };
    let mut param_slot = LocalSlot::temp(MonoType::TypeRef(
        Nominal::flat(AsRef::<str>::as_ref(&("N"))).expect("type name must be bare and non-empty"),
    ));
    param_slot.name = Some("n".to_string());
    param_slot.quantity = Some(crate::ast::Quantity::Zero);
    let generic = make_fn_ir(
        "g",
        vec![MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&("N")))
                .expect("type name must be bare and non-empty"),
        )],
        wrapper_ty.clone(),
        Some(vec!["N".to_string()]),
        vec![
            Instruction::MakeClosure {
                dst: Operand::Local(1),
                func: "inner".to_string(),
                def: None,
                env: vec![Operand::Local(0)],
                span: Span::default(),
            },
            ret_instr(Some(Operand::Local(1))),
        ],
        vec![param_slot, LocalSlot::temp(wrapper_ty)],
    );
    let main_func = make_main_ir(
        MonoType::Void,
        vec![
            Instruction::Call {
                dst: None,
                func: Operand::Const(ConstValue::String("g".to_string())),
                args: vec![
                    Operand::Const(ConstValue::Int(5)),
                    Operand::Const(ConstValue::Int(7)),
                ],
                def: None,
                span: call_span,
            },
            ret_instr(None),
        ],
        vec![],
    );
    let module = module_with(vec![generic, main_func]);
    let mut req = InstantiationRequest::new(
        GenericFunctionId::new("g".to_string(), vec!["N".to_string()]),
        vec![GenericArg::Const(CE::Lit(CoreCV::Int(5)))],
        call_span,
    );
    req.containing_fn = Some("main".to_string());

    // Act
    let result = Monomorphizer::new()
        .monomorphize(&module, &[req])
        .expect("单态化不应失败");

    // Assert 1：站点改写到实例名（第一半）
    let main_out = find_fn(&result, "main", "模块中应存在 main 函数");
    let site = &main_out.blocks()[0].instructions[0];
    assert_eq!(
        static_target_name(site),
        Some("g(int64::5)"),
        "调用站点应改写到 g(int64::5)；实际: {:?}",
        static_target_name(site)
    );
    // Assert 2：q=0 实参被裁掉、普通位保持原位（只裁一次：2 ⇒ 1，不是 0）
    let args = static_call_args(site).expect("站点应是静态调用");
    assert_eq!(
        args,
        &vec![Operand::Const(ConstValue::Int(7))],
        "q=0 实参（位置 0）应被裁掉且只裁一次（2 ⇒ 1）；实际: {args:?}"
    );
    // Assert 3：被调实例已擦除 q=0 形参位（两侧同进同退，不只是调用侧）
    let instance = find_fn(&result, "g(int64::5)", "应生成 g(int64::5) 实例");
    assert!(
        instance.params.is_empty(),
        "实例的 q=0 形参位应已被擦除；实际: {:?}",
        instance.params
    );
}

/// 改写面形态集合**单点**：`rewritten_call_target` 只覆盖 `Call`
/// （字符串常量 func），不覆盖 `MakeClosure` / `CallDyn` / 非常量 func 的 `Call`。
/// 删除面（`MakeClosure` 目标）已由 post-mono DCE 接管，不在本判据里。
#[test]
fn test_rewritten_call_target_covers_only_static_call_forms() {
    // Arrange
    let string_call = call_instr(None, "f", vec![]);
    let make_closure = Instruction::MakeClosure {
        dst: Operand::Local(0),
        func: "f".to_string(),
        def: None,
        env: vec![],
        span: Span::default(),
    };
    let call_dyn = Instruction::CallDyn {
        dst: None,
        func: Operand::Local(0),
        args: vec![],
        span: Span::default(),
    };
    let int_call = Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::Int(3)),
        args: vec![],
        def: None,
        span: Span::default(),
    };

    // Act / Assert：改写目标存在 ⇔ 形态属于 Call（字符串常量 func）
    for (instr, want) in [
        (&string_call, true),
        (&make_closure, false),
        (&call_dyn, false),
        (&int_call, false),
    ] {
        assert_eq!(
            Monomorphizer::rewritten_call_target(instr).is_some(),
            want,
            "改写面形态集合与改写目标不符：{instr:?}"
        );
    }
}

/// 模块 init 段（顶层语句）与函数体**共用**同一份站点改写
///（`replace_static_call_site`）：init 段的按名静态调用同样被改写成实例名。
/// 前身是 init 段另写一份平行实现——两处各写一遍就必然在形态集合变化时错位，
/// 悬空会在 init 段复现。
#[test]
fn test_module_init_call_is_rewritten() {
    // Arrange：init 段一个静态调用站点（anon 键：containing_fn = None）
    let call_span = span_at(40, 5, 400, 12, 407);
    let generic = make_fn_ir(
        "identity",
        vec![MonoType::TypeVar(TypeVar::new(0))],
        MonoType::TypeVar(TypeVar::new(0)),
        Some(vec!["T".to_string()]),
        vec![ret_instr(Some(Operand::Arg(0)))],
        vec![],
    );
    let mut module = module_with(vec![generic]);
    module.init = vec![
        call_instr_at(
            None,
            "identity",
            vec![Operand::Const(ConstValue::Int(42))],
            call_span,
        ),
        ret_instr(None),
    ];
    let mut req = identity_request(MonoType::Int(64));
    req.source_location = call_span;

    // Act
    let result = Monomorphizer::new()
        .monomorphize(&module, &[req])
        .expect("单态化不应失败");

    // Assert：init 段的静态调用目标被改写到实例名
    assert_eq!(
        static_target_name(&result.init[0]),
        Some("identity(int64)"),
        "init 段的调用站点也必须被改写（与函数体同一份实现）；实际: {:?}",
        static_target_name(&result.init[0])
    );
}

// ==================== specialize_type 测试 (Issue #197 类型单态化) ====================

#[test]
fn test_specialize_generic_struct_substitutes_type_params() {
    // Arrange: Pair<T> 类型定义注册到 generic_types, 实例化为 Pair(Int)
    let mut mono = Monomorphizer::new();
    mono.generic_types
        .insert("Pair".to_string(), make_pair_type_ir(&["first", "second"]));
    let req = request("Pair", &["T"], MonoType::Int(64), Span::default());

    // Act
    let result = mono.specialize_type(&req).expect("特化 Pair(Int) 应该成功");

    // Assert: 特化后的名字、泛型标记、类型体
    assert_eq!(result.name, "Pair(int64)", "特化类型名应为 Pair(int64)");
    assert!(
        result.generic_params.is_none(),
        "特化类型不应再有泛型参数标记"
    );
    assert!(
        matches!(result.body, FunctionBody::TypeDecl { .. }),
        "特化结果 body 应为 TypeDecl"
    );

    // Assert: 类型体中两个字段的 T 都已被替换为 Int(64)。
    //
    // 断言口径（6.6.12）：旧形态分两段断「AST 写回是规范名 Name(Int64)」+「再 lower 回
    // Int(64)」；载体换成 IR 原生 `MonoType` 后没有 AST 中间态，故直接断言 IR 类型——
    // 事实相同（字段类型被替换成 Int(64)），且不经有损往返，比旧两段更强。
    let fields = type_decl_fields(&result.body);
    assert_eq!(fields.len(), 2, "Pair 应有两个字段");
    assert_eq!(fields[0].name, "first", "第一个字段名应为 first");
    assert_eq!(
        fields[0].ty,
        MonoType::Int(64),
        "first 字段类型必须被替换成 Int(64)"
    );
    assert_eq!(fields[1].name, "second", "第二个字段名应为 second");
    assert_eq!(
        fields[1].ty,
        MonoType::Int(64),
        "second 字段类型必须被替换成 Int(64)"
    );
}

#[test]
fn test_type_specialization_arg_count_mismatch_returns_none() {
    // Arrange: Pair 只声明 1 个类型参数 T，但请求传入 2 个
    let mut mono = Monomorphizer::new();
    mono.generic_types
        .insert("Pair".to_string(), make_pair_type_ir(&["value"]));

    let req = InstantiationRequest::new(
        GenericFunctionId::new("Pair".to_string(), vec!["T".to_string()]),
        vec![
            crate::frontend::core::types::mono::GenericArg::Type(MonoType::Int(64)),
            crate::frontend::core::types::mono::GenericArg::Type(MonoType::make_string()),
        ],
        Span::default(),
    );

    // Act
    let result = mono.specialize_type(&req);

    // Assert
    assert!(
        result.is_none(),
        "类型参数数量不匹配应返回 None 而非部分特化"
    );
}

// ==================== 泛型 enum variant 测试 (Issue #197) ====================

// ==================== 嵌套泛型引用测试 (Issue #197) ====================

#[test]
fn test_collect_generic_type_refs_nested_specialization() {
    // Arrange: List<T> 类型定义，模拟 List(List(Int)) 的嵌套泛型引用
    let mut mono = Monomorphizer::new();
    mono.generic_types.insert(
        "List".to_string(),
        make_generic_type_decl_ir("List", "T", &["data"]),
    );

    // 构造嵌套泛型引用：List(List(Int))
    let nested_ty = list_of(list_of(MonoType::Int(64)));

    // Act: 从嵌套类型收集引用
    mono.collect_generic_type_refs(&nested_ty, 0);

    // BFS 顺序：先外层 List(List(Int))（collect_generic_type_refs 在递归入队之前先入队外层）
    let first = &mono.pending_queue[0];
    assert_eq!(first.type_args().len(), 1, "第一个请求应有 1 个类型参数");
    assert!(
        matches!(&first.type_args()[0], MonoType::Generic { name, .. } if name == "List"),
        "第一个请求应为 List(List(Int))，实际为 {:?}",
        first.type_args()[0]
    );

    let second = &mono.pending_queue[1];
    assert_eq!(second.type_args().len(), 1, "第二个请求应有 1 个类型参数");
    assert_eq!(
        second.type_args()[0],
        MonoType::Int(64),
        "第二个请求应为 List(Int)"
    );
}

// ==================== 类型声明载体：is_method 标记（6.6.12） ====================

// ==================== 小写参数名测试 (Issue #197) ====================

// ==================== #335 多实例化按调用点分发 ====================

/// #335 回归：同一泛型函数的两个实例化，各调用点必须改写到各自特化版本。
/// 旧实现按泛型名单键映射，后写覆盖前写——两处调用都会指向最后一个请求
/// 的特化（字节码实证：两处 CallStatic func_id 相同）。
#[test]
fn test_replace_call_sites_multi_instantiation_dispatches_per_site() {
    // Arrange
    let mut mono = Monomorphizer::new();
    mono.generic_functions
        .insert("identity".to_string(), make_identity_ir());

    // 两个调用点：不同源码位置（span 不同）
    let span_int = span_at(3, 9, 40, 22, 53);
    let span_str = span_at(4, 9, 60, 25, 76);
    let main_func = main_with_two_identity_calls(span_int, span_str);
    let mut module = module_with(vec![main_func]);

    // 两个实例化请求：各来自不同调用点（span 对应）
    mono.site_requests = vec![
        request("identity", &["T"], MonoType::Int(64), span_int),
        request("identity", &["T"], MonoType::make_string(), span_str),
    ];

    // Act
    mono.replace_call_sites(&mut module);

    // Assert：每个调用点改写到各自的特化，不再互相覆盖
    let instrs = &module.functions[0].blocks()[0].instructions;
    assert!(
        is_call_to(&instrs[0], "identity(int64)"),
        "第一处调用应特化为 identity(int64)"
    );
    assert!(
        is_call_to(&instrs[1], "identity(string)"),
        "第二处调用应特化为 identity(string)，不得被第一处覆盖"
    );
}

// ==================== #335 深度/规模分离 ====================

/// #335：真正的无限类型增长递归仍被深度上限拦截——
/// grow(T) 的体内以 List(T) 类型的局部变量递归调用自身，
/// 实例化链 grow(Int) → grow(List(Int)) → grow(List(List(Int))) → …
/// 类型逐层增长永不重复，规模上限管不住，必须由链深保护拦截。
#[test]
fn test_type_growing_recursion_still_blocked_by_depth() {
    // Arrange
    let mut mono = Monomorphizer::with_max_depth(5);
    mono.generic_functions
        .insert("grow".to_string(), make_grow_ir());

    let mut requests = vec![request("grow", &["T"], MonoType::Int(64), Span::default())];
    // 路径 A：grow 体内对自身（实参 List(T)）的调用由 typecheck 记录为
    // 占位请求（实参含 TypeRef("T")），挂在 grow 名下随每次特化求值
    requests[0].containing_fn = Some("grow".to_string());
    let placeholder = request("grow", &["T"], list_of(type_ref("T")), Span::default());
    defer_request(&mut mono, "grow", placeholder);

    let module = module_with(Vec::new());

    // Act
    let result = mono.monomorphize(&module, &requests);

    // Assert：链深超过 5 被拦（此时已处理实例化数远小于规模上限 10000）
    let err = result.expect_err("无限类型增长递归必须被深度保护拦截");
    assert!(
        err.message.contains("深度") || err.message.contains("递归"),
        "错误应指向递归链深度，实际: {}",
        err.message
    );
}

// ==================== 3.4.8 ② 全程序 mono：桶键与名字解析 ====================

/// 3.4.8 ② 钉测试：请求带的**裸名**（typecheck 逐单元只知道裸名）必须按容器
/// 限定名解析到 IR 定义（`main.identity`），同时调用点改写的名字维度仍与 IR
/// 调用指令逐字一致（`identity`）——两件事必须同时成立，否则调用点会悬空（E6006）。
#[test]
fn test_bare_request_name_resolves_to_qualified_definition_and_rewrites_call_site() {
    // Arrange：定义键限定、请求裸名、调用指令也用裸名（多文件 IR 的真实形态）
    let mut identity = make_identity_ir();
    identity.name = "main.identity".to_string();
    let mut mono = Monomorphizer::new();
    mono.generic_functions
        .insert("main.identity".to_string(), identity);
    let call_span = span_at(0, 0, 0, 1, 1);
    let main = make_fn_ir(
        "main.main",
        Vec::new(),
        MonoType::Void,
        None,
        vec![
            call_instr_at(
                Some(Operand::Local(0)),
                "identity",
                vec![Operand::Const(ConstValue::Int(7))],
                call_span,
            ),
            ret_instr(None),
        ],
        vec![LocalSlot::temp(MonoType::Int(64))],
    );
    let mut req = request("identity", &["T"], MonoType::Int(64), call_span);
    req.containing_fn = Some("main.main".to_string());

    // Act
    let output = mono
        .monomorphize(&module_with(vec![main]), &[req])
        .expect("裸名请求应解析到限定定义并完成特化");

    // Assert：产出限定特化名 `main.identity(int64)`，且调用点改写为同名
    let names: Vec<String> = output.functions.iter().map(|f| f.name.clone()).collect();
    assert!(
        names.iter().any(|n| n == "main.identity(int64)"),
        "裸名请求必须特化出限定名版本 main.identity(int64)，实际函数表：{names:?}"
    );
    let rewritten = output
        .functions
        .iter()
        .find(|f| f.name == "main.main")
        .expect("非泛型 main 必须保留");
    let call_ok = rewritten
        .blocks()
        .iter()
        .flat_map(|b| b.instructions.iter())
        .any(|i| is_call_to(i, "main.identity(int64)"));
    assert!(
        call_ok,
        "调用点必须改写到限定特化名 main.identity(int64)（否则原件删除后悬空 E6006）"
    );
}

// ==================== / issue #447：深嵌套类型的栈安全回归闸 ====================

/// 构造 `Vec^n(Int64)`（n 层嵌套 `Generic`）——「类型逐层增长」的最小载体。
fn nested_generic(n: usize) -> MonoType {
    let mut ty = MonoType::Int(64);
    for _ in 0..n {
        ty = MonoType::Generic {
            name: Nominal::flat(AsRef::<str>::as_ref(&("Vec")))
                .expect("type name must be bare and non-empty"),
            args: vec![ty],
        };
    }
    ty
}

/// 深嵌套类型上的四项结构操作都必须在**默认栈**内完成，不得崩栈。
///
/// 判据来源（issue #447 定位结论）：这些操作此前都是按类型嵌套
/// 深度递归的原生调用，实测每层约：`Clone` 400 字节、`type_name` 328 字节、
/// `type_name_hash` 164 字节；1 MiB 主线程栈在约 2500 层耗尽（0xC00000FD）。
/// 深度取 4000（> 修复前临界 2500、< 修复后工作列表可承受的规模）：
/// 任一项回退成递归实现，本测试进程即 `0xC00000FD` 崩溃——红态是崩溃而非断言失败，
/// 这正是被测现象本身。
#[test]
fn test_deep_nested_type_operations_survive_default_stack() {
    // Arrange：4000 层嵌套（修复前 Clone/type_name 在约 2500 层即崩栈）
    let depth = 4000;
    let ty = nested_generic(depth);

    // Act：深拷贝 / 结构相等 / 渲染 / 哈希
    let cloned = ty.clone();
    let rendered = cloned.type_name();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    use std::hash::{Hash, Hasher};
    cloned.hash(&mut hasher);
    let digest = hasher.finish();

    // Assert：值与结构保真（渲染出的名字长度 = 每层 "Vec(" + 内层 + ")"）
    assert!(cloned == ty, "深拷贝必须与原类型结构逐层相等（{depth} 层）");
    assert_eq!(
        rendered,
        "Vec(".repeat(depth) + "int64" + &")".repeat(depth),
        "渲染结果必须与逐层包裹的文本一致（{depth} 层）"
    );
    assert!(digest != 0, "深层类型必须可哈希（digest={digest}）");

    // Act & Assert②：释放（Drop 仍是递归实现，4000 层远低于其临界）
    drop(cloned);
    drop(ty);
}

/// #492 不变量：原生函数作值的**常量形态不是按名调用目标**。
///
/// 扫描面（`by_name_call_target`）只认 `Call`/`MakeClosure` 的字符串
/// 名字；原生函数没有 IR 函数体——把它计成按名目标没有表项可指向。DCE 侧同一条
/// 不变量由「名字不在表里就跳过、不报错、不建根」承担（`middle/passes/dce` 的
/// N5 直驱测试）。
#[test]
fn test_native_fn_const_is_not_a_by_name_call_target() {
    // Arrange：原生函数作值的 IR 形态（#492 的单一常量形态）
    let instr = Instruction::Load {
        dst: Operand::Local(0),
        src: Operand::Const(ConstValue::NativeFn("std.io.println".to_string())),
        span: Span::dummy(),
    };

    // Act
    let target = Monomorphizer::by_name_call_target(&instr);

    // Assert
    assert!(
        target.is_none(),
        "原生函数值常量不得被计为按名调用目标，实际: {target:?}",
    );
}

// ==================== function_files 归属继承（#443） ====================

/// #443 不变量：特化名必须继承定义方的 `function_files` 归属。
///
/// `function_files`（函数名 → source_files 下标）由 link 期按 mono **前**的
/// 函数名建表；特化名是 mono 期新生——缺条目时 codegen 给 debug span 定
/// file_id 按名查不到、回退 0（文件表首条目），定义方的行号被贴到调用方
/// 文件上（issue #443 的 std.list:157 实例：std 第 157 行的错误显示为用户
/// 文件第 157 行，而该文件根本没有那么多行）。修法 = 建件出生点登记来源、
/// `build_output` 统一消费成 function_files 条目；本测试钉登记面（生产端），
/// 消费端（运行期渲染 `<std/list>` 虚拟路径）由 tests/integration/cli_e2e.rs
/// 的 #443 锚直驱覆盖。
///
/// 规范：RFC-036 §4（嵌入 std 以虚拟路径作为种子模块走正常前端管道——虚拟
/// 路径就是 std 模块的文件身份）+ RFC-011 §4（泛型函数特化）。
#[test]
fn test_monomorphize_specialized_inherits_function_files_entry() {
    // Arrange: 泛型 `identity` 定义在文件表 0 号单元（模拟 `<std/list>`），
    // 调用方 main 在 1 号单元
    let identity = make_identity_ir();
    let main_func = make_main_ir(
        MonoType::Int(64),
        vec![
            identity_call(Operand::Const(ConstValue::Int(42))),
            ret_instr(Some(Operand::Local(0))),
        ],
        vec![LocalSlot::temp(MonoType::Int(64))],
    );
    let mut module = module_with(vec![identity, main_func]);
    module.source_files = vec!["<std/list>".to_string(), "main.yx".to_string()];
    module.function_files.insert("identity".to_string(), 0);
    module.function_files.insert("main".to_string(), 1);
    let mut mono = Monomorphizer::new();

    // Act
    let result = mono
        .monomorphize(&module, &[identity_request(MonoType::Int(64))])
        .unwrap();

    // Assert: 特化名继承定义方的文件归属（0 号单元），不再缺条目
    assert_eq!(
        result.function_files.get("identity(int64)"),
        Some(&0),
        "特化名应继承定义方的 function_files 条目（#443）"
    );
    // Assert: 原件与调用方的既有条目原样保留（继承只增不改）
    assert_eq!(
        result.function_files.get("identity"),
        Some(&0),
        "原件条目不得被继承改写"
    );
    assert_eq!(
        result.function_files.get("main"),
        Some(&1),
        "调用方条目不得被继承改写"
    );
}

// ==================== C3（6.9.2-C3，F4 裁决 A）：甲-闭 + T-b ====================

/// 开项请求夹具：q=0 实参是**项**（含容器 binder 的表达式，无类型位投影）。
fn open_term_request(
    term: crate::frontend::core::types::const_data::ConstExpr
) -> InstantiationRequest {
    InstantiationRequest::new(
        GenericFunctionId::new("identity".to_string(), vec!["N".to_string()]),
        vec![crate::frontend::core::types::mono::GenericArg::Const(term)],
        Span::default(),
    )
}

/// 容器实例的 name_map：`N → Literal{v}`。
fn binder_map(v: i128) -> std::collections::HashMap<String, MonoType> {
    [(
        "N".to_string(),
        MonoType::Literal {
            name: format!("{v}"),
            base_type: Box::new(MonoType::Int(64)),
            value: crate::frontend::core::types::const_data::ConstValue::Int(v),
        },
    )]
    .into_iter()
    .collect()
}

/// T-b：同一静态调用点最多开火 `MAX_OPEN_CHAIN`(8) 次；到界不建实例、不报错，
/// 并登记 `OpenFireCutoff{BoundReached}`。
#[test]
fn test_open_chain_stops_at_bound() {
    // Arrange —— 开项链：`N - 1`（P3 的钉住消解产物）
    use crate::frontend::core::types::const_data::{BinOp as CBinOp, ConstExpr as CE};
    let mut mono = Monomorphizer::new();
    mono.generic_functions
        .insert("identity".to_string(), make_identity_ir());
    let chain = CE::BinOp {
        op: CBinOp::Sub,
        left: Box::new(CE::NamedVar("N".into())),
        right: Box::new(CE::Lit(
            crate::frontend::core::types::const_data::ConstValue::Int(1),
        )),
    };
    mono.deferred
        .entry("f".to_string())
        .or_default()
        .push(open_term_request(chain));

    // Act —— 10 次开火（对应实例 5..-4）
    for v in (-4..=5).rev() {
        mono.fire_deferred("f", &format!("f(int64::{v})"), &binder_map(v), 1);
    }

    // Assert 1：恰好 8 个实例入队（bound），前 8 次开火成功
    assert_eq!(
        mono.pending_queue.len(),
        8,
        "同一静态调用点最多开火 MAX_OPEN_CHAIN=8 次；实际入队 {}",
        mono.pending_queue.len()
    );
    // Assert 2：入队请求的 q=0 实参已归一化为字面量（代入 + 归一化，不是原样转手）
    let first = mono.pending_queue.front().unwrap();
    assert_eq!(
        first.type_args(),
        vec![MonoType::Literal {
            name: "4".to_string(),
            base_type: Box::new(MonoType::Int(64)),
            value: crate::frontend::core::types::const_data::ConstValue::Int(4),
        }],
        "第 1 次开火应把 N-1 归一化成 int64::4"
    );
    // Assert 3：到界登记（2 次被切：-3、-4 那一层）
    let cutoffs = mono.open_fire_cutoffs();
    assert_eq!(
        cutoffs.len(),
        2,
        "10 次开火 − 8 次上限 = 2 条到界登记；实际: {cutoffs:?}"
    );
    assert!(
        cutoffs
            .iter()
            .all(|c| c.reason == crate::middle::passes::mono::OpenFireCutoffReason::BoundReached),
        "到界登记的原因必须是 BoundReached；实际: {cutoffs:?}"
    );
    assert_eq!(cutoffs[0].container, "f", "登记必须带容器名");
    assert_eq!(cutoffs[0].callee, "identity", "登记必须带 callee 名");
}

/// 代入后仍是开项（容器参数未被本实例钉住）⇒ 不建实例 + 登记 `UnclosedTerm`。
#[test]
fn test_open_chain_unclosed_term_is_not_fired() {
    // Arrange —— 项里引用未映射的 `M`
    use crate::frontend::core::types::const_data::ConstExpr as CE;
    let mut mono = Monomorphizer::new();
    mono.generic_functions
        .insert("identity".to_string(), make_identity_ir());
    mono.deferred
        .entry("f".to_string())
        .or_default()
        .push(open_term_request(CE::NamedVar("M".into())));

    // Act
    mono.fire_deferred("f", "f(int64::5)", &binder_map(5), 1);

    // Assert
    assert!(
        mono.pending_queue.is_empty(),
        "未闭的项不得建实例（不能把开项当闭项入队）"
    );
    let cutoffs = mono.open_fire_cutoffs();
    assert_eq!(cutoffs.len(), 1, "必须登记一条未开火；实际: {cutoffs:?}");
    assert_eq!(
        cutoffs[0].reason,
        crate::middle::passes::mono::OpenFireCutoffReason::UnclosedTerm
    );
}

/// R4=①：代入后**求值失败**（如 `1 / 0`）⇒ 不建请求 + 登记，**不报错**。
#[test]
fn test_open_term_disproved_value_is_not_fired() {
    // Arrange
    use crate::frontend::core::types::const_data::{BinOp as CBinOp, ConstExpr as CE};
    let mut mono = Monomorphizer::new();
    mono.generic_functions
        .insert("identity".to_string(), make_identity_ir());
    let bad = CE::BinOp {
        op: CBinOp::Div,
        left: Box::new(CE::Lit(
            crate::frontend::core::types::const_data::ConstValue::Int(1),
        )),
        right: Box::new(CE::Lit(
            crate::frontend::core::types::const_data::ConstValue::Int(0),
        )),
    };
    mono.deferred
        .entry("f".to_string())
        .or_default()
        .push(open_term_request(bad));

    // Act —— 不 panic、不返回 Err（fire_deferred 无错误通道 = 不报错）
    mono.fire_deferred("f", "f(int64::5)", &binder_map(5), 1);

    // Assert
    assert!(mono.pending_queue.is_empty(), "求值失败不得建请求");
    let cutoffs = mono.open_fire_cutoffs();
    assert_eq!(
        cutoffs[0].reason,
        crate::middle::passes::mono::OpenFireCutoffReason::DisprovedValue,
        "求值失败必须登记 DisprovedValue（R4=①）；实际: {cutoffs:?}"
    );
}

/// 既有 deferred 形态（符号化**类型**实参）不受 T-b 闸限流——闸只圈开项**项位**。
#[test]
fn test_symbolic_type_request_is_not_limited_by_open_chain() {
    // Arrange
    let mut mono = Monomorphizer::new();
    mono.generic_functions
        .insert("identity".to_string(), make_identity_ir());
    let req = InstantiationRequest::new(
        GenericFunctionId::new("identity".to_string(), vec!["T".to_string()]),
        vec![crate::frontend::core::types::mono::GenericArg::Type(
            MonoType::TypeRef(
                Nominal::flat(AsRef::<str>::as_ref(&("T")))
                    .expect("type name must be bare and non-empty"),
            ),
        )],
        Span::default(),
    );
    mono.deferred.entry("f".to_string()).or_default().push(req);

    // Act —— 10 次开火，每次 T 映射到同一具体类型
    for _ in 0..10 {
        let map: std::collections::HashMap<String, MonoType> =
            [("T".to_string(), MonoType::Int(64))].into_iter().collect();
        mono.fire_deferred("f", "f(int64)", &map, 1);
    }

    // Assert：全部入队、零登记（C3 的闸不得改变 C2 之前的语义）
    assert_eq!(
        mono.pending_queue.len(),
        10,
        "符号化类型实参的既有 deferred 路径不得被 T-b 限流"
    );
    assert!(
        mono.open_fire_cutoffs().is_empty(),
        "该路径不应产生任何到界登记；实际: {:?}",
        mono.open_fire_cutoffs()
    );
}
