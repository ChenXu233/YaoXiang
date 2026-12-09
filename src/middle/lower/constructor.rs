//! 结构体构造器的 IR 合成（唯一实现）。
//!
//! 来源是 IR 原生的 TypeDeclBody：按声明序取字段，用 runtime_field_index
//! 跳过 witness（q=0）字段，生成 Load(Arg) -> CreateStruct -> Ret 的单块
//! 函数体。
//!
//! 本模块只负责“把类型声明的数据字段变成构造器 IR”这一件事，不绑定任何
//! 后端。字节码翻译器把返回的 FunctionIR 翻成 FunctionCode；AOT 侧把同一份
//! IR 当作普通函数分析、发射。合成本身只有这一处，禁止在任一后端再写一份
//! 字段到 CreateStruct 的映射。

use crate::frontend::core::sema::MonoType;
use crate::frontend::core::types::identity::DefId;
use crate::middle::ir::ir::{
    partition_blocks, FunctionBody, FunctionIR, Instruction, LocalSlot, Operand, TypeDeclBody,
};
use crate::util::span::Span;

/// 由类型声明合成构造器函数 IR。
///
/// 无字段类型（枚举/单元类型）当前没有构造体：返回 None，由调用方保持既有
/// “空构造器”行为。非空类型返回的函数：
///
/// - params = 按声明序的**数据字段**类型（witness 不占参数位）；
/// - 函数体 = 每个数据字段 Load(Local(i) <- Arg(i))，再 CreateStruct 按
///   运行期字段序写值，最后 Ret(Local(data_field_count))；
/// - 局部槽表 = 每个形参一个临时槽 + 结果临时槽（类型是声明类型身份）。
///
/// return_type 由调用方给出：字节码翻译器沿用历史载体里的返回类型；后续
/// AOT 消费点传入结构体值类型。合成本身不推断类型。
pub(crate) fn constructor_ir(
    type_name: &str,
    def: Option<DefId>,
    body: &TypeDeclBody,
    return_type: MonoType,
) -> Option<FunctionIR> {
    if body.fields.is_empty() {
        return None;
    }

    // 构造参数与运行期槽只含数据字段：witness 字段是编译期证据，运行期没有
    // 数据槽，因此不占构造参数位（Box(v0)，不是 Box(v0, w0)）。声明序 →
    // 运行期序的映射只走 runtime_field_index（唯一映射点）。
    let quantities: Vec<_> = body.fields.iter().map(|field| field.quantity).collect();
    let data_field_count =
        crate::frontend::core::types::mono::runtime_field_count(quantities.iter().copied());

    let mut instructions = Vec::new();
    let mut field_operands = Vec::new();
    let mut param_types: Vec<MonoType> = Vec::new();
    for (declared_index, field) in body.fields.iter().enumerate() {
        let Some(runtime_index) = crate::frontend::core::types::mono::runtime_field_index(
            quantities.iter().copied(),
            declared_index,
        ) else {
            continue;
        };
        instructions.push(Instruction::Load {
            dst: Operand::Local(runtime_index),
            src: Operand::Arg(runtime_index),
            // 合成构造函数：无源码对应语句，位置诚实留空。
            span: Span::dummy(),
        });
        field_operands.push(Operand::Local(runtime_index));
        param_types.push(field.ty.clone());
    }

    let result_reg = data_field_count;
    instructions.push(Instruction::CreateStruct {
        dst: Operand::Local(result_reg),
        type_name: type_name.to_string(),
        fields: field_operands,
        span: Span::dummy(),
    });
    instructions.push(Instruction::Ret {
        value: Some(Operand::Local(result_reg)),
        span: Span::dummy(),
    });

    let mut locals: Vec<LocalSlot> = param_types.iter().cloned().map(LocalSlot::temp).collect();
    // 临时槽类型 = 声明类型的身份（lower 随 TypeDeclBody 携带）。不按 IR
    // 函数名的点号反解身份：名字是投影的像，反解会引入第二套编码。
    locals.push(LocalSlot::temp(MonoType::TypeRef(body.identity.clone())));

    Some(FunctionIR {
        name: type_name.to_string(),
        // 构造器与类型同一绑定身份：调用 Point(...) 解析到类型的 DefId。
        def,
        params: param_types,
        return_type,
        generic_params: None,
        body: FunctionBody::Code {
            // 合成构造函数体没有跳转：partition_blocks 给出单块 + 空出边，
            // 与手工构造等价（块构造走唯一入口，见 ir::ir::partition_blocks）。
            blocks: partition_blocks(instructions),
            entry: 0,
            locals,
            values: Vec::new(),
            value_slots: Vec::new(),
        },
    })
}
