//! Dict IR、Tuple、Struct 与容器相等原生执行测试（自 native_aot.rs 拆分）

use super::*;

#[test]
fn test_native_dict_empty_literal_ir_module_length_and_membership() {
    // Arrange：空字典（源码面不可构造——`{}` 是空块）由合成 IR 钉住：
    // NewDict 无键值 + `.length` 为 0 + contains 未命中为 false。
    let value = |id: u32| Operand::Value(ValueId(id));
    let function = FunctionIR {
        name: "dict_empty".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::NewDict {
                        dst: value(0),
                        keys: vec![],
                        values: vec![],
                        span: Span::dummy(),
                    },
                    Instruction::StringLength {
                        dst: value(1),
                        src: value(0),
                        span: Span::dummy(),
                    },
                    Instruction::Eq {
                        dst: value(2),
                        lhs: value(1),
                        rhs: Operand::Const(ConstValue::Int(0)),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![value(2)],
                        def: None,
                        span: Span::dummy(),
                    },
                    Instruction::Contains {
                        dst: value(3),
                        elem: Operand::Const(ConstValue::String("x".to_string())),
                        container: value(0),
                        span: Span::dummy(),
                    },
                    Instruction::Not {
                        dst: value(4),
                        src: value(3),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![value(4)],
                        def: None,
                        span: Span::dummy(),
                    },
                    Instruction::Drop {
                        src: value(0),
                        span: Span::dummy(),
                    },
                    Instruction::Ret {
                        value: None,
                        span: Span::dummy(),
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values: vec![
                dict_ir_value_info(MonoType::make_string(), MonoType::Int(64), 0),
                ir_int_value_info(0),
                ir_bool_value_info(0),
                ir_bool_value_info(0),
                ir_bool_value_info(0),
            ],
            value_slots: vec![],
        },
    };
    let module = module_with_entry(function);

    // Act
    assert_synthetic_module_releases(&module, "dict_empty_literal", 1);

    // Assert
    // alloc == free == 1（空字典对象本身）；`.length` 与 contains 的断言经
    // `std.assert.assert` 落在退出码上。
}

#[test]
fn test_native_dict_empty_literal_missing_key_reports_e6008() {
    // Arrange：空字典上读一个不存在的键——缺键检查发生在运行时入口，
    // 空字典不是「静默返回空值」的例外。
    let value = |id: u32| Operand::Value(ValueId(id));
    let function = FunctionIR {
        name: "dict_empty_missing".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::NewDict {
                        dst: value(0),
                        keys: vec![],
                        values: vec![],
                        span: Span::dummy(),
                    },
                    Instruction::LoadIndex {
                        dst: value(1),
                        src: value(0),
                        index: Operand::Const(ConstValue::String("k".to_string())),
                        span: Span::dummy(),
                    },
                    Instruction::Ret {
                        value: None,
                        span: Span::dummy(),
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values: vec![
                dict_ir_value_info(MonoType::make_string(), MonoType::Int(64), 0),
                ir_int_value_info(0),
            ],
            value_slots: vec![],
        },
    };
    let module = module_with_entry(function);

    // Act
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(&module, "dict_empty_missing", optimize);
        let output = run_native(&executable);
        let stage = if optimize { "O2" } else { "O0" };

        // Assert
        assert_eq!(
            output.status.code(),
            Some(1),
            "missing key on an empty Dict must exit 1 ({stage}): {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(
            text.contains("E6008") && text.contains("key not found: k"),
            "missing key must report E6008 with the key ({stage}): {text:?}"
        );
    }
}

#[test]
fn test_native_dict_owned_string_key_is_released_exactly_once() {
    // Arrange：String 键的所有权只有合成 IR 可达（源码面的键是字面量，
    // immortal）——owned 字符串作键：插入 retain、字典析构 release 一次。
    let value = |id: u32| Operand::Value(ValueId(id));
    let function = FunctionIR {
        name: "dict_owned_key".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Add {
                        dst: value(0),
                        lhs: Operand::Const(ConstValue::String("a".to_string())),
                        rhs: Operand::Const(ConstValue::String("b".to_string())),
                        span: Span::dummy(),
                    },
                    Instruction::Load {
                        dst: value(1),
                        src: Operand::Const(ConstValue::Int(1)),
                        span: Span::dummy(),
                    },
                    Instruction::NewDict {
                        dst: value(2),
                        keys: vec![value(0)],
                        values: vec![value(1)],
                        span: Span::dummy(),
                    },
                    // lower 对键/值临时值发出 Drop(Value)；字典持有自己的引用。
                    Instruction::Drop {
                        src: value(0),
                        span: Span::dummy(),
                    },
                    Instruction::LoadIndex {
                        dst: value(3),
                        src: value(2),
                        index: Operand::Const(ConstValue::String("ab".to_string())),
                        span: Span::dummy(),
                    },
                    Instruction::Eq {
                        dst: value(4),
                        lhs: value(3),
                        rhs: Operand::Const(ConstValue::Int(1)),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![value(4)],
                        def: None,
                        span: Span::dummy(),
                    },
                    Instruction::Drop {
                        src: value(2),
                        span: Span::dummy(),
                    },
                    Instruction::Ret {
                        value: None,
                        span: Span::dummy(),
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values: vec![
                ir_string_value_info(0),
                ir_int_value_info(0),
                dict_ir_value_info(MonoType::make_string(), MonoType::Int(64), 0),
                ir_int_value_info(0),
                ir_bool_value_info(0),
            ],
            value_slots: vec![],
        },
    };
    let module = module_with_entry(function);

    // Act
    assert_synthetic_module_releases(&module, "dict_owned_key", 2);

    // Assert
    // alloc == free == 2（owned 键字符串 + 字典）：键的引用由字典析构释放。
}

#[test]
fn test_native_struct_construction_and_field_write_match_vm() {
    // Arrange: 1–4 个标量字段的 Struct 构造、字段读与原地字段写。
    let source = concat!(
        "use std.assert\n",
        "Point: Type = { x: Int, y: Int }\n",
        "Mixed: Type = { enabled: Bool, ratio: Float }\n",
        "main: () -> Void = {\n",
        "    p = Point(1, 2)\n",
        "    assert.assert(p.x == 1, \"x\")\n",
        "    assert.assert(p.y == 2, \"y\")\n",
        "    p.x = 5\n",
        "    assert.assert(p.x == 5, \"x written\")\n",
        "    assert.assert(p.y == 2, \"y after write\")\n",
        "    m = Mixed(true, 1.5)\n",
        "    assert.assert(m.enabled == true, \"bool field\")\n",
        "    assert.assert(m.ratio == 1.5, \"float field\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "struct_fields");
}

#[test]
fn test_native_struct_parameter_return_and_phi_match_vm() {
    // Arrange: Struct 作形参/返回、if 两臂的 Phi 汇合，以及字段读。
    let source = concat!(
        "use std.io\n",
        "use std.assert\n",
        "Point: Type = { x: Int, y: Int }\n",
        "id: (Point) -> Point = (p) => p\n",
        "choose: (c: Bool) -> Point = (c) => if c { Point(1, 2) } else { Point(3, 4) }\n",
        "main: () -> Void = {\n",
        "    p = Point(5, 6)\n",
        "    q = id(p)\n",
        "    io.println(q.x)\n",
        "    io.println(q.y)\n",
        "    r = choose(true)\n",
        "    io.println(r.y)\n",
        "    s = choose(false)\n",
        "    io.println(s.x)\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "struct_param_return_phi");
}

#[test]
fn test_native_struct_alias_releases_with_last_reference() {
    // Arrange: 只读 Struct（模块内无 StoreField 写入）走栈扁平值布局，
    // 零堆对象分配。
    let source = concat!(
        "use std.assert\n",
        "Point: Type = { x: Int, y: Int }\n",
        "main: () -> Void = {\n",
        "    p = Point(1, 2)\n",
        "    q = p\n",
        "    assert.assert(q.x == 1, \"alias x\")\n",
        "    assert.assert(q.y == 2, \"alias y\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_owned_rc_counts(source, "struct_alias", 0);
}

#[test]
fn test_native_mutable_struct_alias_write_and_release_matches_vm() {
    // Arrange: 模块内被 StoreField 修改的 Struct 保留堆句柄以维护别名写回语义，
    // 堆对象分配一次并在最后引用离开作用域时释放一次。
    let source = concat!(
        "use std.assert\n",
        "Point: Type = { x: Int, y: Int }\n",
        "main: () -> Void = {\n",
        "    p = Point(1, 2)\n",
        "    q = p\n",
        "    q.x = 9\n",
        "    assert.assert(p.x == 9, \"mutable struct alias write-back\")\n",
        "    assert.assert(p.y == 2, \"mutable struct untouched field\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "mutable_struct_alias");
    assert_native_owned_rc_counts(source, "mutable_struct_alias_rc", 1);
}

#[test]
fn test_native_struct_string_field_matches_vm() {
    // Arrange: String 字段的构造、读、原地写与内容比较。
    let source = concat!(
        "use std.io\n",
        "use std.assert\n",
        "Named: Type = { name: String, id: Int }\n",
        "main: () -> Void = {\n",
        "    mut n = Named(\"alice\", 7)\n",
        "    io.println(n.name)\n",
        "    io.println(n.id)\n",
        "    n.name = \"bob\"\n",
        "    io.println(n.name)\n",
        "    assert.assert(n.name == \"bob\", \"string field after write\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "struct_string_field");
}

#[test]
fn test_native_struct_string_field_releases_exactly_once() {
    // Arrange: 结构体持有 String 字段的一份引用；结构体回收时字段 release。
    let source = concat!(
        "use std.io\n",
        "Named: Type = { name: String, id: Int }\n",
        "main: () -> Void = {\n",
        "    n = Named(\"alice\", 7)\n",
        "    io.println(n.name)\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_owned_rc_counts(source, "struct_string_rc", 1);
}

#[test]
fn test_native_struct_global_matches_vm() {
    // Arrange：Phase 2 A4 的只读 Struct 是扁平 SSA 值，全局存储即值自身、无堆根。
    // 函数内读字段与 VM 同结果；不按堆对象计数。
    let source = concat!(
        "use std.io\n",
        "Point: Type = { x: Int, y: Int }\n",
        "g: Point = Point(1, 2)\n",
        "main: () -> Void = {\n",
        "    io.println(g.x)\n",
        "    io.println(g.y)\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "struct_global");
}

#[test]
fn test_native_struct_equality_matches_vm() {
    // Arrange: 同形状 Struct 的 Eq/Ne；String 字段按内容比较，Float 按
    // VM 容器 deep_eq 的位模式比较。
    let source = concat!(
        "use std.assert\n",
        "Point: Type = { x: Int, y: Int }\n",
        "Named: Type = { name: String, id: Int }\n",
        "main: () -> Void = {\n",
        "    assert.assert(Point(1, 2) == Point(1, 2), \"same ints\")\n",
        "    assert.assert(Point(1, 2) != Point(1, 3), \"differing ints\")\n",
        "    assert.assert(Named(\"a\", 1) == Named(\"a\", 1), \"same string content\")\n",
        "    assert.assert(Named(\"a\", 1) != Named(\"b\", 1), \"differing string content\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "struct_equality");
}

#[test]
fn test_native_struct_nested_field_matches_vm() {
    // Arrange: Struct 字段可以是另一个 Struct；嵌套读、写、判等都按
    // 递归形状发射。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "Point: Type = { x: Int, y: Int }\n",
        "Line: Type = { a: Point, b: Point }\n",
        "main: () -> Void = {\n",
        "    mut l = Line(Point(1, 2), Point(3, 4))\n",
        "    io.println(l.a.x)\n",
        "    io.println(l.b.y)\n",
        "    l.a.x = 9\n",
        "    io.println(l.a.x)\n",
        "    assert.assert(l.a == Point(9, 2), \"nested field eq\")\n",
        "    assert.assert(Line(Point(1, 2), Point(3, 4)) == Line(Point(1, 2), Point(3, 4)), \"nested eq\")\n",
        "    assert.assert(Line(Point(1, 2), Point(3, 4)) != Line(Point(1, 2), Point(3, 5)), \"nested ne\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "struct_nested");
}

#[test]
fn test_native_struct_many_fields_matches_vm() {
    // Arrange: 数据字段数不受 1–4 限制；字段类型混合四个标量。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "Wide: Type = { a: Int, b: Bool, c: Float, d: String, e: Int, f: Bool }\n",
        "main: () -> Void = {\n",
        "    w = Wide(1, true, 2.5, \"x\", 3, false)\n",
        "    io.println(w.a)\n",
        "    io.println(w.b)\n",
        "    assert.assert(w.c == 2.5, \"float field\")\n",
        "    io.println(w.d)\n",
        "    io.println(w.e)\n",
        "    io.println(w.f)\n",
        "    assert.assert(w == Wide(1, true, 2.5, \"x\", 3, false), \"wide eq\")\n",
        "    assert.assert(w != Wide(1, true, 2.5, \"x\", 3, true), \"wide ne\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "struct_many_fields");
}

#[test]
fn test_native_struct_generic_instance_matches_vm() {
    // Arrange: 泛型类型声明不做 mono 特化；AOT 按调用点实参类型合成
    // 实例形状，字段类型随实例变化，嵌套实例递归。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "Box: (T: Type) -> Type = { v: T }\n",
        "main: () -> Void = {\n",
        "    b: Box(Int) = Box(7)\n",
        "    io.println(b.v)\n",
        "    s: Box(String) = Box(\"hi\")\n",
        "    io.println(s.v)\n",
        "    assert.assert(b.v == 7, \"int instance\")\n",
        "    assert.assert(s.v == \"hi\", \"string instance\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "struct_generic");
}

#[test]
fn test_native_empty_struct_matches_vm() {
    // Arrange: Phase 2 A4 的 0 字段 Struct 是扁平 SSA 值，构造不分配堆对象；
    // 构造、判等（若使用）与丢弃都走同一扁平形状。
    let source = concat!(
        "Empty: Type = { }\n",
        "main: () -> Void = {\n",
        "    a = Empty()\n",
        "    b = Empty()\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_owned_rc_counts(source, "empty_struct", 0);
}

#[test]
fn test_native_struct_method_scalar_return_and_mutation_matches_vm() {
    // Arrange: 方法体把 self 当借用接收者：标量字段读、&mut 字段写与
    // 标量返回值；调用方只丢弃自己的临时引用。
    let source = concat!(
        "use std.assert\n",
        "Point: Type = { x: Int, y: Int }\n",
        "Point.sum: (self: &Point) -> Int = { return self.x + self.y }\n",
        "Point.shift: (self: &mut Point, dx: Int, dy: Int) -> Void = {\n",
        "    self.x = self.x + dx\n",
        "    self.y = self.y + dy\n",
        "}\n",
        "main: () -> Void = {\n",
        "    p = Point(1, 2)\n",
        "    p.shift(10, 20)\n",
        "    assert.assert(p.x == 11 and p.y == 22, \"mut receiver\")\n",
        "    assert.assert(p.sum() == 33, \"scalar method return\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "struct_method_scalar");
}

#[test]
fn test_native_struct_method_temporary_receiver_matches_vm() {
    // Arrange: 自动借用允许在临时构造值上直接调用方法；只读 Point 是
    // 扁平 SSA 值，调用方丢弃临时值时不产生堆分配。
    let source = concat!(
        "use std.assert\n",
        "Point: Type = { x: Int, y: Int }\n",
        "Point.sum: (self: &Point) -> Int = { return self.x + self.y }\n",
        "main: () -> Void = {\n",
        "    assert.assert(Point(1, 2).sum() == 3, \"temporary receiver\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_owned_rc_counts(source, "struct_method_temporary", 0);
}

#[test]
fn test_native_struct_method_returns_struct_matches_vm() {
    // Arrange: 只读 Point 是扁平 SSA 值；方法返回新值按值复制，零堆分配。
    let source = concat!(
        "use std.assert\n",
        "Point: Type = { x: Int, y: Int }\n",
        "Point.clone: (self: &Point) -> Point = { return Point(self.x, self.y) }\n",
        "main: () -> Void = {\n",
        "    p = Point(1, 2)\n",
        "    q = p.clone()\n",
        "    assert.assert(q.x == 1 and q.y == 2, \"struct method return\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_owned_rc_counts(source, "struct_method_clone", 0);
}

#[test]
fn test_native_struct_method_returns_owned_string_matches_vm() {
    // Arrange: 方法返回 String 字段；字段读按转移位置 retain，调用方
    // 的局部槽释放自己的那份，源 Struct 析构仍释放字段原引用。
    let source = concat!(
        "use std.assert\n",
        "Named: Type = { text: String, id: Int }\n",
        "Named.read: (self: &Named) -> String = { return self.text }\n",
        "main: () -> Void = {\n",
        "    n = Named(\"a\" + \"b\", 1)\n",
        "    s = n.read()\n",
        "    assert.assert(s == \"ab\", \"string method return\")\n",
        "    assert.assert(n.text == \"ab\", \"source field intact\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "struct_method_string");
}

#[test]
fn test_native_struct_nested_string_releases_exactly_once() {
    // Arrange: 嵌套 Struct 的 String 字段按父子两条析构各释放一次。
    let source = concat!(
        "use std.io\n",
        "Named: Type = { name: String, id: Int }\n",
        "Holder: Type = { inner: Named, tag: String }\n",
        "main: () -> Void = {\n",
        "    h = Holder(Named(\"alice\", 7), \"tag\")\n",
        "    io.println(h.inner.name)\n",
        "    io.println(h.tag)\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_owned_rc_counts(source, "struct_nested_rc", 2);
}

#[test]
fn test_native_struct_as_vec_element_is_rejected_with_location() {
    // Arrange: Vec 元素只收标量/String，Struct 元素在构造点拒绝。
    let dir = TempDir::new().expect("struct vec element tempdir");
    let source = dir.path().join("struct_vec_element.yx");
    let executable = dir.path().join("struct_vec_element");
    std::fs::write(
        &source,
        concat!(
            "Point: Type = { x: Int, y: Int }\n",
            "main: () -> Void = { xs = [Point(1, 2)] }\n",
            "main()\n",
        ),
    )
    .expect("write struct vec element fixture");

    // Act
    let error = build_native_with_options(&source, &executable, false, false)
        .expect_err("Struct Vec elements must stay outside the S4.5 slice");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains("container slot type must be Int, Bool, Float or String"),
        "rejection must name the Vec element boundary: {detail}"
    );
    assert!(
        detail.contains(&format!("{}:2:", source.display())),
        "rejection must carry the construction position: {detail}"
    );
    assert!(
        !executable.exists(),
        "rejected build must not write an artifact"
    );
}

#[test]
fn test_native_struct_closure_env_matches_vm() {
    // Arrange：闭包环境捕获 Struct 句柄；环境析构 release 结构体，结构体
    // 析构再 release 自己的拥有字段。
    let source = concat!(
        "use std.assert\n",
        "Point: Type = { x: Int, y: Int }\n",
        "make: (p: Point) -> (() -> Int) = (p) => () => p.x\n",
        "main: () -> Void = {\n",
        "    f = make(Point(1, 2))\n",
        "    assert.assert(f() == 1, \"captured struct\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "struct_env");
}

#[test]
fn test_native_tuple_arities_and_alias_match_vm() {
    // Arrange: 1–4 个字段的元组、别名保活与 Int/Bool/String 字段读取。
    let source = concat!(
        "use std.io\n",
        "main: () -> Void = {\n",
        "    a = (7,)\n",
        "    b = (1, 2.5)\n",
        "    c = (true, \"x\" + \"y\", 3)\n",
        "    d = (1, 2, 3, 4)\n",
        "    u = c\n",
        "    io.println(a[0])\n",
        "    io.println(b[0])\n",
        "    io.println(u[1])\n",
        "    io.println(u[2])\n",
        "    io.println(d[3])\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert: 原生 O0/O2 与 VM 的退出码、stdout 逐字节一致。
    assert_native_matches_vm(source, "tuple_arities");
}

#[test]
fn test_native_tuple_string_fields_are_released_exactly_once() {
    // Arrange: Tuple 走栈扁平值布局（零堆对象头），仅两个动态 String 字段
    // 为堆对象（2 个）；别名读取不增加计数，结束前两个 String 各释放一次。
    let source = concat!(
        "use std.io\n",
        "main: () -> Void = {\n",
        "    t = (\"a\" + \"b\", \"c\" + \"d\")\n",
        "    u = t\n",
        "    io.println(u[0])\n",
        "    io.println(u[1])\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_owned_rc_counts(source, "tuple_owned", 2);
}

#[test]
fn test_native_tuple_parameter_and_return_match_vm() {
    // Arrange: 元组作为形参与返回值，走 R2 拷贝与 R3 返回记账。
    let source = concat!(
        "use std.io\n",
        "id: ((Int, String)) -> (Int, String) = (t) => t\n",
        "main: () -> Void = {\n",
        "    a = (1, \"x\")\n",
        "    b = id(a)\n",
        "    io.println(b[0])\n",
        "    io.println(b[1])\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "tuple_param_return");
}

#[test]
fn test_native_tuple_nested_field_is_rejected_with_location() {
    // Arrange: 嵌套 Tuple 字段不在支持集，必须在分析层带位置拒绝。
    let dir = TempDir::new().expect("nested tuple tempdir");
    let source = dir.path().join("nested_tuple.yx");
    let executable = dir.path().join("nested_tuple");
    std::fs::write(
        &source,
        concat!(
            "main: () -> Void = {\n",
            "    t = ((1, 2), 3)\n",
            "}\n",
            "main()\n",
        ),
    )
    .expect("write nested tuple fixture");

    // Act
    let error = build_native_with_options(&source, &executable, false, false)
        .expect_err("nested tuple fields must stay outside the support set");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains("NewTuple field 0 is Tuple"),
        "rejection must name the nested tuple field boundary: {detail}"
    );
    assert!(
        detail.contains(&format!("{}:2:5", source.display())),
        "rejection must carry the tuple literal position: {detail}"
    );
    assert!(
        !executable.exists(),
        "rejected build must not write a native artifact"
    );
}

#[test]
fn test_native_tuple_global_matches_vm() {
    // Arrange：Phase 2 A3 的 Tuple 是扁平 SSA 值，全局存储即值自身、无堆根。
    // 函数内读索引与 VM 同结果；不按堆对象计数。
    let source = concat!(
        "use std.io\n",
        "g: (Int, Int) = (1, 2)\n",
        "main: () -> Void = {\n",
        "    io.println(g[0])\n",
        "    io.println(g[1])\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "tuple_global");
}

#[test]
fn test_native_vec_equality_matches_vm() {
    // Arrange：Int/Bool/Float/String 四种元素的同型 Vec 判等；别名与不同
    // 长度也必须与 VM 同结果。
    let source = concat!(
        "use std.assert\n",
        "nan: () -> Float = () => 0.0 / 0.0\n",
        "main: () -> Void = {\n",
        "    a = [1, 2]\n",
        "    b = [1, 2]\n",
        "    c = [1, 3]\n",
        "    d = [1, 2, 3]\n",
        "    assert.assert(a == b, \"vec int equal\")\n",
        "    assert.assert(a != c, \"vec int not equal\")\n",
        "    assert.assert(a != d, \"vec length mismatch is not equal\")\n",
        "    assert.assert(a == a, \"vec alias equal\")\n",
        "    bs = [true, false]\n",
        "    assert.assert(bs == [true, false], \"vec bool equal\")\n",
        "    assert.assert(bs != [true, true], \"vec bool not equal\")\n",
        "    fs = [1.5, 2.5]\n",
        "    assert.assert(fs == [1.5, 2.5], \"vec float equal\")\n",
        "    ss = [\"a\" + \"b\", \"c\" + \"d\"]\n",
        "    ts = [\"ab\", \"cd\"]\n",
        "    assert.assert(ss == ts, \"vec string content equal\")\n",
        "    assert.assert(ss != [\"ab\", \"ce\"], \"vec string not equal\")\n",
        "    vn = [nan()]\n",
        "    assert.assert(vn == vn, \"vec with NaN is reflexively equal to itself\")\n",
        "    vn2 = [nan()]\n",
        "    assert.assert(vn == vn2, \"separate vecs with NaN compare equal under bitwise deep equality\")\n",
        "    z = [0.0]\n",
        "    nz = [-0.0]\n",
        "    assert.assert(z != nz, \"vec 0.0 and -0.0 differ under bitwise deep equality\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "vec_equality");
}

#[test]
fn test_native_vec_equality_string_elements_are_released_exactly_once() {
    // Arrange：两个 Vec(String)（各自持有两个 owned 字符串）= 4 个堆对象；
    // 判等只读元素，结束后两个容器析构各释放自己的元素与状态块。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    a = [\"a\" + \"b\", \"c\" + \"d\"]\n",
        "    b = [\"ab\", \"cd\"]\n",
        "    assert.assert(a == b, \"vec string equal\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_owned_rc_counts(source, "vec_equality_owned", 4);
}

#[test]
fn test_native_tuple_equality_matches_vm() {
    // Arrange：同形状元组的字段相等 / 不等；同句柄与混合字段也纳入。
    let source = concat!(
        "use std.assert\n",
        "nan: () -> Float = () => 0.0 / 0.0\n",
        "main: () -> Void = {\n",
        "    t1 = (1, \"x\")\n",
        "    t2 = (1, \"x\")\n",
        "    t3 = (1, \"y\")\n",
        "    assert.assert(t1 == t2, \"tuple equal\")\n",
        "    assert.assert(t1 != t3, \"tuple not equal\")\n",
        "    assert.assert(t1 == t1, \"tuple alias equal\")\n",
        "    assert.assert((true, 1.5) == (true, 1.5), \"tuple mixed fields equal\")\n",
        "    tn = (nan(), 1)\n",
        "    assert.assert(tn == tn, \"tuple with NaN is reflexively equal to itself\")\n",
        "    tn2 = (nan(), 1)\n",
        "    assert.assert(tn == tn2, \"separate tuples with NaN compare equal under bitwise deep equality\")\n",
        "    tz = (0.0, 1)\n",
        "    tnz = (-0.0, 1)\n",
        "    assert.assert(tz != tnz, \"tuple 0.0 and -0.0 differ under bitwise deep equality\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "tuple_equality");
}

#[test]
fn test_native_tuple_equality_string_fields_are_released_exactly_once() {
    // Arrange：Tuple 走栈扁平值布局，仅两个动态拼接 String（"ab"/"cd" 为永生常量）
    // 为堆对象 = 2 个；判等只读字段，结束后两个动态字符串各释放一次。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    a = (\"a\" + \"b\", \"c\" + \"d\")\n",
        "    b = (\"ab\", \"cd\")\n",
        "    assert.assert(a == b, \"tuple string equal\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_owned_rc_counts(source, "tuple_equality_owned", 2);
}

#[test]
fn test_native_dict_equality_is_rejected_with_location() {
    // Arrange：VM 对同型 Dict==Dict 在运行期报 E6007（类型不匹配），AOT 不把
    // 它当作成功语义，在分析层带位置拒绝。
    let dir = TempDir::new().expect("dict equality tempdir");
    let source = dir.path().join("dict_equality.yx");
    let executable = dir.path().join("dict_equality");
    std::fs::write(
        &source,
        concat!(
            "use std.assert\n",
            "main: () -> Void = {\n",
            "    a = {\"k\": 1}\n",
            "    b = {\"k\": 1}\n",
            "    assert.assert(a == b, \"dict equal\")\n",
            "}\n",
            "main()\n",
        ),
    )
    .expect("write dict equality fixture");

    // Act
    let error = build_native_with_options(&source, &executable, false, false)
        .expect_err("Dict equality must stay outside the AOT container slices");
    let vm = Command::new(test_yx_bin())
        .arg("run")
        .arg(&source)
        .output()
        .expect("run VM dict equality fixture");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains("dictionary equality stays outside"),
        "AOT rejection must name the Dict equality boundary: {detail}"
    );
    assert!(
        detail.contains(&format!("{}:5:", source.display())),
        "AOT rejection must carry the equality position: {detail}"
    );
    assert!(
        !executable.exists(),
        "rejected build must not write a native artifact"
    );
    assert_eq!(
        vm.status.code(),
        Some(1),
        "VM Dict equality must fail at runtime with exit 1"
    );
    assert!(
        String::from_utf8_lossy(&vm.stderr).contains("E6007"),
        "VM Dict equality must report E6007: {:?}",
        String::from_utf8_lossy(&vm.stderr)
    );
}

#[test]
fn test_native_dict_float_key_ir_is_rejected_with_location() {
    // Arrange：Float 键在分析层带位置拒绝；源码面构造不出该类型，用合成
    // IR 的 Dict(Float, Int) 值表类型驱动同一条判定。
    let value = |id: u32| Operand::Value(ValueId(id));
    let function = FunctionIR {
        name: "dict_float_key".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::NewDict {
                        dst: value(0),
                        keys: vec![],
                        values: vec![],
                        span: Span::dummy(),
                    },
                    Instruction::Ret {
                        value: None,
                        span: Span::dummy(),
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values: vec![dict_ir_value_info(
                MonoType::Float(64),
                MonoType::Int(64),
                0,
            )],
            value_slots: vec![],
        },
    };
    let module = module_with_entry(function);

    // Act
    let detail = compile_error(&module);

    // Assert
    assert!(
        detail.contains("Float keys are outside the S4.2 slice"),
        "rejection must name the Float-key boundary: {detail}"
    );
    assert!(
        detail.contains(":0:0"),
        "rejection must carry a source position: {detail}"
    );
}

#[test]
fn test_native_enum_unit_and_equality_match_vm() {
    // Arrange: 纯单位和类型走 `{ i32 }` 栈扁平表示，零堆分配、零 RC。
    let source = concat!(
        "use std.assert\n",
        "Color: Type = {\n",
        "    red: () -> Color,\n",
        "    green: () -> Color,\n",
        "    blue: () -> Color,\n",
        "}\n",
        "score: (c: Color) -> Int = (c) => match c {\n",
        "    Color.red -> 1,\n",
        "    Color.green -> 2,\n",
        "    Color.blue -> 3,\n",
        "}\n",
        "main: () -> Void = {\n",
        "    assert.assert(Color.green() == Color.green(), \"same unit variant equal\")\n",
        "    assert.assert(Color.green() != Color.blue(), \"different unit variants not equal\")\n",
        "    assert.assert(score(Color.green()) == 2, \"match unit enum param\")\n",
        "    assert.assert(score(Color.blue()) == 3, \"match unit enum blue\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "enum_unit_eq");
    assert_native_owned_rc_counts(source, "enum_unit_rc", 0);
}

#[test]
fn test_native_enum_scalar_and_tuple_payloads_match_vm() {
    // Arrange: 含标量与多字段 Tuple 载荷的和类型走扁平栈联合体 `{ i32, [N x i64] }`，零堆分配。
    let source = concat!(
        "use std.assert\n",
        "Shape: Type = {\n",
        "    circle: (Int) -> Shape,\n",
        "    rect: (Int, Int) -> Shape,\n",
        "    empty: () -> Shape,\n",
        "}\n",
        "area: (s: Shape) -> Int = (s) => match s {\n",
        "    Shape.circle(r) -> r * r * 3,\n",
        "    Shape.rect(w, h) -> w * h,\n",
        "    Shape.empty -> 0,\n",
        "}\n",
        "main: () -> Void = {\n",
        "    assert.assert(area(Shape.circle(4)) == 48, \"circle area\")\n",
        "    assert.assert(area(Shape.rect(5, 6)) == 30, \"rect area\")\n",
        "    assert.assert(area(Shape.empty()) == 0, \"empty area\")\n",
        "    assert.assert(Shape.circle(4) == Shape.circle(4), \"payload eq true\")\n",
        "    assert.assert(Shape.rect(5, 6) != Shape.rect(5, 7), \"payload ne true\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "enum_payload_match");
    assert_native_owned_rc_counts(source, "enum_payload_rc", 0);
}

#[test]
fn test_native_enum_option_and_result_string_rc_matches_vm() {
    // Arrange: Option(String) 与 Result(Int, String) 的和类型本体走栈扁平布局，
    // 仅内部两个动态拼接 String 为堆对象（alloc == 2, free == 2, live == 0）。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "use std.option\n",
        "use std.result\n",
        "unwrap_or_zero: (r: Result(Int, String)) -> Int = (r) => match r {\n",
        "    Result.ok(v) -> v,\n",
        "    Result.err(_) -> 0,\n",
        "}\n",
        "main: () -> Void = {\n",
        "    o1 = Option(String).some(\"he\" + \"llo\")\n",
        "    o2 = Option(String).none()\n",
        "    msg = match o1 {\n",
        "        Option.some(s) -> s,\n",
        "        Option.none -> \"fallback\",\n",
        "    }\n",
        "    io.println(msg)\n",
        "    assert.assert(o2 == Option(String).none(), \"option none equal\")\n",
        "    r1 = Result(Int, String).ok(42)\n",
        "    r2 = Result(Int, String).err(\"bad\" + \"!\")\n",
        "    assert.assert(unwrap_or_zero(r1) == 42, \"result ok match\")\n",
        "    assert.assert(unwrap_or_zero(r2) == 0, \"result err wildcard match\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "enum_option_result_string");
    assert_native_owned_rc_counts(source, "enum_option_result_string_rc", 2);
}

#[test]
fn test_native_fbip_string_concat_chain_reuses_buffer_with_single_alloc() {
    // Arrange: 链式拼接 `(("a" + "b") + "c") + "d"` 通过 Perceus 转移 + FBIP
    // `__yx_rt_str_concat_reuse` 原地 realloc 复用同一块堆缓冲：全程仅 1 次 alloc / 1 次 free。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    s = ((\"a\" + \"b\") + \"c\") + \"d\"\n",
        "    assert.assert(s == \"abcd\", \"chained fbip concat\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "fbip_str_chain");
    assert_native_owned_rc_counts(source, "fbip_str_chain_rc", 1);
}

#[test]
fn test_native_fbip_loop_string_concat_reuses_buffer_with_single_alloc() {
    // Arrange: 回归测试 — `while` 循环体内 `s = s + "Hello World!"` 以 `Add { dst: Local }`
    // 直接写回槽位，Perceus 局部槽窃取必须覆盖 `Add` 写槽，使 200 次拼接全程仅 1 次 alloc/free。
    let source = concat!(
        "use std.assert\n",
        "use std.string\n",
        "main: () -> Void = {\n",
        "    mut s = \"\"\n",
        "    mut i = 0\n",
        "    while i < 200 {\n",
        "        s = s + \"Hello World!\"\n",
        "        i = i + 1\n",
        "    }\n",
        "    assert.assert(string.len(s) == 2400, \"loop fbip concat len\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "fbip_str_loop");
    assert_native_owned_rc_counts(source, "fbip_str_loop_rc", 1);
}

#[test]
fn test_native_loop_overwrite_mut_owned_locals_releases_previous_values() {
    // Arrange: 回归测试 — 循环内不读旧值直接覆写 `mut` String / Vec / Dict 局部槽、
    // 自赋值 `s = s`、共享别名拼接 COW、自拼接 `s = s + s` 及循环内 `match` 动态字符串，
    // 均必须保持结果正确、别名不被原地篡改且 RC 零泄漏。
    let source = concat!(
        "use std.assert\n",
        "use std.string\n",
        "Choice: Type = {\n",
        "    tag_a: (Int) -> Choice,\n",
        "    tag_b: () -> Choice,\n",
        "}\n",
        "main: () -> Void = {\n",
        "    mut s = \"init\" + \"!\"\n",
        "    mut xs = [1, 2]\n",
        "    mut d = {\"k\": 1}\n",
        "    mut m_str = \"seed\" + \"0\"\n",
        "    mut i = 0\n",
        "    while i < 20 {\n",
        "        s = \"a\" + \"b\"\n",
        "        s = s\n",
        "        xs = [i, i + 1]\n",
        "        d = {\"k\": i}\n",
        "        c = if i % 2 == 0 { Choice.tag_a(i) } else { Choice.tag_b() }\n",
        "        m_str = match c {\n",
        "            Choice.tag_a(_) -> \"even\" + \"_v\",\n",
        "            Choice.tag_b() -> \"odd\" + \"_v\",\n",
        "        }\n",
        "        i = i + 1\n",
        "    }\n",
        "    mut base = \"x\" + \"y\"\n",
        "    alias = base\n",
        "    base = base + \"z\"\n",
        "    assert.assert(alias == \"xy\", \"shared alias must stay intact after COW concat\")\n",
        "    assert.assert(base == \"xyz\", \"COW concat result\")\n",
        "    mut dup = \"a\" + \"b\"\n",
        "    dup = dup + dup\n",
        "    assert.assert(dup == \"abab\", \"self concat s = s + s\")\n",
        "    assert.assert(string.len(s) == 2, \"overwritten string len\")\n",
        "    assert.assert(m_str == \"odd_v\", \"loop match overwritten string\")\n",
        "    assert.assert(xs[0] == 19, \"overwritten vec elem\")\n",
        "    assert.assert(d[\"k\"] == 19, \"overwritten dict val\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "loop_overwrite_owned_locals");
}

#[test]
fn test_native_fbip_std_list_loop_reuses_vec_in_place_matches_vm() {
    // Arrange: 循环中对独占 `Vec(Int)` 反复执行 `list.append` / `list.set` / `list.pop`，
    // Perceus 局部槽窃取保证每次调用 `refcount == 1`，全程仅 1 个 Vec 堆对象（零拷贝复用）。
    let source = concat!(
        "use std.assert\n",
        "use std.list\n",
        "main: () -> Void = {\n",
        "    mut xs = [10]\n",
        "    mut i = 0\n",
        "    while i < 8 {\n",
        "        xs = list.append(xs, i)\n",
        "        i = i + 1\n",
        "    }\n",
        "    xs = list.set(xs, 0, 99)\n",
        "    xs = list.pop(xs)\n",
        "    assert.assert(list.len(xs) == 8, \"fbip list len\")\n",
        "    assert.assert(list.get(xs, 0) == 99, \"fbip list set 0\")\n",
        "    assert.assert(list.get(xs, 7) == 6, \"fbip list pop last\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "fbip_list_loop");
    assert_native_owned_rc_counts(source, "fbip_list_loop_rc", 1);
}
