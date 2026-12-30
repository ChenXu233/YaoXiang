//! `budget.rs` 的单元测试（自源文件中 `mod tests` 迁出）

use super::*;

#[test]
fn test_budget_spend_within_limit() {
    let budget = BudgetTracker::new();
    assert!(budget.spend());
    assert_eq!(budget.report().steps_used, 1);
}

#[test]
fn test_budget_exhausted() {
    let budget = BudgetTracker::new();
    for _ in 0..10_000 {
        assert!(budget.spend());
    }
    assert!(!budget.spend());
}

#[test]
fn test_time_ms_limit_default() {
    let budget = BudgetTracker::new();
    assert_eq!(budget.time_ms_limit(), 100);
}
