//! 验证内核骨架（RFC-027 §4 / RFC-027b §4 / RFC-011c §5.8）
//!
//! 判定面是纯函数：同 `(签名, 证书, 义务)` 必得同裁决，不读时钟/文件/求解器。
//! 证明项检查交给 `dep_core::Kernel`（TCB-0）；本层只做三件机械检查：
//! 1. 证书签名哈希 == 当前签名哈希；
//! 2. 证书目标 == 义务目标；
//! 3. 证明项不引用未登记公理。
//!
//! 失败一律落 `Unproven`，不 panic、不 ICE；燃料耗尽落 `BudgetExceeded`。

use crate::middle::dep_core::check::{Checked, Kernel};
use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::error::CheckError;
use crate::middle::dep_core::reduce::whnf;
use crate::middle::dep_core::signature::{ConstDecl, Signature};
use crate::middle::dep_core::term::{Space, Term};

use super::certificate::{Certificate, CheckVerdict, CheckedCertificate, UnprovenReason};
use super::obligation::{Goal, Obligation};
use super::signature::LogicSignature;

/// 验证内核：逻辑签名 + 依赖类型内核。
pub struct VerificationKernel<'a> {
    logic: &'a LogicSignature,
    core_signature: &'a Signature,
    core: Kernel<'a>,
}

impl<'a> VerificationKernel<'a> {
    /// 构造内核并校验核心签名（TCB-1）。
    pub fn new(
        logic: &'a LogicSignature,
        core_signature: &'a Signature,
    ) -> Result<Self, CheckError> {
        let core = Kernel::new(core_signature)?;
        Ok(VerificationKernel {
            logic,
            core_signature,
            core,
        })
    }

    /// 用受限燃料构造（对抗/预算测试用）。
    pub fn with_fuel(
        logic: &'a LogicSignature,
        core_signature: &'a Signature,
        fuel: u64,
    ) -> Result<Self, CheckError> {
        let core = Kernel::with_fuel(core_signature, fuel)?;
        Ok(VerificationKernel {
            logic,
            core_signature,
            core,
        })
    }

    /// 逻辑签名。
    pub fn logic(&self) -> &LogicSignature {
        self.logic
    }

    /// 检查一个义务与证书。
    pub fn check(
        &self,
        obligation: &Obligation,
        certificate: &Certificate,
    ) -> CheckVerdict<CheckedCertificate> {
        if certificate.signature_hash() != self.logic.hash() {
            return CheckVerdict::Unproven(UnprovenReason::SignatureHashMismatch {
                expected: self.logic.hash(),
                found: certificate.signature_hash(),
            });
        }
        if certificate.goal() != obligation.goal() {
            return CheckVerdict::Unproven(UnprovenReason::GoalMismatch);
        }
        if let Some(name) = self.unregistered_axiom(certificate.witness()) {
            return CheckVerdict::Unproven(UnprovenReason::UnregisteredAxiom { name });
        }

        let context = obligation.context();
        let checked = match obligation.goal() {
            Goal::Prove(proposition) => self
                .core
                .check_proof(context, proposition, certificate.witness())
                .map(|proof| proof.proof),
            Goal::Check(ty) => self.check_against(context, certificate.witness(), ty),
        };
        match checked {
            Ok(witness) => CheckVerdict::Proved(CheckedCertificate::new(
                self.logic.hash(),
                obligation.goal().clone(),
                witness,
            )),
            Err(CheckError::FuelExhausted) => {
                CheckVerdict::Unproven(UnprovenReason::BudgetExceeded)
            }
            Err(error) => CheckVerdict::Unproven(UnprovenReason::Kernel { error }),
        }
    }

    /// 检查一个类型/类型族是否良构（规则 1 的 `Check` 用）。
    ///
    /// 接受 `Sort` 或末结果落在 `Sort` 的 Π 望远镜；其余一律 `Unproven`。
    pub fn check_type(
        &self,
        context: &Context,
        ty: &Term,
    ) -> CheckVerdict<Checked> {
        let inferred = match self.core.infer(context, ty) {
            Ok(inferred) => inferred,
            Err(CheckError::FuelExhausted) => {
                return CheckVerdict::Unproven(UnprovenReason::BudgetExceeded);
            }
            Err(error) => return CheckVerdict::Unproven(UnprovenReason::Kernel { error }),
        };
        match self.is_type_kind(&inferred) {
            Ok(true) => match self.core.check(context, ty, &inferred) {
                Ok(checked) => CheckVerdict::Proved(checked),
                Err(CheckError::FuelExhausted) => {
                    CheckVerdict::Unproven(UnprovenReason::BudgetExceeded)
                }
                Err(error) => CheckVerdict::Unproven(UnprovenReason::Kernel { error }),
            },
            Ok(false) => CheckVerdict::Unproven(UnprovenReason::Kernel {
                error: CheckError::NotAType { found: ty.clone() },
            }),
            Err(CheckError::FuelExhausted) => {
                CheckVerdict::Unproven(UnprovenReason::BudgetExceeded)
            }
            Err(error) => CheckVerdict::Unproven(UnprovenReason::Kernel { error }),
        }
    }

    fn check_against(
        &self,
        context: &Context,
        witness: &Term,
        ty: &Term,
    ) -> Result<Checked, CheckError> {
        match self.core.space_of(context, ty)? {
            Some(Space::Proof) => self
                .core
                .check_proof(context, ty, witness)
                .map(|proof| proof.proof),
            _ => self.core.check(context, witness, ty),
        }
    }

    fn is_type_kind(
        &self,
        ty: &Term,
    ) -> Result<bool, CheckError> {
        let mut current = whnf(&self.core, ty)?;
        loop {
            match current {
                Term::Sort(_) => return Ok(true),
                Term::Pi(_, _, codomain) => {
                    current = whnf(&self.core, &codomain)?;
                }
                _ => return Ok(false),
            }
        }
    }

    /// 证明项里是否出现未登记公理。
    fn unregistered_axiom(
        &self,
        witness: &Term,
    ) -> Option<String> {
        let mut constants = Vec::new();
        witness.collect_consts(&mut constants);
        for name in constants {
            let is_axiom = matches!(
                self.core_signature.const_decl(&name),
                Some(ConstDecl::Axiom { .. })
            );
            if is_axiom && !self.logic.admits_axiom(&name) {
                return Some(name.as_str().to_string());
            }
        }
        None
    }
}
