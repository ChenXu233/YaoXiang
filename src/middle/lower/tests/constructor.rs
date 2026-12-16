//! 结构体构造器 IR 合成（`lower::constructor`）的直驱判据。
//!
//! 规范来源：SPEC type-system §4.3（用户自定义类型的构造器）与 WBS 6.9.5-B.1b
//!（witness 字段不占运行期数据槽）。这里直接消费 `constructor_ir` 的产物，
//! 不经过字节码翻译器；字节码侧的等价行为由 `translator::tests::witness_constructor`
//! 和端到端构造测试覆盖。

use crate::ast::Quantity;
use crate::frontend::core::sema::MonoType;
use crate::frontend::core::types::identity::Nominal;
use crate::middle::ir::ir::{FunctionBody, Instruction, Operand, TypeDeclBody, TypeDeclField};

fn type_ref(name: &str) -> MonoType {
    MonoType::TypeRef(Nominal::flat(name).expect("type name is bare and non-empty"))
}

fn field(
    name: &str,
    ty: MonoType,
    quantity: Option<Quantity>,
) -> TypeDeclField {
    TypeDeclField {
        name: name.to_string(),
        ty,
        is_mut: false,
        has_default: false,
        quantity,
        is_method: false,
    }
}

#[test]
fn test_constructor_ir_skips_witness_fields_and_maps_runtime_indices() {
    // Arrange: 声明序 [data Int, witness Int, data String]；运行期只有两个
    // 数据字段，构造参数与 CreateStruct 操作数都必须按运行期序排列。
    let body = TypeDeclBody {
        fields: vec![
            field("x", MonoType::Int(64), None),
            field("w", MonoType::Int(64), Some(Quantity::Zero)),
            field("s", MonoType::make_string(), None),
        ],
        self_type: type_ref("Point"),
        identity: Nominal::flat("Point").expect("identity is bare"),
        predicate_constraint: None,
    };

    // Act
    let function = super::super::constructor_ir("Point", None, &body, type_ref("Point"))
        .expect("a non-empty type has a constructor body");

    // Assert
    assert_eq!(
        function.params,
        vec![MonoType::Int(64), MonoType::make_string()],
        "witness fields must not take constructor parameters"
    );
    let FunctionBody::Code { blocks, locals, .. } = &function.body else {
        panic!("the synthesized constructor must be a Code body");
    };
    assert_eq!(
        blocks.len(),
        1,
        "a constructor without branches is one block"
    );
    assert_eq!(
        blocks[0].instructions.len(),
        4,
        "two data fields: two Loads, then CreateStruct and Ret"
    );
    let Instruction::Load { dst, src, .. } = &blocks[0].instructions[0] else {
        panic!("the first instruction must load the first data field");
    };
    assert_eq!(
        (dst, src),
        (&Operand::Local(0), &Operand::Arg(0)),
        "the first data field maps to runtime slot 0"
    );
    let Instruction::Load { dst, src, .. } = &blocks[0].instructions[1] else {
        panic!("the second instruction must load the second data field");
    };
    assert_eq!(
        (dst, src),
        (&Operand::Local(1), &Operand::Arg(1)),
        "the witness field must be skipped, so the String maps to runtime slot 1"
    );
    let Instruction::CreateStruct {
        dst,
        type_name,
        fields,
        ..
    } = &blocks[0].instructions[2]
    else {
        panic!("the value construction must be CreateStruct");
    };
    assert_eq!(
        dst,
        &Operand::Local(2),
        "the result occupies runtime slot 2"
    );
    assert_eq!(
        type_name, "Point",
        "CreateStruct must carry the declared type name"
    );
    assert_eq!(
        fields,
        &vec![Operand::Local(0), Operand::Local(1)],
        "CreateStruct operands follow runtime data order"
    );
    let Instruction::Ret { value, .. } = &blocks[0].instructions[3] else {
        panic!("the constructor must return the constructed value");
    };
    assert_eq!(
        value,
        &Some(Operand::Local(2)),
        "the constructor returns the result slot"
    );
    assert_eq!(
        locals.len(),
        3,
        "two parameter temporaries plus the result temporary"
    );
}

#[test]
fn test_constructor_ir_synthesizes_empty_struct() {
    // Arrange: 0 数据字段也是合法形状；构造体必须仍产生 CreateStruct + Ret。
    let body = TypeDeclBody {
        fields: Vec::new(),
        self_type: type_ref("Unit"),
        identity: Nominal::flat("Unit").expect("identity is bare"),
        predicate_constraint: None,
    };

    // Act
    let function = super::super::constructor_ir("Unit", None, &body, type_ref("Unit"))
        .expect("an empty struct must synthesize a constructor body");

    // Assert
    assert!(
        function.params.is_empty(),
        "the empty constructor takes no parameters"
    );
    let FunctionBody::Code { blocks, locals, .. } = function.body else {
        panic!("the constructor body must be a code body");
    };
    assert_eq!(locals.len(), 1, "only the result temporary is needed");
    let instructions = &blocks[0].instructions;
    let Instruction::CreateStruct {
        dst,
        type_name,
        fields,
        ..
    } = &instructions[0]
    else {
        panic!("the constructor must create the struct first");
    };
    assert_eq!(type_name, "Unit", "CreateStruct keeps the type name");
    assert_eq!(dst, &Operand::Local(0), "the result slot is local 0");
    assert!(fields.is_empty(), "an empty struct has no field operands");
    let Instruction::Ret { value, .. } = &instructions[1] else {
        panic!("the constructor must return the constructed value");
    };
    assert_eq!(
        value,
        &Some(Operand::Local(0)),
        "the constructor returns the result slot"
    );
}
