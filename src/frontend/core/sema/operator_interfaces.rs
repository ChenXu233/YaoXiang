//! RFC-011b: 运算符接口与实现登记表
//!
//! **Layer 0**（运算符 → 接口/方法的固定映射，语言级常量，用户不可改）与
//! **Layer 2**（七个运算符接口的编译器侧声明）在此成文。接口声明以规格
//! 形式注册，经 RFC-011a 既有实例化管线检查（E1095–E1100），通过后与
//! `ImplementationProof` 同步写入**接口实现登记表**（environment.rs，
//! 带类型实参维度——proof 无实参，无法区分同一接口的不同实例化）。
//!
//! **名字与登记分离**（RFC-011b §名字与登记）：运算符查询只看登记表，
//! 不经普通名字解析；本地同名绑定（如 RFC-011 §5.2 的类型级 `Add` 家族）
//! 不影响运算符可用性。
//!
//! 首批七个接口：`Add` `Subtract` `Multiply` `Divide` `Modulo` `Equal`
//! `Index`（算术五接口为三类型参数 `(Self, R, O)`——结果类型 `O` 显式化，
//! 使 `1 + 2.5` 与向量缩放可表达；`Try` 属阶段 2，不在本表）。

use std::collections::HashMap;

use crate::ast::BinOp;
use crate::frontend::core::types::mono::{Shape, StructBody, StructType};
use crate::frontend::core::types::{MonoType, PolyType, TypeVar};
use std::sync::Arc;

use super::environment::{GenericTypeDef, InterfaceImplEntry, TypeEnvironment};
use crate::frontend::core::types::identity::Nominal;

/// 运算符接口规格（Layer 2 声明 + Layer 0 方法名映射）
pub struct OperatorInterfaceSpec {
    pub name: &'static str,
    /// 接口类型形参名，按序；首个恒为 `Self`
    pub params: &'static [&'static str],
    /// 运算符派发到的方法名（Layer 0 固定映射，语言级常量）
    pub method: &'static str,
}

/// 首批七个运算符接口（RFC-011b §Layer 0 映射表）
pub const SPECS: &[OperatorInterfaceSpec] = &[
    OperatorInterfaceSpec {
        name: "Add",
        params: &["Self", "R", "O"],
        method: "add",
    },
    OperatorInterfaceSpec {
        name: "Subtract",
        params: &["Self", "R", "O"],
        method: "subtract",
    },
    OperatorInterfaceSpec {
        name: "Multiply",
        params: &["Self", "R", "O"],
        method: "multiply",
    },
    OperatorInterfaceSpec {
        name: "Divide",
        params: &["Self", "R", "O"],
        method: "divide",
    },
    OperatorInterfaceSpec {
        name: "Modulo",
        params: &["Self", "R", "O"],
        method: "modulo",
    },
    OperatorInterfaceSpec {
        name: "Equal",
        params: &["Self", "R"],
        method: "equal",
    },
    OperatorInterfaceSpec {
        name: "Index",
        params: &["Self", "Key", "Value"],
        method: "index",
    },
];

/// 按名查规格
pub fn spec(name: &str) -> Option<&'static OperatorInterfaceSpec> {
    SPECS.iter().find(|s| s.name == name)
}

/// RFC-011b 阶段 2: `?` 传播接口（四方法，语义按 Rust Try）。
///
/// `e?` 的三件事各有对应成员：`is_failure` 判定成败、`success` 成功侧取
/// 载荷、`residual` 失败侧取错误值；`from_error` 从错误值构造失败值——
/// 跨类型传播（`f()?` 的 T ≠ 外层 U）的桥，无需运行时类型擦除作弊。
/// 与 Rust `Try` trait（branch/residual/from_error + Output）对应，
/// 关联类型 Output 用显式类型参数 `T` 表达（RFC-011a 定案）。
pub const TRY_NAME: &str = "Try";
pub const TRY_METHODS: &[&str] = &["is_failure", "success", "residual", "from_error"];

/// Try 成员签名模板（形参名 `Self`/`T`/`E` 表达，实例化时替换）
pub fn try_member_signature(method: &str) -> MonoType {
    let borrow = |t: MonoType| MonoType::Ref {
        mutable: false,
        inner: Box::new(t),
    };
    let p = |n: &str| {
        MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&(n)))
                .expect("type name must be bare and non-empty"),
        )
    };
    match method {
        "is_failure" => MonoType::Fn {
            params: vec![borrow(p("Self"))],
            return_type: Box::new(MonoType::Bool),
        },
        "success" => MonoType::Fn {
            params: vec![borrow(p("Self"))],
            return_type: Box::new(p("T")),
        },
        "residual" => MonoType::Fn {
            params: vec![borrow(p("Self"))],
            return_type: Box::new(p("E")),
        },
        // 关联函数形态（无接收者）：从错误值构造失败值
        "from_error" => MonoType::Fn {
            params: vec![p("E")],
            return_type: Box::new(p("Self")),
        },
        other => unreachable!("unknown Try member: {other}"),
    }
}

/// 注册 Try 接口（四成员 GenericTypeDef，实例化检查管线用）
pub fn register_try_interface_def(env: &mut TypeEnvironment) {
    let fields: Vec<(String, MonoType)> = TRY_METHODS
        .iter()
        .map(|m| (m.to_string(), try_member_signature(m)))
        .collect();
    let body = MonoType::Struct(empty_struct(TRY_NAME, fields));
    let type_binders: Vec<TypeVar> = (0..3).map(TypeVar::new).collect();
    env.add_generic_type_def(
        TRY_NAME.to_string(),
        GenericTypeDef {
            poly: PolyType::new(type_binders, body),
            type_param_names: vec!["Self".to_string(), "T".to_string(), "E".to_string()],
            type_param_bounds: vec![Vec::new(); 3],
        },
    );
}

/// Try 实例化的成员展开（expand_interface_members 短路用）：
/// 返回四成员的（方法名, 形参替换后签名）
pub fn expand_try_members(args: &[MonoType]) -> Vec<(String, MonoType)> {
    let param_names: [String; 3] = ["Self".to_string(), "T".to_string(), "E".to_string()];
    TRY_METHODS
        .iter()
        .map(|m| {
            let sig = try_member_signature(m);
            let substituted = TypeEnvironment::replace_type_params(&sig, &param_names, args);
            (m.to_string(), substituted)
        })
        .collect()
}

/// Layer 0：算术运算符 → 接口名（比较运算符保留原生指令，不在此表）
pub fn arithmetic_interface(op: &BinOp) -> Option<&'static str> {
    match op {
        BinOp::Add => Some("Add"),
        BinOp::Sub => Some("Subtract"),
        BinOp::Mul => Some("Multiply"),
        BinOp::Div => Some("Divide"),
        BinOp::Mod => Some("Modulo"),
        _ => None,
    }
}

/// Layer 0：`==` / `!=` → 接口名
pub const EQUAL_INTERFACE: &str = "Equal";

/// Layer 0：`[]` → 接口名
pub const INDEX_INTERFACE: &str = "Index";

/// 接口成员签名模板：以接口形参名表达（`Self`/`R`/`O`/`Key`/`Value`），
/// 实例化检查时经 `replace_type_params` 以实参替换。
///
/// - 算术五接口：`add: (self: &Self, other: &R) -> O`
/// - `Equal`：`equal: (self: &Self, other: &R) -> Bool`
/// - `Index`：`index: (self: &Self, key: &Key) -> Value`
pub fn member_signature(spec: &OperatorInterfaceSpec) -> MonoType {
    let borrow = |t: MonoType| MonoType::Ref {
        mutable: false,
        inner: Box::new(t),
    };
    let param = |n: &str| {
        MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&(n)))
                .expect("type name must be bare and non-empty"),
        )
    };
    let params = match spec.name {
        "Equal" => vec![borrow(param("Self")), borrow(param("R"))],
        "Index" => vec![borrow(param("Self")), borrow(param("Key"))],
        _ => vec![borrow(param("Self")), borrow(param("R"))],
    };
    let return_type = match spec.name {
        "Equal" => Box::new(MonoType::Bool),
        "Index" => Box::new(param("Value")),
        _ => Box::new(param("O")),
    };
    MonoType::Fn {
        params,
        return_type,
    }
}

/// 把七个接口注册为泛型类型构造器（接口形态，RFC-011a）。
///
/// 注册进 `generic_type_defs` 后，类型体内 `Add(Point, Point, Point)` 即被
/// `is_interface_application` 识别并进入实例化检查管线；成员展开与签名
/// 校验走本模块规格（`expand_interface_members` 的规格短路），不依赖
/// 用户源码里的接口声明体。
pub fn register_interface_defs(env: &mut TypeEnvironment) {
    for spec in SPECS {
        let body = MonoType::Struct(empty_struct(
            spec.name,
            vec![(spec.method.to_string(), member_signature(spec))],
        ));
        let type_binders = (0..spec.params.len()).map(TypeVar::new).collect();
        env.add_generic_type_def(
            spec.name.to_string(),
            GenericTypeDef {
                poly: PolyType::new(type_binders, body),
                type_param_names: spec.params.iter().map(|s| s.to_string()).collect(),
                type_param_bounds: vec![Vec::new(); spec.params.len()],
            },
        );
    }
}

/// 核心默认登记（native 条目）：基本类型的运算符接口登记，原生指令路径，
/// 无用户方法绑定（运算符代码生成走原生指令，不调用方法）。
///
/// `Add(Int, Float, Float)` 等混合条目是 RFC-011b 三参数 `O` 的直接落点：
/// `1 + 2.5` 经此登记为合法运算，结果 `Float`。
///
/// 注：`List`/`Vec` 等泛型容器的同型运算走 `infer_binary` 白名单快路径，
/// 带泛型实参的 native 登记条目待登记表支持 unify 匹配后再补。
pub fn register_native_entries(env: &mut TypeEnvironment) {
    let int = MonoType::Int(64);
    let float = MonoType::Float(64);
    let string = MonoType::make_string();
    let arithmetic_names = ["Add", "Subtract", "Multiply", "Divide", "Modulo"];
    for name in arithmetic_names {
        let combos: &[&[MonoType]] = if name == "Add" {
            &[
                &[int.clone(), int.clone(), int.clone()],
                &[int.clone(), float.clone(), float.clone()],
                &[float.clone(), int.clone(), float.clone()],
                &[float.clone(), float.clone(), float.clone()],
                &[string.clone(), string.clone(), string.clone()],
            ]
        } else {
            &[
                &[int.clone(), int.clone(), int.clone()],
                &[int.clone(), float.clone(), float.clone()],
                &[float.clone(), int.clone(), float.clone()],
                &[float.clone(), float.clone(), float.clone()],
            ]
        };
        for args in combos {
            env.add_interface_impl(
                name,
                InterfaceImplEntry {
                    impl_type: type_head_name(&args[0]).unwrap_or("Int").to_string(),
                    args: args.to_vec(),
                    methods: vec![spec(name).map(|s| s.method).unwrap_or_default().to_string()],
                    native: true,
                },
            );
        }
    }
    // Equal：基础类型同型比较（Bytes 沿用 trait_data 的排除口径，不登记）
    for lhs in [
        MonoType::Int(64),
        MonoType::Float(64),
        MonoType::Bool,
        MonoType::Char,
        MonoType::make_string(),
    ] {
        env.add_interface_impl(
            EQUAL_INTERFACE,
            InterfaceImplEntry {
                impl_type: type_head_name(&lhs).unwrap_or("Int").to_string(),
                args: vec![lhs.clone(), lhs],
                methods: vec!["equal".to_string()],
                native: true,
            },
        );
    }
}

/// RFC-011b: 运算符派发点（span 键控）。
///
/// typecheck 在 `==`/`!=`（显式 Equal 实例化命中）等位置产出，ir_gen 按
/// span 查表把原生指令替换为 `Call "{type}.{method}"`——与 RFC-011a
/// existential_coercions 同一「span 键表 → IR 注入」模式。
#[derive(Debug, Clone)]
pub struct OperatorDispatch {
    /// 运算符表达式在 AST 中的 span（ir_gen 查表键）
    pub span: crate::util::span::Span,
    /// 接收者类型名（如 "Vec3"）
    pub type_name: String,
    /// 派发方法名（如 "equal"）
    pub method: String,
    /// **IR 最终函数名**：`{module}.{Type}.{method}` 或单文件裸名。
    ///
    /// 由 typecheck 在记录派发点时按接收者**身份**（D-6）定名——IR 生成直接用它，
    /// 不再在 lower 侧按短名二次查表（那等于按名字猜单元）。与 `type_name`/
    /// `method` 的分工：后两者是**归因**口径（W1005 名字组、泛型特化展开），
    /// 本条是**调用名**口径（D-8：必须是 IR 函数表里真实存在的名字）。
    pub dispatch_name: String,
    /// 结果取反（`!=` 派发到 equal 后需 Not）
    pub negate: bool,
    /// **派发调用的结果类型**（`!=` 记录的是取反**之后**的类型）。
    ///
    /// 与 `dispatch_name` 同一个结算点、同一份证据：既然后者已经是「IR 里真实存在
    /// 的那个函数」，前者就是它的返回位——IR 生成按同一记录落 `Call` 的 dst 类型，
    /// 不再对合成调用猜类型。`None` = 该派发点的结果类型未定（如约束形参延迟派发
    /// 之外的未收敛形态）。
    pub result_type: Option<MonoType>,
}

#[derive(Debug, Clone)]
/// `?` 表达式的 Try 结算结果（RFC-011b）：实现类型名 + 成功载荷 + 残余载荷。
///
/// 三个字段出自**同一处**登记表查询（[`query_try_impl`]）：`?` 的值类型是
/// `ok`、失败路径传播的是 `err`。IR 侧无法从接收者类型反推——用户 Try 类型的
/// 载荷位不在类型实参里（如非泛型 sum 类型 `Maybe`），所以这份事实必须随
/// 结算点一起走。
pub struct TryExprInfo {
    /// Try 实现所在类型的**身份**（module + 定义名；`Result` / `Option` / 用户类型）。
    /// IR 据此命名四方法：跨模块同名 Try 类型的调用名按定义模块限定，单文件投影
    /// 为裸名（类型身份口径）。
    pub impl_identity: Nominal,
    /// 成功载荷（`success` 的返回位，也是 `?` 表达式的值类型）
    pub ok_ty: MonoType,
    /// 残余载荷（`residual` 的返回位，失败路径传给 `from_error`）
    pub err_ty: MonoType,
}

/// `?` 表达式结算结果的**收集形态**（`TypeCheckResult.try_expr_impls` 的载体）：
/// span 键控，IR 侧按同一 span 回查实现名与两个载荷位。
pub type TryExprImpls = Vec<(crate::util::span::Span, TryExprInfo)>;

/// 名义头提取：Struct/TypeRef/Generic 取名字；内建标量无名字返回 None。
fn type_head_name(ty: &MonoType) -> Option<&str> {
    match ty {
        MonoType::Struct(s) => Some(s.identity.bare()),
        MonoType::TypeRef(n) => Some(n.bare()),
        MonoType::Generic { name, .. } => Some(name.bare()),
        _ => None,
    }
}

/// 空结构体骨架（StructType 无 Default 派生，显式构造）
///
/// 骨架记录的字段是接口成员（方法签名），**不是构造参数**。旧表示用空的默认值
/// 向量表达「required=0」；单列无法表达长度不匹配，故逐字段写 `has_default`
/// 保持旧 arity 行为（零行为；同命名空间口径，见提交信息的报告）。
fn empty_struct(
    name: &str,
    fields: Vec<(String, MonoType)>,
) -> StructType {
    StructType::new(
        Nominal::flat(AsRef::<str>::as_ref(&(name))).expect("type name must be bare and non-empty"),
        Vec::new(),
        Arc::new(StructBody::new(
            Vec::new(),
            fields
                .into_iter()
                .map(
                    |(fname, fty)| crate::frontend::core::types::mono::StructFieldInfo {
                        name: fname,
                        ty: fty,
                        quantity: None,
                        is_mut: false,
                        has_default: true,
                    },
                )
                .collect(),
            HashMap::new(),
            Vec::new(),
        )),
        Shape::Synthetic,
    )
}

/// 实参相容性判定（stage 1：条目实参均为具体类型，纯结构比较，不动 solver）。
///
/// 名义类型（Struct/TypeRef/Generic）比名字并递归比结构实参——登记侧
/// `TypeRef("Point")` 与查询侧 `Struct(Point)` 表示不同但名义相同视为命中；
/// 内建标量按变体比较（宽度不敏感，`Int(64)` 与 `Int(32)` 同为 Int）。
pub fn args_compatible(
    a: &MonoType,
    b: &MonoType,
) -> bool {
    use MonoType::*;
    match (a, b) {
        (Struct(x), Struct(y)) => x.identity == y.identity,
        (TypeRef(x), TypeRef(y)) => x == y,
        (Struct(x), TypeRef(y)) | (TypeRef(y), Struct(x)) => x.identity == *y,
        (Generic { name: xn, args: xa }, Generic { name: yn, args: ya }) => {
            xn == yn
                && xa.len() == ya.len()
                && xa.iter().zip(ya.iter()).all(|(p, q)| args_compatible(p, q))
        }
        // 名义类型与裸名字（未实例化的查询侧形态）
        (Generic { name: xn, .. }, TypeRef(y)) | (TypeRef(y), Generic { name: xn, .. }) => xn == y,
        (Int(_), Int(_)) | (Float(_), Float(_)) | (Bool, Bool) | (Char, Char) => true,
        (Void, Void) | (Never, Never) => true,
        (
            Ref {
                mutable: m1,
                inner: i1,
            },
            Ref {
                mutable: m2,
                inner: i2,
            },
        ) => m1 == m2 && args_compatible(i1, i2),
        (
            Fn {
                params: p1,
                return_type: r1,
            },
            Fn {
                params: p2,
                return_type: r2,
            },
        ) => {
            p1.len() == p2.len()
                && p1.iter().zip(p2.iter()).all(|(x, y)| args_compatible(x, y))
                && args_compatible(r1, r2)
        }
        _ => a == b,
    }
}

/// `?` 的 Try 实现查询（RFC-011b 阶段 2 定案：`?` 接口驱动）。
///
/// 按 scrutinee 类型名在登记表找 Try 条目（Self 位名义相同），抽象条目
/// （Self 形态的实参是声明类型参数，如 `Try(Result(T, E), T, E)`）按
/// scrutinee 实参做结构对齐实例化。返回 (成功载荷 T, 失败残余 E)。
pub fn query_try_impl(
    registry: &HashMap<String, Vec<InterfaceImplEntry>>,
    scrutinee: &MonoType,
) -> Option<(String, MonoType, MonoType)> {
    let impl_name: &str = match scrutinee {
        MonoType::Generic { name, .. } => name.as_str(),
        MonoType::Struct(s) => s.identity.as_str(),
        MonoType::TypeRef(n) => n.as_str(),
        _ => return None,
    };
    let entry = registry
        .get(TRY_NAME)?
        .iter()
        .find(|e| e.impl_type == impl_name)?;
    if entry.args.len() != 3 {
        return None;
    }
    // Self 形态与 scrutinee 结构对齐：TypeRef 位逐一绑定 scrutinee 实参
    //（`Result(T, E)` vs `Result(Int, String)` → T:=Int, E:=String）；
    // 具体条目（非泛型用户类型）无位可绑，T/E 即实参原值。
    let mut subst = HashMap::new();
    bind_pattern_args(&entry.args[0], scrutinee, &mut subst);
    let t = entry.args[1].substitute(&subst);
    let e = entry.args[2].substitute(&subst);
    Some((impl_name.to_string(), t, e))
}

/// Self 形态与 scrutinee 的结构对齐：形状同处（Generic 位、Ref 内层、
/// 字段位）逐点把形态侧 TypeRef 绑到 scrutinee 侧实参。
fn bind_pattern_args(
    shape: &MonoType,
    actual: &MonoType,
    subst: &mut HashMap<String, MonoType>,
) {
    match (shape, actual) {
        (MonoType::TypeRef(n), actual) => {
            subst.insert(n.clone().bare().to_string(), actual.clone());
        }
        (
            MonoType::Generic { args, .. },
            MonoType::Generic {
                args: actual_args, ..
            },
        ) => {
            for (s, a) in args.iter().zip(actual_args.iter()) {
                bind_pattern_args(s, a, subst);
            }
        }
        (MonoType::Ref { inner, .. }, _) => bind_pattern_args(inner, actual, subst),
        (MonoType::Struct(s), MonoType::Struct(sa)) => {
            // v4 r1：模板侧与 scrutinee 侧**都是实例** ⇒ 按 args 逐位绑定
            //（模板形参通常就摆在实参位，如 `Index(Box(T), Int, T)`）；
            // 否则退回字段结构对齐（定义体/匿名记录的形参在字段里）。
            if s.is_instance() && sa.is_instance() {
                for (shape_arg, actual_arg) in s.args.iter().zip(sa.args.iter()) {
                    bind_pattern_args(shape_arg, actual_arg, subst);
                }
            } else {
                for (sf, af) in s
                    .instantiated_fields()
                    .iter()
                    .zip(sa.instantiated_fields().iter())
                {
                    bind_pattern_args(&sf.ty, &af.ty, subst);
                }
            }
        }
        _ => {}
    }
}

/// RFC-010b/011b：运算符接口**模板查询**——泛型类型体的接口实例化
///（`Index(Box(T), Int, T)`，实参引用声明参数）注册为模板条目（TypeRef
/// 形参原样保留），查询时按 scrutinee 结构对齐绑定形参（T:=Int）后整组
/// 替换。具体实参条目走原查询，行为不变。
///
/// `solver` 用于裸 Struct 形态 scrutinee（构造器/注解的代入产物）的
/// Self 形状实例化 unify 绑参。
pub fn query_operator_template(
    registry: &HashMap<String, Vec<InterfaceImplEntry>>,
    generic_type_defs: &HashMap<Nominal, GenericTypeDef>,
    solver: &mut crate::frontend::core::types::solver::TypeConstraintSolver,
    interface: &str,
    prefix: &[MonoType],
) -> Option<(InterfaceImplEntry, Vec<MonoType>)> {
    // 常规查询优先（具体条目，语义不变）
    if let Some((e, rem)) = query_prefix(registry, interface, prefix) {
        return Some((e.clone(), rem));
    }
    let entries = registry.get(interface)?.clone();
    for e in entries {
        if e.args.is_empty() || e.args.len() <= prefix.len() || prefix.is_empty() {
            continue;
        }
        let Some(subst) = bind_template_self(generic_type_defs, solver, &e.args[0], &prefix[0])
        else {
            continue;
        };
        let bound: Vec<MonoType> = e.args.iter().map(|a| a.substitute(&subst)).collect();
        // Self 位已由形状对齐验证；校验剩余前缀位（Key 等）
        if bound[1..prefix.len()]
            .iter()
            .zip(prefix[1..].iter())
            .all(|(x, y)| args_compatible(x, y))
        {
            let remaining = bound[prefix.len()..].to_vec();
            return Some((e, remaining));
        }
    }
    None
}

/// 全实参模板查询（Equal 的 `[Self, R]` 形态）：绑定后全位校验
///（Self 位跳过——已由形状对齐验证）。
pub fn query_exact_template(
    registry: &HashMap<String, Vec<InterfaceImplEntry>>,
    generic_type_defs: &HashMap<Nominal, GenericTypeDef>,
    solver: &mut crate::frontend::core::types::solver::TypeConstraintSolver,
    interface: &str,
    prefix: &[MonoType],
) -> Option<InterfaceImplEntry> {
    if let Some(hit) = query_exact(registry, interface, prefix) {
        return Some(hit.clone());
    }
    let entries = registry.get(interface)?.clone();
    for e in entries {
        if e.args.len() != prefix.len() || prefix.is_empty() {
            continue;
        }
        let Some(subst) = bind_template_self(generic_type_defs, solver, &e.args[0], &prefix[0])
        else {
            continue;
        };
        let bound: Vec<MonoType> = e.args.iter().map(|a| a.substitute(&subst)).collect();
        if bound[1..]
            .iter()
            .zip(prefix[1..].iter())
            .all(|(x, y)| args_compatible(x, y))
        {
            return Some(e);
        }
    }
    None
}

/// 模板 Self 形状与 scrutinee 的对齐绑定：返回形参名→实参。
/// 两种 scrutinee 形态：Generic（同形按位绑定）、裸 Struct（构造器/注解
/// 的代入产物——实例化 Self 形状后 Struct-unify 绑参）。
fn bind_template_self(
    generic_type_defs: &HashMap<Nominal, GenericTypeDef>,
    solver: &mut crate::frontend::core::types::solver::TypeConstraintSolver,
    self_shape: &MonoType,
    scrutinee: &MonoType,
) -> Option<HashMap<String, MonoType>> {
    use crate::frontend::core::sema::TypeEnvironment;
    let MonoType::Generic { name, args } = self_shape else {
        return None;
    };
    let def = generic_type_defs.get(name)?.clone();
    let mut subst: HashMap<String, MonoType> = HashMap::new();
    match scrutinee {
        MonoType::Generic { name: n2, args: a2 } if n2 == name && a2.len() == args.len() => {
            for (shape_arg, actual) in args.iter().zip(a2.iter()) {
                if let MonoType::TypeRef(pn) = shape_arg {
                    subst.insert(pn.clone().bare().to_string(), actual.clone());
                }
            }
        }
        _ => {
            let fresh: Vec<MonoType> = args.iter().map(|_| solver.new_var()).collect();
            // 3.4.1：本路径 fresh TypeVar 实参被 Layer 1 拒绝（非字面量），
            // 带 const binder 的 def 在此返回 None 走 fallback——既有行为，
            // 不会触发 Unproven 事实；此处只需实例化后的类型。
            let inst = TypeEnvironment::instantiate_generic_type(&def, &fresh)
                .ok()?
                .ty;
            let mut p0 = scrutinee.clone();
            while let MonoType::Ref { inner, .. } = p0 {
                p0 = *inner;
            }
            if solver.unify(&inst, &p0).is_err() {
                return None;
            }
            for (shape_arg, fv) in args.iter().zip(fresh.iter()) {
                if let MonoType::TypeRef(pn) = shape_arg {
                    subst.insert(pn.clone().bare().to_string(), solver.resolve_type(fv));
                }
            }
        }
    }
    if subst.is_empty() {
        None
    } else {
        Some(subst)
    }
}

/// 约束方法派发的**最终 IR 名**：类型的身份投影。
///
/// 用户类型从名义头取 (module, 定义名) 直接投影成 `{module}.{Type}.{method}`
/// （单文件 module="" 即 `Type.method`，与既有 IR 名逐字相同）；原语/内建
/// 无名义身份，沿用 `operator_type_display` 的规范名 + 方法名（FFI 背书名）。
/// 类型定义模块与泛型函数定义模块**不同**时同样正确——模块取自类型身份，
/// 不取自泛型函数的所属单元（E1106 成因 B）。
pub fn operator_method_dispatch_name(
    concrete: &MonoType,
    method: &str,
) -> String {
    let mut cur = concrete;
    while let MonoType::Ref { inner, .. } = cur {
        cur = inner;
    }
    let identity = match cur {
        MonoType::Struct(s) => Some(&s.identity),
        MonoType::Enum(e) => Some(&e.name),
        MonoType::Generic { name, .. } => Some(name),
        MonoType::TypeRef(name) => Some(name),
        _ => None,
    };
    match identity {
        Some(nominal) if !nominal.module().is_empty() => {
            crate::frontend::core::types::identity::DefPath::method(
                nominal.module(),
                nominal.bare(),
                method,
            )
            .project()
        }
        _ => format!("{}.{}", operator_type_display(concrete), method),
    }
}

/// 约束泛型运算符派发的具体类型显示名（mono 改写 `T.add` → `Vec3.add` /
/// `Int.add` 与 E1106 诊断共用）：原语用规范大写名（与 FFI 背书条目一致），
/// 用户类型用名义名。
///
/// Ref 形态实参剥到底类型（#512）：`sum(&a, &b)`（a/b: Vec3）实例化时
/// T 解出 `Ref{inner: Vec3}`，而方法/背书登记名一律按**底类型**（`Vec3.add`
/// 的接收者形态 `self: &Vec3` 是参数形态，不是登记名；原生条目同为
/// Int/Float/String/Bool/Char）——合并函数表里不存在 `&Type.add` 键，
/// 剥 Ref 只会把「找不到」变「找到」，不存在反向吞掉合法派发名的形态。
pub fn operator_type_display(ty: &MonoType) -> String {
    // 递归剥 Ref 链（`&mut &T` 等嵌套借用同底类型口径）
    let mut cur = ty;
    while let MonoType::Ref { inner, .. } = cur {
        cur = inner;
    }
    let tn = cur.type_name();
    match tn.as_str() {
        "int64" => "Int".to_string(),
        "float64" => "Float".to_string(),
        "string" => "String".to_string(),
        "bool" => "Bool".to_string(),
        _ => tn,
    }
}

/// 全实参查询：命中返回条目（如 `Equal` 的 `[Self, R]` 查询）。
pub fn query_exact<'e>(
    registry: &'e HashMap<String, Vec<InterfaceImplEntry>>,
    interface: &str,
    args: &[MonoType],
) -> Option<&'e InterfaceImplEntry> {
    registry.get(interface)?.iter().find(|e| {
        e.args.len() == args.len()
            && e.args
                .iter()
                .zip(args.iter())
                .all(|(x, y)| args_compatible(x, y))
    })
}

/// 前缀查询：以实参前缀匹配，返回（条目, 剩余实参）。
/// 算术接口 `Add(L, R, ?)` 以前缀 `[L, R]` 查询，余参即结果类型 `O`；
/// `Index(Self, Key, ?)` 同理，余参为 `Value`。
pub fn query_prefix<'e>(
    registry: &'e HashMap<String, Vec<InterfaceImplEntry>>,
    interface: &str,
    prefix: &[MonoType],
) -> Option<(&'e InterfaceImplEntry, Vec<MonoType>)> {
    let entry = registry.get(interface)?.iter().find(|e| {
        e.args.len() > prefix.len()
            && e.args
                .iter()
                .zip(prefix.iter())
                .all(|(x, y)| args_compatible(x, y))
    })?;
    let remaining = entry.args[prefix.len()..].to_vec();
    Some((entry, remaining))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry_with_natives() -> TypeEnvironment {
        let mut env = TypeEnvironment::new();
        register_interface_defs(&mut env);
        register_native_entries(&mut env);
        env
    }

    #[test]
    fn native_arithmetic_matrix_queryable() {
        let env = registry_with_natives();
        let r = &env.interface_impl_registry;

        // 同型
        let (e, o) = query_prefix(r, "Add", &[MonoType::Int(64), MonoType::Int(64)]).unwrap();
        assert!(e.native);
        assert_eq!(o, vec![MonoType::Int(64)]);

        // 混合：结果恒 Float（O 显式）
        let (_, o) = query_prefix(r, "Add", &[MonoType::Int(64), MonoType::Float(64)]).unwrap();
        assert_eq!(o, vec![MonoType::Float(64)]);
        let (_, o) =
            query_prefix(r, "Multiply", &[MonoType::Float(64), MonoType::Int(64)]).unwrap();
        assert_eq!(o, vec![MonoType::Float(64)]);

        // 字符串拼接
        let (_, o) = query_prefix(
            r,
            "Add",
            &[MonoType::make_string(), MonoType::make_string()],
        )
        .unwrap();
        assert_eq!(o, vec![MonoType::make_string()]);

        // 未登记组合
        assert!(query_prefix(r, "Add", &[MonoType::make_string(), MonoType::Int(64)]).is_none());
        assert!(query_prefix(
            r,
            "Subtract",
            &[MonoType::make_string(), MonoType::make_string()]
        )
        .is_none());
    }

    #[test]
    fn nominal_entries_match_across_representations() {
        // 登记侧 TypeRef("Point") 与查询侧 Struct(Point) 名义相同应命中
        let point_struct = MonoType::Struct(empty_struct("Point", Vec::new()));
        assert!(args_compatible(
            &MonoType::TypeRef(
                Nominal::flat(AsRef::<str>::as_ref(&("Point")))
                    .expect("type name must be bare and non-empty")
            ),
            &point_struct
        ));
        // Generic 递归：List(Int) vs List(Int)
        let li = |t: MonoType| MonoType::Generic {
            name: Nominal::flat(AsRef::<str>::as_ref(&("List")))
                .expect("type name must be bare and non-empty"),
            args: vec![t],
        };
        assert!(args_compatible(
            &li(MonoType::TypeRef(
                Nominal::flat(AsRef::<str>::as_ref(&("Point")))
                    .expect("type name must be bare and non-empty")
            )),
            &li(point_struct),
        ));
        // 名字不同不命中
        assert!(!args_compatible(
            &MonoType::TypeRef(
                Nominal::flat(AsRef::<str>::as_ref(&("Point")))
                    .expect("type name must be bare and non-empty")
            ),
            &MonoType::TypeRef(
                Nominal::flat(AsRef::<str>::as_ref(&("Vec")))
                    .expect("type name must be bare and non-empty")
            ),
        ));
    }

    #[test]
    fn interface_defs_registered_for_routing() {
        let env = registry_with_natives();
        for name in [
            "Add", "Subtract", "Multiply", "Divide", "Modulo", "Equal", "Index",
        ] {
            assert!(env.has_generic_def(name), "{name} 应注册为接口构造器");
        }
    }
}
