//! `environment.rs` 的单元测试（自源文件中 `mod tests` 迁出）

use super::*;
use crate::frontend::core::types::mono::{Shape, StructBody};
use std::sync::Arc;

/// 造一个带模块化顶层身份的 PolyType（Struct{m.name = item(module, name)}）。
fn struct_poly(
    module: &str,
    name: &str,
) -> PolyType {
    PolyType::mono(MonoType::Struct(
        crate::frontend::core::types::StructType::new(
            Nominal::item(module, name).expect("identity must be valid"),
            Vec::new(),
            Arc::new(StructBody::new(
                Vec::new(),
                Vec::new(),
                HashMap::new(),
                Vec::new(),
            )),
            Shape::Synthetic,
        ),
    ))
}

#[test]
fn test_type_identity_index_and_entry_share_one_write_path() {
    // Arrange：类型表是唯一登记面（索引已移入表内，没有可旁路的第二条写路径）
    let mut env = TypeEnvironment::default();
    let identity = Nominal::item("m", "Bypass").expect("identity must be valid");
    let poly = struct_poly("m", "Bypass");
    // Act：表内插入
    env.types.insert("Bypass".to_string(), poly);
    // Assert：表项与派生索引同笔生成（不存在「表项进了表、索引没跟上」的中间态）
    assert!(
        env.types.get_by_identity(&identity).is_some(),
        "entry must be keyed by the declared identity"
    );
    assert_eq!(
        env.type_identity_index().get(&identity),
        Some(&"Bypass".to_string()),
        "derived identity index must be written on the same path as the entry"
    );
}

#[test]
fn test_type_identity_index_first_registration_wins() {
    // Arrange：同一身份用两个本地键登记，另加一条 flat（无模块）定义
    let mut env = TypeEnvironment::default();
    env.add_type("First".to_string(), struct_poly("m", "T"));
    env.add_type("Second".to_string(), struct_poly("m", "T"));
    env.add_type(
        "Flat".to_string(),
        PolyType::mono(MonoType::Struct(
            crate::frontend::core::types::StructType::new(
                Nominal::flat("Flat").expect("flat identity must be valid"),
                Vec::new(),
                Arc::new(StructBody::new(
                    Vec::new(),
                    Vec::new(),
                    HashMap::new(),
                    Vec::new(),
                )),
                Shape::Synthetic,
            ),
        )),
    );
    // Act
    let identity = Nominal::item("m", "T").expect("identity must be valid");
    let local = env.type_identity_index().get(&identity);
    // Assert：重复身份首登记为准；flat 定义不入索引；两个本地键都可查 types
    assert_eq!(
        local,
        Some(&"First".to_string()),
        "duplicate identity must keep the first registration"
    );
    assert_eq!(
        env.type_identity_index().len(),
        1,
        "flat definitions must not enter the identity index"
    );
    assert!(
        env.get_type("Second").is_some() && env.get_type("Flat").is_some(),
        "both local keys must remain queryable in env.types"
    );
}

#[test]
fn test_type_identity_forward_map_registers_alias_and_definition_keys() {
    // Arrange：同一身份 m.T 用别名 TempB 与定义名 Temp 双登记
    let mut env = TypeEnvironment::default();
    env.add_type("Temp".to_string(), struct_poly("m", "T"));
    env.add_type("TempB".to_string(), struct_poly("m", "T"));

    // Act
    let identity = Nominal::item("m", "T").expect("identity must be valid");
    let forward = env.type_identity_by_local_key();

    // Assert：两个写名都解析到同一身份（索引只留首个，第二键不落空）
    assert_eq!(
        forward.get("Temp"),
        Some(&identity),
        "definition-name key must resolve to its identity"
    );
    assert_eq!(
        forward.get("TempB"),
        Some(&identity),
        "alias key must resolve to the same identity (second key must not miss)"
    );
    assert_eq!(
        env.type_identity_index().get(&identity),
        Some(&"Temp".to_string()),
        "identity index keeps the first-written local key"
    );
}

#[test]
fn test_type_identity_forward_map_excludes_flat_and_first_registration_wins() {
    // Arrange：flat（无模块）定义 + 同一本地键重复登记（第二次换了身份）
    let mut env = TypeEnvironment::default();
    env.add_type(
        "Local".to_string(),
        PolyType::mono(MonoType::Struct(
            crate::frontend::core::types::StructType::new(
                Nominal::flat("Local").expect("flat identity must be valid"),
                Vec::new(),
                Arc::new(StructBody::new(
                    Vec::new(),
                    Vec::new(),
                    HashMap::new(),
                    Vec::new(),
                )),
                Shape::Synthetic,
            ),
        )),
    );
    env.add_type("Temp".to_string(), struct_poly("a", "T"));
    env.add_type("Temp".to_string(), struct_poly("b", "T"));

    // Act
    let forward = env.type_identity_by_local_key();
    let first = Nominal::item("a", "T").expect("a.T");
    let second = Nominal::item("b", "T").expect("b.T");

    // Assert：flat 不进正向表（合法回退平路径）；同一写名首登记为准
    assert!(
        !forward.contains_key("Local"),
        "flat definitions are not identities and must not enter the forward map"
    );
    assert_eq!(
        forward.get("Temp"),
        Some(&first),
        "same local key keeps the first registration (identity b.T must not overwrite)"
    );
    assert_ne!(
        forward.get("Temp"),
        Some(&second),
        "second registration of the same local key must not win"
    );
}
