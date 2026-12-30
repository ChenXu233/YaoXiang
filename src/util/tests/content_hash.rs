//! `content_hash.rs` 的单元测试（自源文件中 `mod tests` 迁出）

use super::ContentHash;

#[test]
fn test_content_hash_display_is_64_lowercase_hex() {
    // Arrange + Act
    let hash = ContentHash::of_text("abc");
    let hex = hash.to_hex();

    // Assert
    assert_eq!(hex.len(), 64, "SHA-256 十六进制必须是 64 位；实际: {hex}");
    assert!(
        hex.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
        "只允许小写十六进制；实际: {hex}"
    );
    assert_eq!(hash.to_string(), hex, "Display 必须与 to_hex 同形");
}

#[test]
fn test_content_hash_of_text_matches_known_sha256() {
    // Arrange + Act
    let hash = ContentHash::of_text("abc");

    // Assert
    assert_eq!(
        hash.to_hex(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        "ContentHash 必须是标准 SHA-256"
    );
}
