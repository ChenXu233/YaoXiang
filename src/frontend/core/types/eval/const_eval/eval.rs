//! Const 泛型求值器：`ConstGenericEval`、`ConstFunction` 与类型位求值入口。
//!
//! 职责边界见 `const_eval` 父模块的模块文档；本文件只放这一类。

use super::*;
use crate::frontend::core::types::MonoType;

/// 默认最大递归深度
const DEFAULT_MAX_CONST_EVAL_DEPTH: usize = 256;

/// Const泛型求值器
#[derive(Debug, Clone)]
pub struct ConstGenericEval {
    /// 函数定义
    functions: HashMap<String, ConstFunction>,

    /// 变量绑定
    bindings: HashMap<String, ConstValue>,

    /// 当前递归深度
    current_depth: usize,

    /// 最大递归深度
    max_depth: usize,
}

impl Default for ConstGenericEval {
    fn default() -> Self {
        Self::new()
    }
}

impl ConstGenericEval {
    /// 创建新的求值器
    pub fn new() -> Self {
        Self {
            functions: HashMap::new(),
            bindings: HashMap::new(),
            current_depth: 0,
            max_depth: DEFAULT_MAX_CONST_EVAL_DEPTH,
        }
    }

    /// 注册Const函数
    pub fn register_function(
        &mut self,
        name: String,
        func: ConstFunction,
    ) {
        self.functions.insert(name, func);
    }

    /// 绑定变量
    pub fn bind_var(
        &mut self,
        name: String,
        value: ConstValue,
    ) {
        self.bindings.insert(name, value);
    }

    /// 设置最大递归深度
    pub fn set_max_depth(
        &mut self,
        max_depth: usize,
    ) {
        self.max_depth = max_depth;
    }

    /// 求值Const表达式
    pub fn eval(
        &self,
        expr: &crate::frontend::core::types::const_data::ConstExpr,
    ) -> Result<ConstValue, Diagnostic> {
        use crate::frontend::core::types::const_data::ConstExpr as CE;
        match expr {
            CE::Lit(v) => Ok(v.clone()),
            CE::Var(cv) => self.bindings.get(&cv.to_string()).cloned().ok_or_else(|| {
                ErrorCodeDefinition::const_eval_failed(&format!("Undefined variable: {}", cv))
                    .build()
            }),
            CE::NamedVar(name) => self.bindings.get(name).cloned().ok_or_else(|| {
                ErrorCodeDefinition::const_eval_failed(&format!("Undefined variable: {}", name))
                    .build()
            }),
            CE::BinOp { op, left, right } => {
                let l = self.eval(left)?;
                let r = self.eval(right)?;
                self.eval_binop(*op, l, r)
            }
            CE::UnOp { op, expr } => {
                let v = self.eval(expr)?;
                self.eval_unop(*op, v)
            }
            CE::Call { func, args } => self.eval_call(func, args),
            CE::If {
                condition,
                then_branch,
                else_branch,
            } => match self.eval(condition)? {
                ConstValue::Bool(true) => self.eval(then_branch),
                ConstValue::Bool(false) => self.eval(else_branch),
                _ => Err(
                    ErrorCodeDefinition::const_eval_failed("Condition must be a boolean").build(),
                ),
            },
            CE::Range { .. } => Err(ErrorCodeDefinition::const_eval_failed(
                "Range cannot be evaluated as a scalar constraint",
            )
            .build()),
            // RFC-027 §14.5：证据字段路径不是运行期/常量值项。不得查 bindings 当 NamedVar。
            CE::FieldPath { .. } => Err(ErrorCodeDefinition::const_eval_failed(
                "evidence field path cannot be evaluated as a constant value",
            )
            .build()),
        }
    }

    /// 求值二元运算
    fn eval_binop(
        &self,
        op: crate::frontend::core::types::const_data::BinOp,
        left: ConstValue,
        right: ConstValue,
    ) -> Result<ConstValue, Diagnostic> {
        use crate::frontend::core::types::const_data::BinOp;
        match (op, &left, &right) {
            // 整数运算
            (BinOp::Add, ConstValue::Int(a), ConstValue::Int(b)) => {
                Ok(ConstValue::Int(a.saturating_add(*b)))
            }
            (BinOp::Sub, ConstValue::Int(a), ConstValue::Int(b)) => {
                Ok(ConstValue::Int(a.saturating_sub(*b)))
            }
            (BinOp::Mul, ConstValue::Int(a), ConstValue::Int(b)) => {
                Ok(ConstValue::Int(a.saturating_mul(*b)))
            }
            (BinOp::Div, ConstValue::Int(a), ConstValue::Int(b)) => {
                if *b == 0 {
                    Err(ErrorCodeDefinition::const_division_by_zero().build())
                } else {
                    Ok(ConstValue::Int(a.saturating_div(*b)))
                }
            }
            (BinOp::Mod, ConstValue::Int(a), ConstValue::Int(b)) => {
                if *b == 0 {
                    Err(ErrorCodeDefinition::const_division_by_zero().build())
                } else {
                    // RFC-011b：`%` floor 取模（共享实现，见 util::arith）
                    crate::util::arith::floor_mod_signed(*a, *b)
                        .map(ConstValue::Int)
                        .ok_or_else(|| ErrorCodeDefinition::const_division_by_zero().build())
                }
            }

            // 浮点数运算（仅限加法和乘法，保持编译期可确定性）
            (BinOp::Add, ConstValue::Float(a), ConstValue::Float(b)) => {
                Ok(ConstValue::Float(*a + *b))
            }
            (BinOp::Mul, ConstValue::Float(a), ConstValue::Float(b)) => {
                Ok(ConstValue::Float(*a * *b))
            }

            // 位运算（仅限整数）
            (BinOp::BitAnd, ConstValue::Int(a), ConstValue::Int(b)) => Ok(ConstValue::Int(a & b)),
            (BinOp::BitOr, ConstValue::Int(a), ConstValue::Int(b)) => Ok(ConstValue::Int(a | b)),
            (BinOp::BitXor, ConstValue::Int(a), ConstValue::Int(b)) => Ok(ConstValue::Int(a ^ b)),
            (BinOp::Shl, ConstValue::Int(a), ConstValue::Int(b)) => {
                // 检查移位是否超出范围
                if *b < 0 || *b >= 128 {
                    Err(ErrorCodeDefinition::const_overflow().build())
                } else {
                    // #271 #7：checked_shl 失败（b >= 64 时 i64 溢出）不再静默归零
                    a.checked_shl(*b as u32)
                        .map(ConstValue::Int)
                        .ok_or_else(|| ErrorCodeDefinition::const_overflow().build())
                }
            }
            (BinOp::Shr, ConstValue::Int(a), ConstValue::Int(b)) => {
                if *b < 0 || *b >= 128 {
                    Err(ErrorCodeDefinition::const_overflow().build())
                } else {
                    a.checked_shr(*b as u32)
                        .map(ConstValue::Int)
                        .ok_or_else(|| ErrorCodeDefinition::const_overflow().build())
                }
            }

            // 比较运算（整数）
            (BinOp::Eq, _, _) => Ok(ConstValue::Bool(left == right)),
            (BinOp::Ne, _, _) => Ok(ConstValue::Bool(left != right)),
            (BinOp::Lt, ConstValue::Int(a), ConstValue::Int(b)) => Ok(ConstValue::Bool(a < b)),
            (BinOp::Gt, ConstValue::Int(a), ConstValue::Int(b)) => Ok(ConstValue::Bool(a > b)),
            (BinOp::Le, ConstValue::Int(a), ConstValue::Int(b)) => Ok(ConstValue::Bool(a <= b)),
            (BinOp::Ge, ConstValue::Int(a), ConstValue::Int(b)) => Ok(ConstValue::Bool(a >= b)),
            // 比较运算（浮点数）
            (BinOp::Lt, ConstValue::Float(a), ConstValue::Float(b)) => Ok(ConstValue::Bool(a < b)),
            (BinOp::Gt, ConstValue::Float(a), ConstValue::Float(b)) => Ok(ConstValue::Bool(a > b)),
            (BinOp::Le, ConstValue::Float(a), ConstValue::Float(b)) => Ok(ConstValue::Bool(a <= b)),
            (BinOp::Ge, ConstValue::Float(a), ConstValue::Float(b)) => Ok(ConstValue::Bool(a >= b)),

            _ => Err(ErrorCodeDefinition::const_eval_failed(&format!(
                "Unsupported operation: {:?} for {:?} and {:?}",
                op, left, right
            ))
            .build()),
        }
    }

    /// 求值一元运算
    fn eval_unop(
        &self,
        op: crate::frontend::core::types::const_data::UnOp,
        value: ConstValue,
    ) -> Result<ConstValue, Diagnostic> {
        use crate::frontend::core::types::const_data::UnOp;
        match (op, &value) {
            // #507：i128 裸取负在 `n = i128::MIN` 时 panic（saturating 链可
            // 精确构造 MIN：`0 - i128::MAX - 1`，实测探针 p10 exit 101）——
            // 走 checked_neg 报 const_overflow（与上方 Shl/Shr 的求值溢出
            // 同通道），编译器不再崩。
            (UnOp::Neg, ConstValue::Int(n)) => n
                .checked_neg()
                .map(ConstValue::Int)
                .ok_or_else(|| ErrorCodeDefinition::const_overflow().build()),
            (UnOp::Not, ConstValue::Bool(b)) => Ok(ConstValue::Bool(!*b)),
            (UnOp::BitNot, ConstValue::Int(n)) => Ok(ConstValue::Int(!*n)),
            (UnOp::Pos, ConstValue::Int(n)) => Ok(ConstValue::Int(*n)),
            _ => Err(ErrorCodeDefinition::const_eval_failed(&format!(
                "Unsupported unary operation: {:?} for {:?}",
                op, value
            ))
            .build()),
        }
    }

    /// 求值函数调用
    fn eval_call(
        &self,
        name: &str,
        args: &[crate::frontend::core::types::const_data::ConstExpr],
    ) -> Result<ConstValue, Diagnostic> {
        // 查找内置函数
        if let Some(result) = self.eval_builtin(name, args) {
            return result;
        }

        // 查找用户定义函数
        if let Some(func) = self.functions.get(name) {
            return self.eval_function_call(func, args);
        }

        Err(
            ErrorCodeDefinition::const_eval_failed(&format!("Undefined function: {}", name))
                .build(),
        )
    }

    /// 求值内置函数
    fn eval_builtin(
        &self,
        name: &str,
        args: &[crate::frontend::core::types::const_data::ConstExpr],
    ) -> Option<Result<ConstValue, Diagnostic>> {
        match name {
            "abs" => {
                if let Ok(ConstValue::Int(n)) = self.eval(&args[0]) {
                    Some(Ok(ConstValue::Int(n.abs())))
                } else {
                    None
                }
            }
            "min" => match (self.eval(&args[0]), self.eval(&args[1])) {
                (Ok(ConstValue::Int(x)), Ok(ConstValue::Int(y))) => {
                    Some(Ok(ConstValue::Int(x.min(y))))
                }
                _ => None,
            },
            "max" => match (self.eval(&args[0]), self.eval(&args[1])) {
                (Ok(ConstValue::Int(x)), Ok(ConstValue::Int(y))) => {
                    Some(Ok(ConstValue::Int(x.max(y))))
                }
                _ => None,
            },
            "sizeof" => {
                // 期望参数是类型名称字符串
                let type_name = match args.first() {
                    Some(crate::frontend::core::types::const_data::ConstExpr::NamedVar(name)) => {
                        name.as_str()
                    }
                    _ => {
                        return Some(Err(ErrorCodeDefinition::const_eval_failed(
                            "sizeof expects a type name",
                        )
                        .build()))
                    }
                };

                // 基础类型大小表（只收内置名，且**不是**内置名的清单——
                // 清单在 `MonoType::from_builtin_name`；本表不覆盖的名字一律报
                // Unknown type，不猜大小）。
                //
                // 此前有 `"Uint"` 臂：它不是内置类型名（`MonoType` 无无符号变体），
                // 留着等于让 `sizeof(Uint)` 对一个任何类型标注都写不出的名字返回
                // 8 字节——静默给错答案。无符号语义按 SPEC §2.1 用 `Int` 加下界约定。
                let size = match type_name {
                    "Void" | "()" => 0,
                    "Never" => 0,
                    "Bool" => 1,
                    "Char" => 4,
                    "Int" | "Float" | "String" => 8,
                    _ => {
                        return Some(Err(ErrorCodeDefinition::const_eval_failed(&format!(
                            "Unknown type: {}",
                            type_name
                        ))
                        .build()))
                    }
                };
                Some(Ok(ConstValue::Int(size as i128)))
            }
            // RFC-011: compile_time - 检查表达式是否可以在编译期求值
            "compile_time" => {
                // compile_time() 总是返回 true（表示可以在编译期求值）
                Some(Ok(ConstValue::Bool(true)))
            }
            _ => None,
        }
    }

    /// 求值用户函数调用
    fn eval_function_call(
        &self,
        func: &ConstFunction,
        args: &[crate::frontend::core::types::const_data::ConstExpr],
    ) -> Result<ConstValue, Diagnostic> {
        if args.len() != func.params.len() {
            return Err(ErrorCodeDefinition::const_eval_failed(&format!(
                "Function {} expects {} arguments, got {}",
                func.name,
                func.params.len(),
                args.len()
            ))
            .build());
        }

        if self.current_depth >= self.max_depth {
            return Err(ErrorCodeDefinition::const_recursion_too_deep(self.max_depth).build());
        }

        // 创建新的作用域，递归深度 +1
        let mut eval = self.clone();
        eval.current_depth += 1;
        for (param, arg) in func.params.iter().zip(args.iter()) {
            let value = eval.eval(arg)?;
            eval.bind_var(param.clone(), value);
        }

        eval.eval(&func.body)
    }
}

/// Const函数定义
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConstFunction {
    /// 函数名称
    pub name: String,

    /// 参数列表
    pub params: Vec<String>,

    /// 函数体
    pub body: crate::frontend::core::types::const_data::ConstExpr,
}

impl ConstFunction {
    /// 创建新的Const函数
    pub fn new(
        name: String,
        params: Vec<String>,
        body: crate::frontend::core::types::const_data::ConstExpr,
    ) -> Self {
        Self { name, params, body }
    }
}

/// 类型位的**预定义常量函数应用**求值（SPEC `type-system.md` §7.1 的规范示例）。
///
/// 规范里写得很直白：
///
/// ```text
/// arr: Measure(Int, factorial(5))   // 编译器在编译期计算 factorial(5) = 120
/// ```
///
/// 但类型位把 `factorial(5)` 先解析成 `Generic { name: factorial, args: [Literal 5] }`
/// ——与 `Array(Int, N)` **同一个 AST 形态**，转换层没有语义信息区分「类型构造器应用」
/// 与「常量函数应用」。本函数是这条判据的**唯一**补救点：
///
/// - 名字登记为常量函数（`TypeEnvironment::const_functions`，今天 = 内建 `factorial`
///   / `fibonacci`）且每个实参都已求值成字面量项 ⇒ 编译期求值，落 `Literal`；
/// - 任一条件不满足 ⇒ **原样返回**。求值不了是「此刻算不出」，由判等层按 RFC-027
///   §12.2 决定报什么（`Unproven` 不得渲染成「不等」），本函数不猜。
pub fn evaluate_const_call_in_type_position(
    ty: &MonoType,
    functions: &std::collections::HashMap<String, ConstFunction>,
) -> MonoType {
    use crate::frontend::core::types::const_data::ConstExpr;
    match ty {
        MonoType::Generic { name, args } => {
            // 实参先归约（内→外），再判本层是否常量函数应用。
            let args: Vec<MonoType> = args
                .iter()
                .map(|arg| evaluate_const_call_in_type_position(arg, functions))
                .collect();
            if functions.contains_key(name.bare()) {
                let terms: Option<Vec<ConstExpr>> = args
                    .iter()
                    .map(|arg| match arg {
                        MonoType::Literal { value, .. } => Some(ConstExpr::Lit(value.clone())),
                        _ => None,
                    })
                    .collect();
                if let Some(terms) = terms {
                    let mut evaluator = ConstGenericEval::new();
                    for (name, function) in functions {
                        evaluator.register_function(name.clone(), function.clone());
                    }
                    let call = ConstExpr::Call {
                        func: name.bare().to_string(),
                        args: terms,
                    };
                    if let Ok(value) = evaluator.eval(&call) {
                        if let Some(literal) = MonoType::literal_of_value(&value) {
                            return literal;
                        }
                    }
                }
            }
            MonoType::Generic {
                name: name.clone(),
                args,
            }
        }
        MonoType::Fn {
            params,
            return_type,
        } => MonoType::Fn {
            params: params
                .iter()
                .map(|param| evaluate_const_call_in_type_position(param, functions))
                .collect(),
            return_type: Box::new(evaluate_const_call_in_type_position(return_type, functions)),
        },
        MonoType::Ref { mutable, inner } => MonoType::Ref {
            mutable: *mutable,
            inner: Box::new(evaluate_const_call_in_type_position(inner, functions)),
        },
        MonoType::Refined { base, constraint } => MonoType::Refined {
            base: Box::new(evaluate_const_call_in_type_position(base, functions)),
            constraint: constraint.clone(),
        },
        _ => ty.clone(),
    }
}
/// 预定义的Const函数
pub mod functions {
    use crate::frontend::core::types::const_data::{BinOp, ConstExpr as CE, ConstValue};

    /// Factorial 函数
    pub fn factorial() -> super::ConstFunction {
        super::ConstFunction::new(
            "factorial".to_string(),
            vec!["n".to_string()],
            CE::If {
                condition: Box::new(CE::BinOp {
                    op: BinOp::Le,
                    left: Box::new(CE::NamedVar("n".to_string())),
                    right: Box::new(CE::Lit(ConstValue::Int(1))),
                }),
                then_branch: Box::new(CE::Lit(ConstValue::Int(1))),
                else_branch: Box::new(CE::BinOp {
                    op: BinOp::Mul,
                    left: Box::new(CE::NamedVar("n".to_string())),
                    right: Box::new(CE::Call {
                        func: "factorial".to_string(),
                        args: vec![CE::BinOp {
                            op: BinOp::Sub,
                            left: Box::new(CE::NamedVar("n".to_string())),
                            right: Box::new(CE::Lit(ConstValue::Int(1))),
                        }],
                    }),
                }),
            },
        )
    }

    /// Fibonacci 函数
    pub fn fibonacci() -> super::ConstFunction {
        super::ConstFunction::new(
            "fibonacci".to_string(),
            vec!["n".to_string()],
            CE::If {
                condition: Box::new(CE::BinOp {
                    op: BinOp::Le,
                    left: Box::new(CE::NamedVar("n".to_string())),
                    right: Box::new(CE::Lit(ConstValue::Int(1))),
                }),
                then_branch: Box::new(CE::NamedVar("n".to_string())),
                else_branch: Box::new(CE::BinOp {
                    op: BinOp::Add,
                    left: Box::new(CE::Call {
                        func: "fibonacci".to_string(),
                        args: vec![CE::BinOp {
                            op: BinOp::Sub,
                            left: Box::new(CE::NamedVar("n".to_string())),
                            right: Box::new(CE::Lit(ConstValue::Int(1))),
                        }],
                    }),
                    right: Box::new(CE::Call {
                        func: "fibonacci".to_string(),
                        args: vec![CE::BinOp {
                            op: BinOp::Sub,
                            left: Box::new(CE::NamedVar("n".to_string())),
                            right: Box::new(CE::Lit(ConstValue::Int(2))),
                        }],
                    }),
                }),
            },
        )
    }
}
