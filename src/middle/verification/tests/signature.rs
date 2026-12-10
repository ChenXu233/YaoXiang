//! 逻辑签名测试 — RFC-027 §4.1、RFC-027b §2/§4
//!
//! 判据：同数据必同哈希（公理顺序无关）；公理白名单只接受登记名。

use crate::middle::dep_core::term::ConstId;
use crate::middle::verification::signature::LogicSignature;
use crate::util::content_hash::ContentHash;

#[test]
fn test_logic_signature_hash_is_order_independent() {
    // Arrange
    let first = LogicSignature::of_axioms([ConstId::new("a"), ConstId::new("b")]);
    let second = LogicSignature::of_axioms([ConstId::new("b"), ConstId::new("a")]);

    // Act & Assert
    assert_eq!(
        first.hash(),
        second.hash(),
        "同一组公理的签名哈希必须与声明顺序无关"
    );
}

#[test]
fn test_logic_signature_hash_changes_with_axiom_set() {
    // Arrange
    let first = LogicSignature::of_axioms([ConstId::new("a")]);
    let second = LogicSignature::of_axioms([ConstId::new("b")]);

    // Act & Assert
    assert_ne!(
        first.hash(),
        second.hash(),
        "不同公理集必须得到不同签名哈希"
    );
}

#[test]
fn test_logic_signature_admits_only_registered_axiom() {
    // Arrange
    let signature = LogicSignature::of_axioms([ConstId::new("trusted")]);

    // Act & Assert
    assert_eq!(signature.axioms().count(), 1, "公理白名单应能枚举");
    assert!(
        signature.admits_axiom(&ConstId::new("trusted")),
        "登记过的公理应被接受"
    );
    assert!(
        !signature.admits_axiom(&ConstId::new("other")),
        "未登记的公理不得被接受"
    );
}

#[test]
fn test_logic_signature_with_explicit_hash_preserves_hash() {
    // Arrange
    let hash = ContentHash::of_text("pinned-signature");

    // Act
    let signature = LogicSignature::with_hash(hash, []);

    // Assert
    assert_eq!(signature.hash(), hash, "显式哈希必须原样保留");
}
