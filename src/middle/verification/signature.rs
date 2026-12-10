//! 逻辑签名（RFC-027 §4.1 / RFC-027b §4）
//!
//! 原型只承载两件有消费者的数据：签名哈希与公理白名单。规则表（`rules`）与
//! 库清单（`libraries`）在证明项路径上没有消费者，按「无消费者不实现」留到
//! 步骤重放（RFC-027b §4 的外部 lemma 路径）落地时再加。
//!
//! 哈希输入是公理名的排序拼接：同一组公理必得同一字节，与声明顺序无关。
//! 这是 RFC-027b §2「同数据必同字节」的最小可兑现切片，不是完整签名编码。

use std::collections::BTreeSet;

use crate::middle::dep_core::term::ConstId;
use crate::util::content_hash::ContentHash;

/// 验证层的逻辑签名。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogicSignature {
    hash: ContentHash,
    axioms: BTreeSet<ConstId>,
}

impl LogicSignature {
    /// 用显式哈希与公理集构造（测试/跨签名复现用）。
    pub fn with_hash(
        hash: ContentHash,
        axioms: impl IntoIterator<Item = ConstId>,
    ) -> Self {
        LogicSignature {
            hash,
            axioms: axioms.into_iter().collect(),
        }
    }

    /// 由公理白名单派生签名哈希。
    pub fn of_axioms(axioms: impl IntoIterator<Item = ConstId>) -> Self {
        let axioms: BTreeSet<ConstId> = axioms.into_iter().collect();
        let mut text = String::from("yaoxiang-verification-signature-v1\n");
        for axiom in &axioms {
            text.push_str(axiom.as_str());
            text.push('\n');
        }
        LogicSignature {
            hash: ContentHash::of_text(&text),
            axioms,
        }
    }

    /// 签名哈希。
    pub fn hash(&self) -> ContentHash {
        self.hash
    }

    /// 该公理是否被本签名接受。
    pub fn admits_axiom(
        &self,
        name: &ConstId,
    ) -> bool {
        self.axioms.contains(name)
    }

    /// 公理白名单（诊断用）。
    pub fn axioms(&self) -> impl Iterator<Item = &ConstId> {
        self.axioms.iter()
    }
}
