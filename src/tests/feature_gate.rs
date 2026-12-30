//! Feature gate 测试 — 基于 Feature Flag 重构设计
//!
//! 验证 cfg gate 转换正确：
//! - wasm 模块 (playground) 由 cfg(target_arch = "wasm32") 门控

/// wasm 模块应该在 wasm32 target 下可用
#[test]
fn test_wasm_modules_available_on_wasm32() {
    // Arrange & Act & Assert
    #[cfg(target_arch = "wasm32")]
    {
        // 验证 playground 模块存在
        let result = crate::playground::ping();
        assert_eq!(result, "pong", "playground::ping() 应该返回 'pong'");
    }
}
