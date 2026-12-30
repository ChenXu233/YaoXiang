//! `import_face.rs` 的单元测试（自源文件中 `mod tests` 迁出）

use super::*;
use crate::frontend::core::types::identity::Nominal;

#[test]
fn test_method_key_for_nominal_uses_module_and_definition_name() {
    // Arrange：有模块归属的身份（a.T）
    let face = ImportFace::default();
    let identity = Nominal::item("a", "T").expect("identity must be valid");
    // Act
    let key = face.method_key_for_nominal(&identity, "add");
    // Assert：直接得到 a.T.add，不经过本地名/导入表
    assert_eq!(
        key,
        Some(DefPath::method("a", "T", "add")),
        "qualified nominal must map to module-qualified method key"
    );
}

#[test]
fn test_method_key_for_nominal_flat_matches_string_path() {
    // Arrange：无模块归属（flat/幻名同形）
    let face = ImportFace::default();
    let identity = Nominal::flat("T").expect("flat identity must be valid");
    // Act
    let nominal_key = face.method_key_for_nominal(&identity, "add");
    let string_key = face.method_key(WrittenTypeName::from_ast("T"), "add");
    // Assert：flat 的 Nominal 路径与既有裸名路径逐字相同
    assert_eq!(
        nominal_key, string_key,
        "flat nominal must fall back to the bare-name method path"
    );
    assert_eq!(
        nominal_key,
        Some(DefPath::method("", "T", "add")),
        "flat nominal key must carry an empty module"
    );
}

#[test]
fn test_method_key_for_nominal_alias_uses_definition_identity() {
    // Arrange：别名导入 TempB → b.Temp；身份是定义侧 (b, Temp)
    let mut face = ImportFace::default();
    face.types.insert(
        "TempB".to_string(),
        TypeOrigin {
            module: "b".to_string(),
            target: "Temp".to_string(),
            declared: true,
        },
    );
    let identity = Nominal::item("b", "Temp").expect("identity must be valid");
    // Act
    let nominal_key = face.method_key_for_nominal(&identity, "add");
    let alias_key = face.method_key(WrittenTypeName::from_ast("TempB"), "add");
    // Assert：Nominal 入口与别名导入解析同一身份；定义名裸查不是同一事实
    assert_eq!(
        nominal_key, alias_key,
        "nominal path and alias import must resolve to the same definition identity"
    );
    assert_eq!(
        nominal_key,
        Some(DefPath::method("b", "Temp", "add")),
        "alias method key must use provider module plus definition name"
    );
    assert_ne!(
        nominal_key,
        face.method_key(WrittenTypeName::from_ast("Temp"), "add"),
        "bare definition name in the consumer is flat, not the imported identity"
    );
}

/// 写名域的守卫：混编消歧形态（`DefPath::project` 的重载后缀 `#N`）不是
/// 写出名——debug 构建必须炸出调用点（类型身份 §2.5：身份投影不得进写名解析）。
#[test]
#[should_panic(expected = "写名域拒绝投影指纹")]
fn test_written_type_name_rejects_disambiguated_projection() {
    let _ = WrittenTypeName::from_ast("Temp#1");
}
