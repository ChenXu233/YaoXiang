//! Typecheck 模块测试 — 基于语言规范 §3 & RFC-010/011
//!
//! 测试覆盖：
//! - §3.1-§3.17: 类型系统
//! - §6: 函数定义
//! - RFC-010: 统一类型语法
//! - RFC-011: 泛型系统设计
//!
//! 单文件模块测试：
//! - checker: TypeChecker 主检查器
//! - environment: TypeEnvironment 类型环境
//! - signature: 签名解析
//! - types: 类型定义
//!
//! 规范测试：
//! - rfc010: RFC-010 统一类型语法测试
//! - rfc011: RFC-011 泛型系统测试

mod ambiguous_std_short_names;
mod checker;
mod const_param;
mod environment;
mod fn_annotation_binding;
mod fstring_diagnostic_span;
mod gamma_assume_effect;
mod gamma_binding_facts;
mod gamma_equality_bridge;
mod hkt;
mod judgement_metrics;
mod named_args;
mod named_args_loud;
mod native_param_names;
mod nested_fn_capture;
mod overload_resolutions;
mod ownership_namespace;
mod param_forms;
mod paren_return_decomposition;
mod predicate_resolver;
mod probe;
mod qualified_annotation_boundaries;
mod qualified_call_evidence;
mod record_evidence;
mod record_evidence_import;
mod record_witness_term;
mod rfc010;
mod rfc010a;
mod rfc010b;
mod rfc011;
mod rfc011a;
pub(crate) mod rfc011a_dispatch;
mod rfc011b;
mod rfc027_phase1_integration;
mod rfc027_phase25_proof_fn;
mod rfc027_phase2_smt;
mod rfc027_phase31_dep_vc;
mod rfc027_phase33_termination;
mod rfc027_phase3_e2e;
mod rfc027_phase4_e2e;
mod rfc027_predicate_defs;
mod rfc027_refined_transparency;
mod rfc027_return_refinement;
mod rfc027a;
mod semantic_db;
mod signature;
mod smt_untranslatable;
mod std_type_identity;
mod task_boundary;
mod task_safe;
mod task_safe_cross_module;
mod task_safe_generic_evidence;
mod task_safe_method_bounds;
mod types;
mod witness_fields;
