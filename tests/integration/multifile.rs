//! RFC-029 多文件模块编排端到端测试
//!
//! 验证跨文件 `use` 导入：本地模块的类型与函数能被另一个文件导入、构造、调用并正确执行。
//! 正确性用语言内 `assert` 验证——断言失败会使 `run_project` 返回 Err。
//! 发现语义（#247）：沿 use 追踪 + 双根解析（导入者目录优先，项目根兑底）。
//! 入口语义：RFC-029f（Bin 入口按绑定存在性判定、值 main 初始化期求值，#388 定案）。

/// 在临时目录写入多文件项目并运行入口文件，返回运行结果（错误为调试文本）。
///
/// 夹具带 manifest（Bin 语义）：4.10.3 后 rootless = Script 语义（不自动调
/// main，#413），而本文件测的是 RFC-029 项目编排的入口语义（Bin 自动入口）。
fn run_project(
    files: &[(&str, &str)],
    entry: &str,
) -> Result<(), String> {
    let dir = tempfile::tempdir().expect("create tempdir");
    std::fs::write(
        dir.path().join("yaoxiang.toml"),
        "[package]\nname = \"t\"\nversion = \"0.1.0\"\n",
    )
    .expect("write manifest");
    for (name, content) in files {
        let path = dir.path().join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent dirs");
        }
        std::fs::write(&path, content).expect("write source file");
    }
    yaoxiang::run_project(&dir.path().join(entry)).map_err(|e| format!("{:?}", e))
}

/// 同 `run_project`，任何编译/运行/断言失败都会 panic（带项目内容上下文）。
fn run_project_ok(
    files: &[(&str, &str)],
    entry: &str,
) {
    run_project(files, entry)
        .unwrap_or_else(|e| panic!("run_project failed for entry {entry}:\n{e}"));
}

#[test]
fn test_multifile_use_type_and_function() {
    let lib = r#"
Point: Type = { x: Float, y: Float }

distance: (a: Point, b: Point) -> Float = (a, b) => {
    dx = a.x - b.x
    dy = a.y - b.y
    return dx * dx + dy * dy
}
"#;
    let main = r#"
use std.assert
use lib.{Point, distance}

main = () => {
    p = Point(1.0, 2.0)
    q = Point(4.0, 6.0)
    d = distance(p, q)
    assert.assert(d == 25.0, "distance should be 25")
}
"#;
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_use_type_only() {
    let lib = r#"
Point: Type = { x: Float, y: Float }
"#;
    let main = r#"
use std.assert
use lib.{Point}

main = () => {
    p = Point(3.0, 4.0)
    assert.assert(p.x == 3.0, "p.x should be 3")
    assert.assert(p.y == 4.0, "p.y should be 4")
}
"#;
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_use_constant() {
    let lib = r#"
value: Int = 7
"#;
    let main = r#"
use std.assert
use lib.{value}

main = () => {
    assert.assert(value == 7, "value should be 7")
}
"#;
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_use_type_with_method() {
    // 跨文件方法绑定：lib.yx 定义 Point 及其方法，main.yx 导入 Point 并调用方法。
    // 验证跨文件 type_bindings（方法调用脱糖需要的绑定信息）被预注册到 IR 生成上下文。
    let lib = r#"
Point: Type = { x: Float, y: Float }

Point.get_x: (self: &Point) -> Float = {
    return self.x
}

Point.norm_sq: (self: &Point) -> Float = {
    return self.x * self.x + self.y * self.y
}
"#;
    let main = r#"
use std.assert
use lib.{Point}

main = () => {
    p = Point(3.0, 4.0)
    x = p.get_x()
    n = p.norm_sq()
    assert.assert(x == 3.0, "cross-file get_x should return 3.0")
    assert.assert(n == 25.0, "cross-file norm_sq should return 25.0")
}
"#;
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
}

#[test]
fn test_single_file_via_project_path() {
    // 单文件项目（无本地 use）走编排路径也应正常
    let main = r#"
use std.assert

main = () => {
    assert.assert(42 == 42, "trivial")
}
"#;
    run_project_ok(&[("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_same_name_coexist() {
    // 两个文件各自定义同名顶层函数 helper——module=record 语义下它们是不同
    // record 的字段（a.helper / b.helper），限定名使其在扁平函数表中共存。
    // 各自内部调用 helper() 必须解析到自己的那份（限定前会静默互相覆盖，
    // 导致 use_a/use_b 返回同一个值）。
    let a = r#"
helper: () -> Int = () => {
    return 1
}

use_a: () -> Int = () => {
    return helper()
}
"#;
    let b = r#"
helper: () -> Int = () => {
    return 2
}

use_b: () -> Int = () => {
    return helper()
}
"#;
    let main = r#"
use std.assert
use a.{use_a}
use b.{use_b}

main = () => {
    assert.assert(use_a() == 1, "a.helper should return 1")
    assert.assert(use_b() == 2, "b.helper should return 2")
}
"#;
    run_project_ok(&[("a.yx", a), ("b.yx", b), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_whole_module_namespace_call() {
    // #243：`use lib`（整体导入）后 `lib.helper()` 限定调用。
    // typecheck 把 `lib` 注册为模块 record 变量，IR 生成经 user_namespaces
    // 识别为命名空间调用并解析为限定名 `lib.helper` / `lib.add`。
    let lib = r#"
helper: () -> Int = () => {
    return 42
}

add: (a: Int, b: Int) -> Int = (a, b) => {
    return a + b
}
"#;
    let main = r#"
use std.assert
use lib

main = () => {
    assert.assert(lib.helper() == 42, "lib.helper should return 42")
    assert.assert(lib.add(3, 4) == 7, "lib.add(3,4) should be 7")
}
"#;
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_same_type_name_coexist() {
    // #244：两个文件各自定义同名类型 Point——module=record 语义下 a.Point / b.Point
    // 是不同 record 的字段，限定名使构造器与 vtable 在扁平函数表中共存。
    // 各自内部构造 Point(...) 必须解析到自己的限定构造器（限定前构造器撞名）。
    // 注：把两个同名类型同时导入同一文件需要导入别名（#245，未实现），故这里
    // 验证“各自文件内部使用同名类型”这条核心路径。
    let a = r#"
Point: Type = { x: Float, y: Float }

make_a: () -> Float = () => {
    p = Point(1.0, 2.0)
    return p.x + p.y
}
"#;
    let b = r#"
Point: Type = { x: Float, z: Float }

make_b: () -> Float = () => {
    p = Point(3.0, 4.0)
    return p.x + p.z
}
"#;
    let main = r#"
use std.assert
use a.{make_a}
use b.{make_b}

main = () => {
    assert.assert(make_a() == 3.0, "a.Point(1,2) x+y should be 3.0")
    assert.assert(make_b() == 7.0, "b.Point(3,4) x+z should be 7.0")
}
"#;
    run_project_ok(&[("a.yx", a), ("b.yx", b), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_use_item_inline_alias() {
    // #245：`use lib.{helper as double}` 内联别名，别名参与限定调用。
    let lib = r#"
helper: (x: Int) -> Int = (x) => {
    return x * 2
}
"#;
    let main = r#"
use std.assert
use lib.{helper as double}

main = () => {
    assert.assert(double(21) == 42, "double(21) should be 42")
}
"#;
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_use_item_mixed_alias_and_plain() {
    // #245：混合导入——带别名项与原名项共存。
    let lib = r#"
Point: Type = { x: Float }

helper: (x: Int) -> Int = (x) => {
    return x * 2
}
"#;
    let main = r#"
use std.assert
use lib.{helper as double, Point}

main = () => {
    p = Point(3.0)
    assert.assert(p.x == 3.0, "p.x should be 3")
    assert.assert(double(21) == 42, "double(21) should be 42")
}
"#;
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_use_type_alias_constructor() {
    // #245：类型别名——`use lib.{Point as P}` 后构造调用经别名解析。
    let lib = r#"
Point: Type = { x: Float }
"#;
    let main = r#"
use std.assert
use lib.{Point as P}

main = () => {
    p = P(3.0)
    assert.assert(p.x == 3.0, "p.x should be 3")
}
"#;
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
}

// ─────────────────────────────────────────────────────────────────────────────
//  / issue #504：导入类型的返回注解身份
//
// 病史锚（#504）：跨单元函数返回**别名引入**的导入类型时，返回注解与实得类型
// 不可判等——E1012（返回位）+ E1002（赋值位）、exit 1。规范来源：RFC-029
// §导入（use 是唯一跨单元名引入机制）；判据 = 导入项签名里引用的定义单元
// 类型名，按 use 登记改绑到本地名后与注解同源。
// ─────────────────────────────────────────────────────────────────────────────

/// #504 夹具的 b 单元：定义 Temp 并导出返回它的函数。
const TEMP_LIB: &str = r#"
Temp: Type = { v: Float }

make_b: () -> Temp = () => {
    Temp(2.0)
}
"#;

#[test]
fn test_multifile_use_type_alias_fn_return_annotation_matches_defining_type() {
    // #504 主锚（E1002 赋值位）：main 经 `Temp as TempB` 别名引入后写
    // `u: TempB = make_b()`。修复前签名返回位是定义单元裸名 `Temp`、注解是
    // 本地名 `TempB`，裸名判等判异 ⇒ E1002、exit 1；修复后导入面把签名里的
    // 裸名引用按 use 登记改绑到本地名，两侧同源 ⇒ 编译通过且值正确。
    // Arrange
    let main = r#"
use std.assert
use b.{Temp as TempB, make_b}

u: TempB = make_b()

main = () => {
    assert.assert(u.v == 2.0, "u.v should be 2.0")
}
"#;

    // Act / Assert
    run_project_ok(&[("b.yx", TEMP_LIB), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_use_type_alias_wrap_fn_return_annotation_matches_call_result() {
    // #504 锚（E1012 返回位）：main 内包装函数的返回注解写别名 TempB、体返回
    // make_b() 的实得值。修复前注解 TypeRef("TempB") 与调用产物签名携带的裸名
    // TypeRef("Temp") 判异 ⇒ E1012（返回类型不匹配）、exit 1。
    // Arrange
    let main = r#"
use std.assert
use b.{Temp as TempB, make_b}

wrap: () -> TempB = () => {
    make_b()
}

u: TempB = wrap()

main = () => {
    assert.assert(u.v == 2.0, "u.v should be 2.0")
}
"#;

    // Act / Assert
    run_project_ok(&[("b.yx", TEMP_LIB), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_use_type_plain_import_fn_return_annotation_unchanged() {
    // 对照锚：非别名导入（本地名 = 定义名）的返回注解，改绑前（今日已绿）后
    // 行为一致——恒等改名零行为变化，防止接线把已绿面弄红。
    // Arrange
    let main = r#"
use std.assert
use b.{Temp, make_b}

u: Temp = make_b()

main = () => {
    assert.assert(u.v == 2.0, "u.v should be 2.0")
}
"#;

    // Act / Assert
    run_project_ok(&[("b.yx", TEMP_LIB), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_use_type_alias_constructor_annotation_chain_unchanged() {
    // 对照锚：别名构造器 + 别名注解链（修前已绿——注册面双名镜像路径），
    // 改绑接线后零行为变化。
    // Arrange
    let lib = r#"
Temp: Type = { v: Float }
"#;
    let main = r#"
use std.assert
use b.{Temp as TempB}

x: TempB = TempB(2.0)
y: TempB = x

main = () => {
    assert.assert(y.v == 2.0, "y.v should be 2.0")
}
"#;

    // Act / Assert
    run_project_ok(&[("b.yx", lib), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_cross_unit_same_named_type_alias_imports_stay_distinct() {
    // 守卫锚：b.Temp 与 c.Temp 同名异型。别名引入后 make_c 的返回值进 TempB
    // 注解**必须仍被拒绝**——修前因裸名 `Temp` 与别名 `TempB` 判异而拒绝；
    // 改绑后 make_c 的返回位落在本地名 `TempC`，与 `TempB` 仍判异。语义不变，
    // 防止「按名判等」把跨单元同名类型误判同型（过宽回归）。
    // Arrange
    let b = r#"
Temp: Type = { v: Float }

make_b: () -> Temp = () => {
    Temp(1.0)
}
"#;
    let c = r#"
Temp: Type = { w: Int }

make_c: () -> Temp = () => {
    Temp(2)
}
"#;
    let main = r#"
use b.{Temp as TempB, make_b}
use c.{Temp as TempC, make_c}

x: TempB = make_c()

main = () => {
    print(x.v)
}
"#;

    // Act
    let err = run_project(&[("b.yx", b), ("c.yx", c), ("main.yx", main)], "main.yx")
        .expect_err("cross-unit same-named types must stay distinct: TempB != TempC");

    // Assert
    assert!(
        err.contains("E1002"),
        "assignment across distinct same-named types must be E1002, got:\n{err}"
    );
    // 显示口径（类型身份补条款 / 方案 B）：同一条诊断里同名不同身份 ⇒ 参与冲突的
    // 名字一律限定到定义模块（`DefPath::project` 点号形态），不得再输出两个
    // 不可区分的 `Temp`。
    assert!(
        err.contains("b.Temp") && err.contains("c.Temp"),
        "same-named distinct types must be qualified in the diagnostic , got:\n{err}"
    );
}

/// 显示口径（类型身份补条款 / 方案 B）的 API 契约：只限定冲突裸名，默认口径不变。
///
/// 直接驱动 `MonoType::type_name()` 与 `render_type_names`——渲染唯一实现的两个
/// 出口；`type_name()` 被 IR 键 / 单态化 / 快照消费，必须逐字节保持裸名。
/// 用例属渲染契约而非端到端语义，家目录放本文件以复用同名类型语境；
/// `src/frontend/core/types/tests/` 不在本任务 inScope（契约范围外）。
#[test]
fn test_render_type_names_qualifies_only_conflicting_bare_names() {
    use yaoxiang::frontend::core::types::identity::Nominal;
    use yaoxiang::frontend::core::types::mono::{render_type_names, MonoType};

    // Arrange：同名不同模块（两个身份）、同名同身份、无模块平路径。
    let a_t = MonoType::TypeRef(Nominal::item("a", "T").expect("a.T 合法"));
    let b_t = MonoType::TypeRef(Nominal::item("b", "T").expect("b.T 合法"));
    let flat_t = MonoType::TypeRef(Nominal::flat("T").expect("平路径合法"));

    // Assert：默认口径不变；冲突集合内全部限定；同身份重复不触发；平路径保持裸名。
    assert_eq!(
        a_t.type_name(),
        "T",
        "type_name 默认口径必须仍是裸名（IR 键 / 快照依赖）"
    );
    assert_eq!(
        b_t.type_name(),
        "T",
        "type_name 默认口径必须仍是裸名（IR 键 / 快照依赖）"
    );
    assert_eq!(
        render_type_names(&[&a_t, &b_t]),
        vec!["a.T".to_string(), "b.T".to_string()],
        "同名不同身份必须限定（类型身份显示口径）"
    );
    assert_eq!(
        render_type_names(&[&a_t, &a_t]),
        vec!["T".to_string(), "T".to_string()],
        "同一身份重复出现不构成冲突，保持裸名"
    );
    assert_eq!(
        render_type_names(&[&flat_t, &a_t]),
        vec!["T".to_string(), "a.T".to_string()],
        "平路径（内建 / 幻名 / 未声明）投影即裸名，只有模块身份限定"
    );
}

/// 递归口径：冲突判定覆盖嵌套实参（`List(a.T)` vs `List(b.T)`），不只顶层头。
#[test]
fn test_render_type_names_recurses_into_nested_arguments() {
    use yaoxiang::frontend::core::types::identity::Nominal;
    use yaoxiang::frontend::core::types::mono::{render_type_names, MonoType};

    // Arrange
    let list_of = |module: &str| MonoType::Generic {
        name: Nominal::flat("List").expect("List 平路径合法"),
        args: vec![MonoType::TypeRef(
            Nominal::item(module, "T").expect("T 合法"),
        )],
    };
    let a = list_of("a");
    let b = list_of("b");

    // Act
    let names = render_type_names(&[&a, &b]);

    // Assert：嵌套名义名参与冲突判定并各自限定；容器名（平路径）保持裸名。
    assert_eq!(
        names,
        vec!["List(a.T)".to_string(), "List(b.T)".to_string()],
        "嵌套实参同名不同身份必须限定，容器名保持裸名"
    );
}

/// 递归口径端到端：`x: List(a.T) = mk()` 的 E1002 两侧嵌套实参必须限定。
#[test]
fn test_multifile_same_named_type_nested_in_list_is_qualified_in_diagnostic() {
    // Arrange：a.T 与 b.T 同名不同身份；诊断两侧都提到嵌套实参 `T`——
    // 容器不同（Dict vs Vec）先触发 E1002，递归口径还必须区分两个嵌套 `T`。
    let a = r#"
T: Type = { v: Float }
"#;
    let b = r#"
T: Type = { v: Float }

mk: () -> List(T) = () => {
    return []
}
"#;
    let main = r#"
use a.{T}
use b.{T as TB, mk}

x: Dict(String, T) = mk()

main = () => {}
"#;

    // Act
    let err = run_project(&[("a.yx", a), ("b.yx", b), ("main.yx", main)], "main.yx")
        .expect_err("Dict(string, a.T) vs Vec(b.T) must stay distinct (E1002)");

    // Assert：嵌套实参按定义模块限定（递归口径），容器名保持裸名。
    assert!(
        err.contains("Dict(string, a.T)") && err.contains("Vec(b.T)"),
        "nested same-named arguments must be qualified (recursive display policy), got:\n{err}"
    );
}

/// F1（repair round 2）：E1011（实现形参标注）与 E1099（接口方法签名）的
/// expected/found 都是双类型参数，必须一次性走冲突限定渲染——跨单元同名
/// `a.T` vs `b.T` 在消息里各带限定名，而不是两个不可区分的 `T`。
#[test]
fn test_multifile_same_named_type_param_and_signature_diagnostics_are_qualified() {
    // Arrange：两个模块各定义同名 T；main 用别名引入另一个 T，分别制造
    // E1011（声明形参 T vs 实现形参 TB）与 E1099（接口签名 T vs 实现签名 TB）。
    let a = "T: Type = { v: Float }\n";
    let b = "T: Type = { w: Int }\n";
    let param_mismatch = r#"
use a.{T}
use b.{T as TB}

f: (x: T) -> Int = (x: TB) => {
    return 0
}

main = () => {}
"#;
    let signature_mismatch = r#"
use a.{T}
use b.{T as TB}

Animal: (Self: Type) -> Type = {
    speak: (self: Self) -> T,
}
Dog: Type = {
    name: String,
    Animal(Dog),
}
Dog.speak: (self: Dog) -> TB = {
    return TB(2)
}

main = () => {}
"#;

    // Act
    let e1011 = run_project(
        &[("a.yx", a), ("b.yx", b), ("main.yx", param_mismatch)],
        "main.yx",
    )
    .expect_err("跨单元同名形参标注必须报 E1011");
    let e1099 = run_project(
        &[("a.yx", a), ("b.yx", b), ("main.yx", signature_mismatch)],
        "main.yx",
    )
    .expect_err("跨单元同名接口方法签名必须报 E1099");

    // Assert：E1011 的 expected/found 各自限定；E1099 签名内的嵌套名同样限定。
    assert!(
        e1011.contains("E1011") && e1011.contains("a.T") && e1011.contains("b.T"),
        "E1011 两侧同名类型必须限定显示（类型身份显示口径），got:\n{e1011}"
    );
    assert!(
        e1099.contains("E1099")
            && e1099.contains("fn(Dog) -> a.T")
            && e1099.contains("fn(Dog) -> b.T"),
        "E1099 签名内嵌套同名类型必须限定显示（类型身份显示口径），got:\n{e1099}"
    );
}

#[test]
fn test_multifile_use_type_alias_separate_use_statements_fn_return_annotation_matches() {
    // 3.24.3 t3 F4（先红后绿）：改绑表按条 use 构建时，函数与其返回类型分离
    // 两条 use 引入（make_b 先、Temp as TempB 后），签名裸名不改绑 ⇒ E1002
    // 假拒绝（探针实测）。修复后改绑表为本单元全部类型导入的合集（按来源
    // 模块分域）⇒ 任一条 use 的导入点都取到全域，两侧同源。
    // Arrange
    let main = r#"
use std.assert
use b.{make_b}
use b.{Temp as TempB}

u: TempB = make_b()

main = () => {
    assert.assert(u.v == 2.0, "u.v should be 2.0")
}
"#;

    // Act / Assert
    run_project_ok(&[("b.yx", TEMP_LIB), ("main.yx", main)], "main.yx");
}

/// 3.24.3 t3 F3 夹具的 b 单元：接口、实现类型、未实现类型与两个构造函数。
const WIDGET_LIB: &str = r#"
Drawable: Type = { draw: () -> Void }

Widget: Type = { name: String, Drawable }

Stray: Type = { other: Int }

make_widget: () -> Widget = () => {
    Widget("w")
}

make_stray: () -> Stray = () => {
    Stray(1)
}
"#;

#[test]
fn test_multifile_use_interface_alias_impl_assign_matches_defining_interface() {
    // 3.24.3 t3 F3（先红后绿）：接口实现名是名义名位（语义与 TypeRef 引用体
    // 同）——别名导入接口后，实现类型赋给接口类型变量的判定按本地名同源。
    // 修复前类型载荷保留定义单元裸名 `Drawable`，注解是本地名 `D`，
    // Struct-vs-TypeRef 判等臂（`s.interfaces.contains`）判异 ⇒ E1002（探针实测）。
    // Arrange
    let main = r#"
use b.{Drawable as D, Widget, make_widget}

w: D = make_widget()

main = () => {
    print("ok")
}
"#;

    // Act / Assert
    run_project_ok(&[("b.yx", WIDGET_LIB), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_use_interface_plain_import_impl_assign_unchanged() {
    // 对照锚：非别名导入接口（本地名 = 定义名）的赋值判定，改绑接线后
    // 行为一致——恒等改名零行为变化，防止接线把已绿面弄红。
    // Arrange
    let main = r#"
use b.{Drawable, Widget, make_widget}

w: Drawable = make_widget()

main = () => {
    print("ok")
}
"#;

    // Act / Assert
    run_project_ok(&[("b.yx", WIDGET_LIB), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_use_interface_alias_non_impl_type_still_rejected() {
    // 守卫锚：改绑不放宽判等——导入但未实现接口的类型赋给接口位仍被拒。
    // 修复面只在「实现名同源」，接口成员判定照旧。
    // Arrange
    let main = r#"
use b.{Drawable as D, Stray, make_stray}

s: D = make_stray()

main = () => {
    print("ok")
}
"#;

    // Act
    let err = run_project(&[("b.yx", WIDGET_LIB), ("main.yx", main)], "main.yx")
        .expect_err("a type without the interface must stay rejected at an interface annotation");

    // Assert
    assert!(
        err.contains("E1002"),
        "assigning a non-implementing type to an interface annotation must be E1002, got:\n{err}"
    );
}

#[test]
fn test_multifile_cross_unit_method_overload_resolves_by_argument_type() {
    //  / #464：跨单元（registry 解析）方法调用的同名重载按**实参类型**决议。
    // 判据（先红后绿）：修复前调用方 env 没有定义单元的候选表 ⇒ 决议段整段跳过、
    // 退回跨单元单值绑定表（同名定义 last-wins）⇒ p.scale(2) 落到 String 候选上
    // 报 E1002「期望 string，实际 int64」，两条调用根本无法通过编译；修复后按实参
    // 逐候选决议 ⇒ 两条调用各自命中对应候选并跑出各自的值。
    // Arrange - lib 定义两个同名同序（参数个数相同）重载，声明序 0=Int / 1=String
    let lib = r#"
Point: Type = { x: Float, y: Float }

Point.scale: (self: &Point, k: Int) -> Float = (self, k) => {
    return self.x * k
}

Point.scale: (self: &Point, s: String) -> Float = (self, s) => {
    return self.x + 100.0
}
"#;
    let main = r#"
use std.assert
use lib.{Point}

main = () => {
    p = Point(3.0, 4.0)
    a: Float = p.scale(2)
    b: Float = p.scale("x")
    assert.assert(a == 6.0, "Int 实参必须命中声明序 0 的候选（self.x * k）")
    assert.assert(b == 103.0, "String 实参必须命中声明序 1 的候选（self.x + 100.0）")
}
"#;

    // Act & Assert - 编译到执行全链：两条调用各自命中正确候选
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
}

///  / issue #465（先红后绿，值级断言）：两个编译单元各自定义同名类型
/// `Temp` 与同名方法 `Temp.tag`（实现可区分：a = v+1.0、b = v*10.0），入口用内联
/// 别名引入 b 的类型。构造一向正确，但派发名此前取「裸名归属单元」⇒ `u.tag()`
/// 走 a 的 `v+1.0`（得 3.0）。修复后按接收者**写出的类型名**归因到定义单元 b。
#[test]
fn test_multifile_cross_unit_same_named_type_alias_dispatches_to_defining_unit() {
    // Arrange - a / b 各自同名类型 + 同名方法，入口经 `use b.{Temp as TempB}` 引入 b
    let a = r#"
Temp: Type = { v: Float }

Temp.tag: (self: &Temp) -> Float = (self) => {
    self.v + 1.0
}
"#;
    let b = r#"
Temp: Type = { v: Float }

Temp.tag: (self: &Temp) -> Float = (self) => {
    self.v * 10.0
}
"#;
    let main = r#"
use std.assert
use a.{Temp}
use b.{Temp as TempB}

main = () => {
    t = Temp(1.0)
    u = TempB(2.0)
    x: Float = t.tag()
    y: Float = u.tag()
    assert.assert(x == 2.0, "a.Temp.tag -> v+1")
    assert.assert(y == 20.0, "b.Temp.tag -> v*10（派发必须落定义单元 b）")
}
"#;

    // Act & Assert - 编译到执行全链：两个实例各走各自单元的实现
    run_project_ok(&[("a.yx", a), ("b.yx", b), ("main.yx", main)], "main.yx");
}

///  / issue #465（模块限定构造形态）：`b.Temp()` 之后的 `.tag` 同样
/// 必须派发到 b 单元（与内联别名同一归因判据的另一条写出形态）。
#[test]
fn test_multifile_cross_unit_same_named_type_qualified_dispatches_to_defining_unit() {
    // Arrange - 整体导入 `use b`，类型用限定名构造
    let a = r#"
Temp: Type = { v: Float }

Temp.tag: (self: &Temp) -> Float = (self) => {
    self.v + 1.0
}
"#;
    let b = r#"
Temp: Type = { v: Float }

Temp.tag: (self: &Temp) -> Float = (self) => {
    self.v * 10.0
}
"#;
    let main = r#"
use std.assert
use a.{Temp}
use b

main = () => {
    t = Temp(1.0)
    u = b.Temp(2.0)
    x: Float = t.tag()
    y: Float = u.tag()
    assert.assert(x == 2.0, "a.Temp.tag -> v+1")
    assert.assert(y == 20.0, "b.Temp.tag -> v*10（限定构造同样归定义单元）")
}
"#;

    // Act & Assert
    run_project_ok(&[("a.yx", a), ("b.yx", b), ("main.yx", main)], "main.yx");
}

///  / issue #465 阴性对照：两单元类型名不同 ⇒ 派发各归其位（本次归因改动
/// 不得让「本来就正确」的跨单元方法调用串味）。
#[test]
fn test_multifile_cross_unit_distinct_type_names_still_dispatch_correctly() {
    // Arrange - b 的类型叫 Other
    let a = r#"
Temp: Type = { v: Float }

Temp.tag: (self: &Temp) -> Float = (self) => {
    self.v + 1.0
}
"#;
    let b = r#"
Other: Type = { v: Float }

Other.tag: (self: &Other) -> Float = (self) => {
    self.v * 10.0
}
"#;
    let main = r#"
use std.assert
use a.{Temp}
use b.{Other}

main = () => {
    t = Temp(1.0)
    u = Other(2.0)
    x: Float = t.tag()
    y: Float = u.tag()
    assert.assert(x == 2.0, "a.Temp.tag -> v+1")
    assert.assert(y == 20.0, "Other.tag -> v*10")
}
"#;

    // Act & Assert
    run_project_ok(&[("a.yx", a), ("b.yx", b), ("main.yx", main)], "main.yx");
}
///  修复轮 R1 / issue #465（先红后绿，值级断言）：**算子接口**两臂
/// （Index / Equal）同样必须派发到定义单元。修复前 `u[0]` 走 a 的 `v+1.0`（3.0）、
/// `u == u` 走 a 的 `true`——两臂拼调用名时用的是 typecheck 过来的短类型名。
/// 类型身份起 a.Temp 与 b.Temp 是**不同名义类型**，`==` 只在同型两侧成立
/// （旧夹具的 `u == t` 靠裸名混同取 b 的 equal，那是 L3 要消除的串味）。
/// 语义修正分流：**B 类收紧**（原先被混同的静默错派改为类型错误；两臂仍各与
/// 自身比较，判据覆盖不变）。
#[test]
fn test_multifile_cross_unit_same_named_type_operator_arms_dispatch_to_defining_unit() {
    // Arrange - 两单元同名类型各带 Index / Equal（a = v+1/true、b = v*10/false）
    let a = r#"
Temp: Type = { v: Float, Index(Temp, Int, Float), Equal(Temp, Temp) }

Temp.index: (self: &Temp, key: &Int) -> Float = (self, key) => {
    self.v + 1.0
}

Temp.equal: (self: &Temp, other: &Temp) -> Bool = (self, other) => {
    true
}
"#;
    let b = r#"
Temp: Type = { v: Float, Index(Temp, Int, Float), Equal(Temp, Temp) }

Temp.index: (self: &Temp, key: &Int) -> Float = (self, key) => {
    self.v * 10.0
}

Temp.equal: (self: &Temp, other: &Temp) -> Bool = (self, other) => {
    false
}
"#;
    let main = r#"
use std.assert
use a.{Temp}
use b.{Temp as TempB}

main = () => {
    t = Temp(1.0)
    u = TempB(2.0)
    x: Float = u[0]
    same: Bool = u == u
    rev: Bool = t == t
    assert.assert(x == 20.0, "u[0] 必须走 b.Temp.index（v*10）")
    assert.assert(!same, "u == u（b 侧）必须走 b.Temp.equal（false）")
    assert.assert(rev, "t == t（a 侧）必须走 a.Temp.equal（true）")
}
"#;

    // Act & Assert
    run_project_ok(&[("a.yx", a), ("b.yx", b), ("main.yx", main)], "main.yx");
}

///  修复轮 R2 / issue #465（先红后绿）：**已限定名不得二次解析**。
///
/// 模块键 `p.q`（`p/q.yx`）+ 入口另有一个未使用的模块别名 `use other as p` ⇒
/// 修复前归属判定把权威限定名 `p.q.Temp` 再过一遍命名空间解析，首段 `p` 被别名表
/// 改写成 `other` ⇒ 类型导出判定失败 ⇒ 回落裸名前缀 ⇒ `u.tag()` 走 a（3.0）。
#[test]
fn test_multifile_qualified_module_key_not_rewritten_by_namespace_alias() {
    // Arrange - 裸名属主 a 与 p.q 各定义同名类型；`use other as p` 是未使用的别名
    let a = r#"
Temp: Type = { v: Float }

Temp.tag: (self: &Temp) -> Float = (self) => {
    self.v + 1.0
}
"#;
    let other = r#"
Filler: Type = { z: Int }
"#;
    let pq = r#"
Temp: Type = { v: Float }

Temp.tag: (self: &Temp) -> Float = (self) => {
    self.v * 10.0
}
"#;
    let main = r#"
use std.assert
use a.{Temp}
use p.q.{Temp as TempQ}
use other as p

main = () => {
    t = Temp(1.0)
    u = TempQ(2.0)
    x: Float = t.tag()
    y: Float = u.tag()
    assert.assert(x == 2.0, "a.Temp.tag -> v+1")
    assert.assert(y == 20.0, "p.q.Temp.tag -> v*10（限定名不得被别名二次解析）")
}
"#;

    // Act & Assert
    run_project_ok(
        &[
            ("a.yx", a),
            ("other.yx", other),
            ("p/q.yx", pq),
            ("main.yx", main),
        ],
        "main.yx",
    );
}
#[test]
fn test_multifile_subdir_entry_imports_project_root_module() {
    // Arrange - 入口在 tests/ 子目录，lib 在项目根（yaoxiang.toml 标记项目根）
    let toml = "[project]\nname = \"demo\"\n";
    let lib = r#"
helper: (x: Int) -> Int = (x) => {
    return x * 2
}
"#;
    let test = r#"
use std.assert
use lib.{helper}

main = () => {
    assert.assert(helper(21) == 42, "helper(21) should be 42")
}
"#;

    // Act & Assert - 双根解析：导入者目录未命中，项目根兜底命中（RFC-036 测试场景）
    run_project_ok(
        &[
            ("yaoxiang.toml", toml),
            ("lib.yx", lib),
            ("tests/math_test.yx", test),
        ],
        "tests/math_test.yx",
    );
}

#[test]
fn test_multifile_importer_dir_module_wins_over_project_root() {
    // Arrange - tests/ 与项目根各有一个 lib.yx，helper 行为不同（*3 vs *2）以区分命中者
    let toml = "[project]\nname = \"demo\"\n";
    let root_lib = r#"
helper: (x: Int) -> Int = (x) => {
    return x * 2
}
"#;
    let local_lib = r#"
helper: (x: Int) -> Int = (x) => {
    return x * 3
}
"#;
    let test = r#"
use std.assert
use lib.{helper}

main = () => {
    assert.assert(helper(21) == 63, "importer-dir lib should win: helper(21) == 63")
}
"#;

    // Act & Assert - 双根第一规则：导入者目录优先；根上的同名模块不可达即忽略
    run_project_ok(
        &[
            ("yaoxiang.toml", toml),
            ("lib.yx", root_lib),
            ("tests/lib.yx", local_lib),
            ("tests/math_test.yx", test),
        ],
        "tests/math_test.yx",
    );
}

#[test]
fn test_multifile_unrelated_broken_file_does_not_block_run() {
    // Arrange - 项目中存在与入口无关的坏文件（目录递归时代会阻塞整个编译）
    let main = r#"
use std.assert

main = () => {
    assert.assert(1 + 1 == 2, "math still works")
}
"#;
    let broken = "this is not valid yaoxiang (((";

    // Act & Assert - use 追踪下不可达文件不参与编译（#247）
    run_project_ok(&[("main.yx", main), ("broken.yx", broken)], "main.yx");
}

#[test]
fn test_multifile_transitive_imports_discovered() {
    // Arrange - main → a → b 传递依赖链
    let b = r#"
fb: () -> Int = () => {
    return 42
}
"#;
    let a = r#"
use b.{fb}

fa: () -> Int = () => {
    return fb()
}
"#;
    let main = r#"
use std.assert
use a.{fa}

main = () => {
    assert.assert(fa() == 42, "transitive fa() should be 42")
}
"#;

    // Act & Assert - BFS 沿 use 逐层发现
    run_project_ok(&[("main.yx", main), ("a.yx", a), ("b.yx", b)], "main.yx");
}

#[test]
fn test_multifile_same_module_key_from_two_roots_is_ambiguity_error() {
    // Arrange - main 命中项目根的 lib；sub/consumer 按导入者目录命中 sub/lib——
    // 两个不同文件得到同一模块键 "lib"
    let toml = "[project]\nname = \"demo\"\n";
    let main = r#"
use lib.{helper}
use sub.consumer

main = () => {
    println(helper(1))
}
"#;
    let root_lib = r#"
helper: (x: Int) -> Int = (x) => {
    return x * 2
}
"#;
    let consumer = r#"
use lib.{helper}

consume: (x: Int) -> Int = (x) => {
    return helper(x)
}
"#;
    let sub_lib = r#"
helper: (x: Int) -> Int = (x) => {
    return x * 3
}
"#;

    // Act
    let result = run_project(
        &[
            ("yaoxiang.toml", toml),
            ("main.yx", main),
            ("lib.yx", root_lib),
            ("sub/consumer.yx", consumer),
            ("sub/lib.yx", sub_lib),
        ],
        "main.yx",
    );

    // Assert - 歧义必须显式报错，而非静默遮蔽其一
    let err = result.expect_err("同名模块键来自两个根，应报歧义错误");
    assert!(
        err.contains("歧义") || err.contains("Ambigu"),
        "错误应说明模块键歧义，实际: {err}"
    );
}

// T5：跨文件顶层绑定（全局槽位）

/// 入口 main 是**无注解块值绑定**的多文件项目（#388 定案：入口按绑定存在性）。
///
/// 该形态在 B 方案（33f2ebbe）后落全局槽位而非函数表，T4 原始入口检查曾
/// 报 E3021「入口不是函数」。定案后值 main 在初始化期求值即执行——这是
/// 「Script 顶层语句包进 main 迁入 Bin」的自然迁移形态。
#[test]
fn test_multifile_entry_value_main_block_binding() {
    // Arrange - lib 导出函数，入口文件以无注解块 main 调用它
    let lib = r#"
answer: () -> Int = () => {
    return 42
}
"#;
    let main = r#"
use std.assert
use lib.{answer}

main = {
    assert.assert(answer() == 42, "answer should be 42")
}
"#;

    // Act & Assert - 值 main 合法入口，断言在初始化期真实执行
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
}

/// 跨文件块值绑定：`x: Int = { 5 }` 在 lib 中定义，入口文件读取。
///
/// 覆盖 T2（块值运行时初始化）+ T5（跨文件槽位布局）。内容决定类型下
/// 非 Fn 注解的块值是**值绑定**，故它占全局槽位而非函数表。
#[test]
fn test_multifile_use_block_value_binding() {
    let lib = "x: Int = { 5 }\n";
    let main = r#"
use std.assert
use lib.{x}

main = () => {
    assert.assert(x == 5, "跨文件块值绑定应为 5")
}
"#;
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
}

/// 跨文件前向引用：lib 的绑定依赖另一个后声明的绑定。
///
/// 覆盖 T3 拓扑排序在跨文件场景的行为——每个文件的初始化序列各自有序，
/// 文件间按发现顺序（被依赖者先）。
#[test]
fn test_multifile_forward_reference_in_lib() {
    let lib = r#"
derived: Int = base * 3
base: Int = 7
"#;
    let main = r#"
use std.assert
use lib.{derived}

main = () => {
    assert.assert(derived == 21, "跨文件前向引用应为 21")
}
"#;
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
}

/// 议题 2 基石：跨模块和类型传播。
/// lib 定义和类型（变体构造器 + match 解构），main 导入后使用——
/// 要求导入方 typecheck 环境拥有 generic_type_defs / sum_types /
/// 接口实现登记（Export 通道此前完全不携带，导入方全部落空）。
#[test]
fn test_multifile_sum_type_cross_module() {
    let lib = r#"
Shape: Type = {
    circle: (Float) -> Shape,
    square: (String) -> Shape,
}
"#;
    let main = r#"
use std.assert
use lib.{Shape}

main = () => {
    c = Shape.circle(2.0)
    v = match c {
        circle(r) -> r,
        square(_) -> 0.0,
    }
    assert.assert(v == 2.0, "cross-module sum type ctor + match")
}
"#;
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
}

/// 同上，但走**整体导入**（`use lib`）——类型导出按自身名补镜像，
/// 裸名 `Shape` 直接可用（预置退役后 std.result 的实际用法）。
#[test]
fn test_multifile_sum_type_whole_import() {
    let lib = r#"
Shape: Type = {
    circle: (Float) -> Shape,
    square: (String) -> Shape,
}
"#;
    let main = r#"
use std.assert
use lib

main = () => {
    s = Shape.square("hi")
    v = match s {
        circle(r) -> r,
        square(_) -> 1.0,
    }
    assert.assert(v == 1.0, "whole-import sum type ctor + match")
}
"#;
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
}

// === #396/#397：namespace 数据访问（`use lib;` 后 `lib.member` 表达式位置取值）===
//
// 规范来源：语言参考 modules.md §3.1（顶层绑定一律可导入，整体导入经模块名
// 访问）+ RFC-029 模块语义（导出面 / 名字解析归 Resolver）。
//
// 此前只有调用位置有 namespace 降级，`lib.v` 落到「普通字段访问」→ 对 `lib`
// 的变量读取 → E3006 内部错误。修复后与 `use lib.{v}` 花括号导入同一数据面
// （跨文件全局布局按限定名登记 → Load Global；函数值物化为 MakeClosure）。

/// `lib.typed_v`：有标注常量的整体导入数据访问，真跑取值。
#[test]
fn test_namespace_data_typed_constant() {
    // Arrange：lib 导出有标注常量，main 整体导入后表达式位置访问
    let lib = r#"
typed_v: Int = 42
"#;
    let main = r#"
use std.assert
use lib

main = () => {
    assert.assert(lib.typed_v == 42, "lib.typed_v should be 42")
}
"#;

    // Act：run_project 编译到 IR 并执行入口
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Assert：yx 侧 assert.assert(lib.typed_v == 42) 已在执行中验证
}

/// `lib.untyped_v`：无标注常量（修复 #397 后进入导出面）。
#[test]
fn test_namespace_data_unannotated_constant() {
    // Arrange：lib 导出无标注常量
    let lib = r#"
untyped_v = 7
"#;
    let main = r#"
use std.assert
use lib

main = () => {
    assert.assert(lib.untyped_v == 7, "lib.untyped_v should be 7")
}
"#;

    // Act：run_project 编译到 IR 并执行入口
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Assert：yx 侧 assert.assert(lib.untyped_v == 7) 已在执行中验证
}

/// `lib.greet` 作一等值：函数成员物化为闭包后仍可调用。
#[test]
fn test_namespace_data_function_as_value() {
    // Arrange：lib 导出函数，main 把它绑给局部名再调用
    let lib = r#"
greet: () -> Int = () => { 5 }
"#;
    let main = r#"
use std.assert
use lib

main = () => {
    f = lib.greet
    assert.assert(f() == 5, "lib.greet as value should be callable")
}
"#;

    // Act：run_project 编译到 IR 并执行入口
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Assert：yx 侧 assert.assert(f() == 5) 已在执行中验证
}

/// `lib.Point(1, 2)`：类型构造经整体导入仍然可用（回归防线）。
#[test]
fn test_namespace_data_constructor_still_works() {
    // Arrange：lib 导出类型，main 整体导入后限定构造
    let lib = r#"
Point: Type = { x: Int, y: Int }
"#;
    let main = r#"
use std.assert
use lib

main = () => {
    p = lib.Point(1, 2)
    assert.assert(p.x == 1, "lib.Point ctor should work")
}
"#;

    // Act：run_project 编译到 IR 并执行入口
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Assert：yx 侧 assert.assert(p.x == 1) 已在执行中验证
}

/// 无标注绑定初始化式引用**其他模块**（`use other;` 后 `v = other.greet()`）：
/// 收割路径加工 use 后照常进导出面（#397 闭环）。
#[test]
fn test_namespace_data_cross_module_initializer() {
    // Arrange：other 导出函数，lib 无标注绑定其返回值，main 整体导入 lib
    let other = r#"
greet: () -> Int = () => { 5 }
"#;
    let lib = r#"
use other

v = other.greet()
"#;
    let main = r#"
use std.assert
use lib

main = () => {
    assert.assert(lib.v == 5, "lib.v should be 5 (cross-module initializer)")
}
"#;

    // Act：run_project 编译到 IR 并执行入口
    run_project_ok(
        &[("other.yx", other), ("lib.yx", lib), ("main.yx", main)],
        "main.yx",
    );

    // Assert：yx 侧 assert.assert(lib.v == 5) 已在执行中验证
}

/// 前向引用：无标注绑定引用**后置**绑定（`b = a + 1` 中 a 在后），
/// 收割按 pass3 同款 T3 占位机制解析，不因声明序退化。
#[test]
fn test_namespace_data_forward_reference() {
    // Arrange：b 引用后置的 a
    let lib = r#"
b = a + 1
a: Int = 2
"#;
    let main = r#"
use std.assert
use lib

main = () => {
    assert.assert(lib.b == 3, "lib.b should be 3 (forward reference)")
}
"#;

    // Act：run_project 编译到 IR 并执行入口
    run_project_ok(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Assert：yx 侧 assert.assert(lib.b == 3) 已在执行中验证
}

/// 跨文件导入的**函数类型值**按名调用走间接调用。
///
/// `f = double` 是值绑定（占 lib 的全局槽位、不进函数表）。调用点此前被当成
/// 静态函数名，运行期按 `lib.f` 查扁平函数表落空（`E6006 Native function not
/// found: lib.f`）；修复后调用形态判据经 `use_alias_value_slot` 认出它是值，
/// 发射 `LoadGlobal` + `CallDyn`。
#[test]
fn test_multifile_imported_fn_value_call_by_name_uses_indirect_call() {
    // Arrange：lib 导出函数类型值 f；main 由 use 导入后按名调用
    let lib = r#"
double: (x: Int) -> Int = (x) => x * 2

f = double
"#;
    let main = r#"
use std.assert
use lib.{f}

main = () => {
    assert.assert(f(3) == 6, "imported function value called by name must run the bound function")
}
"#;

    // Act
    let result = run_project(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Assert
    assert!(
        result.is_ok(),
        "跨文件导入的函数类型值按名调用应走间接调用（此前 E6006 Native function not found: lib.f）：{result:?}"
    );
}

/// `use lib.{f as g}` 内联别名形态——别名解析到同一个跨文件值，
/// 调用同样走间接调用。
#[test]
fn test_multifile_imported_fn_value_call_by_name_with_as_alias_uses_indirect_call() {
    // Arrange：main 用 `as g` 给导入的函数类型值起别名，再按别名调用
    let lib = r#"
double: (x: Int) -> Int = (x) => x * 2

f = double
"#;
    let main = r#"
use std.assert
use lib.{f as g}

main = () => {
    assert.assert(g(3) == 6, "aliased import of a function value must run the bound function")
}
"#;

    // Act
    let result = run_project(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Assert
    assert!(
        result.is_ok(),
        "`use lib.{{f as g}}` 的函数类型值按名调用应走间接调用（此前 E6006 lib.f）：{result:?}"
    );
}

///  回归防线：导入的**函数定义**（进函数表）不因值臂扩展被当成值，
/// 仍按名静态调用。
#[test]
fn test_multifile_imported_function_definition_still_calls_statically() {
    // Arrange：lib 导出函数 double 与值绑定 f；main 只导入函数定义
    let lib = r#"
double: (x: Int) -> Int = (x) => x * 2

f = double
"#;
    let main = r#"
use std.assert
use lib.{double}

main = () => {
    assert.assert(double(3) == 6, "imported function definition must still call statically")
}
"#;

    // Act
    let result = run_project(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Assert
    assert!(
        result.is_ok(),
        "导入的函数定义仍须走静态调用（值臂不得误伤函数表条目）：{result:?}"
    );
}

/// `use lib`（整体导入）后的**限定名调用** `lib.f(3)`——`f` 是函数
/// 类型值（占全局槽位、不进函数表）。此前走 FieldAccess callee 的命名空间分支
/// 发射静态 `Call "lib.f"`，运行期按扁平函数表查名落空（`E6006 Native function
/// not found: lib.f`）；修复后限定名若落在值绑定槽位则 `LoadGlobal` + `CallDyn`。
///
/// 同项目内保留三条对照：命名空间**数据**访问 `lib.v`、命名空间**静态函数**
/// 调用 `lib.add`、方法调用 `p.get_x()`——值臂不得误伤任何一条。
#[test]
fn test_multifile_namespace_qualified_fn_value_call_uses_indirect_call() {
    // Arrange：lib 导出函数类型值 f、数据 v、函数定义 add、带方法的类型 Point
    let lib = r#"
double: (x: Int) -> Int = (x) => x * 2

f = double

v: Int = 5

add: (a: Int, b: Int) -> Int = (a, b) => a + b

Point: Type = { x: Int }

Point.get_x: (self: &Point) -> Int = (self) => self.x
"#;
    let main = r#"
use std.assert
use lib
use lib.{Point}

main = () => {
    assert.assert(lib.f(3) == 6, "namespace-qualified function value call must run the bound function")
    assert.assert(lib.v == 5, "namespace data access must still read the global slot")
    assert.assert(lib.add(3, 4) == 7, "namespace function definition must still call statically")
    p = Point(7)
    assert.assert(p.get_x() == 7, "method call must still dispatch through the method path")
}
"#;

    // Act
    let result = run_project(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Assert
    assert!(
        result.is_ok(),
        "use lib 整体导入后的限定名调用 lib.f(3) 应走间接调用（此前 E6006 Native function not found: lib.f）：{result:?}"
    );
}

///  产物判据：该调用点的 IR 形态是 `LoadGlobal` + `CallDyn`，
/// 且不存在以 `lib.f` 为名字的静态 `Call`（那正是运行期 E6006 的来源）。
#[test]
fn test_multifile_namespace_qualified_fn_value_call_emits_call_dyn() {
    use yaoxiang::frontend::module::orchestrator::compile_project;
    use yaoxiang::middle::ir::ir::{ConstValue, FunctionBody, Instruction, Operand};

    // Arrange：与行为测试同一项目形态
    let dir = tempfile::tempdir().expect("create tempdir");
    std::fs::write(
        dir.path().join("yaoxiang.toml"),
        "[package]\nname = \"t\"\nversion = \"0.1.0\"\n",
    )
    .expect("write manifest");
    std::fs::write(
        dir.path().join("lib.yx"),
        "double: (x: Int) -> Int = (x) => x * 2\n\nf = double\n",
    )
    .expect("write lib");
    std::fs::write(
        dir.path().join("main.yx"),
        "use std.assert\nuse lib\n\nmain = () => {\n    assert.assert(lib.f(3) == 6, \"namespace call\")\n}\n",
    )
    .expect("write main");

    // Act
    let (ir, _diagnostics) = compile_project(
        &dir.path().join("main.yx"),
        yaoxiang::frontend::CompileConfig::default(),
    )
    .expect("compile project");

    // Assert
    let mut has_call_dyn = false;
    let mut static_calls: Vec<String> = Vec::new();
    for func in &ir.functions {
        let FunctionBody::Code { blocks, .. } = &func.body else {
            continue;
        };
        for block in blocks {
            for instr in &block.instructions {
                match instr {
                    Instruction::CallDyn { .. } => has_call_dyn = true,
                    Instruction::Call {
                        func: Operand::Const(ConstValue::String(name)),
                        ..
                    } => static_calls.push(name.clone()),
                    _ => {}
                }
            }
        }
    }
    assert!(
        has_call_dyn,
        "限定名调用函数类型值应发射 CallDyn（间接调用），实际静态调用: {static_calls:?}"
    );
    assert!(
        !static_calls.iter().any(|name| name == "lib.f"),
        "不得再以 lib.f 为名字发静态 Call（运行期会 E6006 Native function not found）：{static_calls:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// #500：导入环内读未初始化顶层值——运行期 E6007 的消息带初始化顺序 hint
// ─────────────────────────────────────────────────────────────────────────────

/// #500 主锚（运行期）：三模块导入环（main → zlib → zother → zlib）中 main 的
/// 顶层绑定读 zlib.z_val、main() 里拿它与 Int 比较——环内初始化顺序不可判定
/// 使 z_val 尚未写入，运行期比较操作数为 Void，落 E6007 通用运行时错误
///（RFC-013：ExecutorError 未映射变体统一落点）。
///
/// 判据：stderr 含 E6007 **且**消息带初始化顺序 hint 的两段关键片段——
/// 观测陈述段（Void 通常来自未初始化读）与 W1007 指引段（编译期环告警）。
/// 修前（issue #500 报告时）消息只有 type mismatch 文本，用户被引向错误方向，
/// 本测试在那时红。hint 走 E6007 的 message 参数（单轨渲染链：
/// exec_compare 兜底臂 → ExecutorError::Type → runtime_error(message) →
/// locales 模板），不动 help 静态模板。
#[test]
fn test_multifile_import_cycle_void_comparison_runtime_hint_points_to_init_order() {
    // Arrange：tempdir 落 manifest 项目——issue #500 报告的复现形态
    //（zlib 与 zother 互相 use 成环，两者顶层值互读，main 只依赖 zlib）
    let dir = tempfile::tempdir().expect("create tempdir");
    std::fs::write(
        dir.path().join("yaoxiang.toml"),
        "[package]\nname = \"t\"\nversion = \"0.1.0\"\n",
    )
    .expect("write manifest");
    std::fs::write(
        dir.path().join("zlib.yx"),
        "use zother.{o_val}\n\nz_val: Int = o_val\n",
    )
    .expect("write zlib.yx");
    std::fs::write(
        dir.path().join("zother.yx"),
        "use zlib.{z_val}\n\no_val: Int = 1\n",
    )
    .expect("write zother.yx");
    std::fs::write(
        dir.path().join("main.yx"),
        "use std.assert\nuse zlib.{z_val}\n\nm_val: Int = z_val\n\nmain = () => {\n    assert.assert(m_val == 1, \"probe\")\n}\n",
    )
    .expect("write main.yx");

    // Act：CLI run 子进程——断言面是用户看到的 stderr 渲染文本
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_yaoxiang-rs"))
        .arg("run")
        .arg(dir.path().join("main.yx"))
        .output()
        .expect("spawn yaoxiang-rs run");
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    // Assert：运行期失败；E6007 码出现；hint 两段关键片段各断一次
    //（观测陈述段 + W1007 指引段，只断其一不足以钉住完整引导链）
    assert!(
        output.status.code().unwrap_or(-1) != 0,
        "环内读未初始化顶层值必须运行期失败，实际退出成功:\nSTDERR:\n{stderr}"
    );
    assert!(
        stderr.contains("E6007"),
        "stderr 必须含 E6007 码，实际:\n{stderr}"
    );
    assert!(
        stderr.contains(
            "a Void operand usually means a top-level value was read before initialization"
        ),
        "E6007 消息必须带观测陈述段（Void 通常来自未初始化读），实际:\n{stderr}"
    );
    assert!(
        stderr.contains("W1007"),
        "E6007 消息必须指回编译期 W1007（环内初始化顺序），实际:\n{stderr}"
    );
}

/// #500 反向锚（集成面）：比较类型不匹配**无 Void 操作数**时，E6007 消息必须
/// **不含** hint——hint 的触发面只有 Void 操作数。
///
/// 夹具沿革：2026-11-13 建锚时跨类型**相等**比较（`1 == "a"`）编译期放行
/// （`infer_equality` 对非记录类型吞掉 unify 结果）、运行期落 E6007，是当时
/// 唯一能端到端构造「无 Void 比较类型不匹配」的形态；建锚注释即写明——若
/// 未来 Eq 也按比较纪律编译期拒绝，本锚随该语义修正同步迁移。issue #549
/// （2026-11-20 用户裁决甲案）收口了该差异：`1 == "a"` 现已编译期拒绝（编译
/// 期面由 check.rs 的 #549 锚组钉住），本锚夹具换用仍合法触达运行期兜底臂的
/// 形态——`Any` 槽位（unify 顶部类型规则放行）在运行期携带异型值。四条断言
/// （E6007 出现 + 消息主体裸 type mismatch + 无 hint + 无 W1007）逐字不变。
#[test]
fn test_multifile_comparison_mismatch_without_void_message_has_no_hint() {
    // Arrange：单文件 script。`f(1, "a")` 经 Any 形参槽位把异型值带进函数体内的
    // `a == b`（编译期 Any == Any 放行，运行期 Int vs String 落兜底臂）
    let dir = tempfile::tempdir().expect("create tempdir");
    let entry = dir.path().join("main.yx");
    std::fs::write(
        &entry,
        "f: (a: Any, b: Any) -> Bool = (a, b) => {\n    return a == b\n}\nx = f(1, \"a\")\n",
    )
    .expect("write main.yx");

    // Act
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_yaoxiang-rs"))
        .arg("run")
        .arg(&entry)
        .output()
        .expect("spawn yaoxiang-rs run");
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    // Assert：E6007 出现且消息主体是裸 type mismatch；hint 关键片段不得出现
    assert!(
        output.status.code().unwrap_or(-1) != 0,
        "无 Void 的比较类型不匹配必须运行期失败，实际退出成功:\nSTDERR:\n{stderr}"
    );
    assert!(
        stderr.contains("E6007"),
        "stderr 必须含 E6007 码，实际:\n{stderr}"
    );
    assert!(
        stderr.contains(r#"type mismatch in comparison Eq: Int(1) vs String("a")"#),
        "E6007 消息主体必须保持裸 type mismatch 文本，实际:\n{stderr}"
    );
    assert!(
        !stderr.contains("read before initialization"),
        "无 Void 操作数的比较错误不得携带初始化顺序 hint，实际:\n{stderr}"
    );
    assert!(
        !stderr.contains("W1007"),
        "无 Void 操作数的比较错误不得引用 W1007，实际:\n{stderr}"
    );
}

#[test]
fn test_multifile_shadowed_std_short_name_resolves_per_unit() {
    // #477（用户裁决乙案）：两个单元各自定义与 std native 短名同名
    // 的函数 `read`（std.os.read，`read(file: &File, n: Int) -> String`）并裸名
    // 调用——各单元的调用必须解析到**自己单元**的定义（互不劫持、native 不抢
    // 派发），与 check 面（sema 按作用域解析到用户函数）一致。
    // 修前形态：lower 面 resolve_function_name 只认「类型名优先」，函数名落到
    // std 短名映射臂被改写成 std.os.read——B 的裸名调用被 native 劫持（实参
    // 形态兼容时 native 静默执行给错误值，不兼容时运行期 E6007）。A 的定义
    // 一臂静态不可达：B 的裸名 read 落 std.os.read，B 的 rename 表只含 B
    // 自己的函数、前缀不命中原样保留——劫持源只能由 native 或 #577（同短名
    // 多来源无 tie-break 的随机源）构成。
    // 对照：限定名调用（os.read 走 namespace 臂）不受影响，仍派发 native。
    let a = r#"
read: (String) -> String = (s) => f"a-{s}"

call_read: (String) -> String = (s) => read(s)
"#;
    let b = r#"
read: (String) -> String = (s) => f"b-{s}"

call_read: (String) -> String = (s) => read(s)
"#;
    let main = r#"
use std.assert
use a.{read as a_read, call_read as a_call_read}
use b.{call_read as b_call_read}

main = () => {
    assert.assert(a_read("x") == "a-x", "A's read must resolve to A's definition")
    assert.assert(a_call_read("x") == "a-x", "A's internal bare call must resolve to A")
    assert.assert(b_call_read("y") == "b-y", "B's bare call must not be hijacked by A or native")
}
"#;
    run_project_ok(&[("a.yx", a), ("b.yx", b), ("main.yx", main)], "main.yx");
}

#[test]
fn test_multifile_generic_identity_return_local_shared_releases_once() {
    // Arrange：库模块定义泛型恒等函数，入口模块导入后传 LocalShared 并接收返回值。
    let lib = r#"
id: (T: Type) -> (x: T) -> T = x
"#;
    let main = r#"
use std.ownership
use lib.{id}

main = () => {
    shared = ownership.LocalShared.new(7)
    holder = id(shared)
    return
}
"#;

    // Act
    let result = run_project(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Assert
    assert!(
        result.is_ok(),
        "跨模块泛型恒等函数返回 LocalShared 不得重复释放: {result:?}"
    );
}

#[test]
fn test_multifile_generic_alias_return_local_shared_releases_once() {
    // Arrange：库模块的泛型函数经单次定义具名局部别名原样返回形参，入口模块导入调用。
    let lib = r#"
via_alias: (T: Type) -> (x: T) -> T = (x) => { y = x; return y }
"#;
    let main = r#"
use std.ownership
use lib.{via_alias}

main = () => {
    shared = ownership.LocalShared.new(7)
    holder = via_alias(shared)
    return
}
"#;

    // Act
    let result = run_project(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Assert
    assert!(
        result.is_ok(),
        "跨模块泛型具名局部别名返回 LocalShared 不得重复释放: {result:?}"
    );
}

#[test]
fn test_multifile_generic_indirect_function_value_return_local_shared_releases_once() {
    // Arrange：库模块泛型恒等函数被入口模块导入并绑定到本地函数值 g，再经 g 间接调用。
    let lib = r#"
id: (T: Type) -> (x: T) -> T = x
"#;
    let main = r#"
use std.ownership
use lib.{id}

main = () => {
    g = id
    shared = ownership.LocalShared.new(7)
    holder = g(shared)
    return
}
"#;

    // Act
    let result = run_project(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Assert
    assert!(
        result.is_ok(),
        "跨模块泛型函数值间接调用返回 LocalShared 不得重复释放: {result:?}"
    );
}

#[test]
fn test_multifile_generic_consume_void_releases_argument_control() {
    // Arrange：库模块泛型 consume 返回 Void，入口模块传 LocalShared；不是恒等返回，补偿不得扩大。
    let lib = r#"
consume: (T: Type) -> (x: T) -> Void = (x) => { return }
"#;
    let main = r#"
use std.ownership
use lib.{consume}

main = () => {
    shared = ownership.LocalShared.new(7)
    consume(shared)
    return
}
"#;

    // Act
    let result = run_project(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Assert
    assert!(
        result.is_ok(),
        "跨模块泛型 consume(Void) 必须保持原有实参释放行为: {result:?}"
    );
}

#[test]
fn test_multifile_generic_conditional_different_sources_not_over_compensated() {
    use yaoxiang::frontend::module::orchestrator::compile_project;
    use yaoxiang::middle::ir::ir::{ConstValue, FunctionBody, Instruction, Operand};

    // Arrange：库模块泛型函数按条件返回不同形参（a 或 b），结构数据流必须保守不判恒等。
    let lib = r#"
choose: (T: Type) -> (a: T, b: T) -> T = (a, b) => { match true { true -> { return a }, false -> { return b } } }
"#;
    let main = r#"
use std.ownership
use lib.{choose}

main = () => {
    first = ownership.LocalShared.new(1)
    second = ownership.LocalShared.new(2)
    holder = choose(first, second)
    return
}
"#;
    let dir = tempfile::tempdir().expect("create tempdir");
    std::fs::write(
        dir.path().join("yaoxiang.toml"),
        "[package]\nname = \"t\"\nversion = \"0.1.0\"\n",
    )
    .expect("write manifest");
    std::fs::write(dir.path().join("lib.yx"), lib).expect("write lib");
    std::fs::write(dir.path().join("main.yx"), main).expect("write main");
    let config = yaoxiang::frontend::CompileConfig {
        mono: yaoxiang::frontend::MonoConfig {
            enabled: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let (ir, _) = compile_project(&dir.path().join("main.yx"), config).expect("compile project");

    // Act
    let main_fn = ir
        .functions
        .iter()
        .find(|func| func.name == "main.main" || func.name == "main")
        .expect("linked IR must contain main function");
    let FunctionBody::Code { blocks, .. } = &main_fn.body else {
        panic!("main must have a Code body");
    };
    let mut choose_args: Option<Vec<Operand>> = None;
    let mut value_drop_args: std::collections::HashSet<u32> = std::collections::HashSet::new();
    for block in blocks {
        for instr in &block.instructions {
            if let Instruction::Call {
                func: Operand::Const(ConstValue::String(name)),
                args,
                ..
            } = instr
            {
                if name == "lib.choose" {
                    choose_args = Some(args.clone());
                } else if name == "std.ownership.LocalShared.drop" {
                    if let Some(Operand::Value(id)) = args.first() {
                        value_drop_args.insert(id.0);
                    }
                }
            }
        }
    }

    // Assert：不同来源不得被判恒等，因此两个实参临时值的 typed-drop 都必须保留。
    let args = choose_args.expect("linked main must call lib.choose");
    assert_eq!(
        args.len(),
        2,
        "lib.choose call must still pass both arguments"
    );
    for arg in &args {
        let Operand::Value(id) = arg else {
            panic!("lib.choose argument must be an SSA Value: {arg:?}");
        };
        assert!(
            value_drop_args.contains(&id.0),
            "conditional different-source generic call must keep argument Value{} drop: drops={value_drop_args:?}",
            id.0
        );
    }
}
