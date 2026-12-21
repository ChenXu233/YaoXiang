---
title: 'RFC-031: Optimization Levels and Pass Manager'
status: 'Draft'
author: 'Chenxu'
created: '2026-06-16'
updated: '2026-12-20 (supplementary tracking fields)'
issue: '#99'
---

# RFC-031: Optimization Levels and Pass Manager

> **References**:
>
> - [RFC-011: Generics System Design](../accepted/011-generic-type-system.md)
> - [RFC-028: JIT Compiler (Rejected)](../rejected/028-jit-compiler.md)
> - [RFC-018: LLVM AOT Compiler](../accepted/018-llvm-aot-compiler.md)

## Summary

This document proposes introducing an **optimization level system** and a **Pass Manager** into
YaoXiang, changing compiler optimization from an "all-or-nothing" model to configurable bundles of
optimizations. The optimization levels (O0-O3) define different combinations of optimization
strategies, and the Pass Manager executes optimization Passes in dependency order. This document
also defines a standard interface for optimization Passes, providing an architectural foundation for
future extensions (monomorphization, inlining, constant folding, etc.).

**Core goal: Enable users to make explicit trade-offs among compilation speed, binary size, and
runtime performance.**

## Motivation

### Why Are Optimization Levels Needed?

The current compiler has no optimization configuration, and all code goes through the same
processing pipeline. This leads to:

1. **Poor debugging experience**: Optimization is unnecessary during debugging, but cannot be
   disabled
2. **No control over binary size**: Generic monomorphization bloats the binary, but cannot be
   disabled
3. **Unpredictable compilation speed**: It is impossible to choose "fast compilation" or "deep
   optimization" based on the scenario
4. **Unordered optimization Passes**: Future optimization Passes will have dependencies on one
   another and require centralized management

### Current Problems

```yaoxiang
# Currently: all code goes through the same processing
# - During debugging: optimization is unnecessary, but cannot be disabled
# - In production: optimization is necessary, but its depth cannot be configured
# - Generic functions: generate multiple copies of the code, but cannot be controlled

identity: (T: Type) -> (x: T) -> T = (x) => x
x = identity(42)        # generates identity_Int
s = identity("hello")   # generates identity_String
# Users cannot choose "no monomorphization" (type erasure mode)
```

### Value of Optimization Levels

| Scenario                    | Requirements                                        | Optimization Level |
| --------------------------- | --------------------------------------------------- | ------------------ |
| Development/debugging       | Fast compilation, retain debug info                 | O0                 |
| Day-to-day development      | Basic optimization, balance compilation speed       | O1                 |
| Testing/CI                  | Standard optimization, validate production behavior | O2                 |
| Production release          | Deep optimization, extreme performance              | O3                 |
| Scripting/rapid prototyping | Automatic selection (based on target platform)      | Auto               |

## Proposal

### Core Design

#### 1. Optimization Level Definition

```rust
/// Optimization level
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OptLevel {
    /// O0: No optimization (debug mode)
    /// - Preserve all debug information
    /// - Perform no optimization transformations
    /// - Fastest compilation speed
    /// - Use cases: development/debugging, rapid iteration
    O0,

    /// O1: Basic optimization (default)
    /// - Monomorphize on demand (do not generate unused specialized versions)
    /// - Basic constant folding
    /// - Basic dead code elimination
    /// - Use cases: day-to-day development
    #[default]
    O1,

    /// O2: Standard optimization
    /// - Monomorphize on demand
    /// - Full constant folding
    /// - Full dead code elimination
    /// - Inline small functions
    /// - Tail-call optimization
    /// - Use cases: testing, CI, production releases
    O2,

    /// O3: Aggressive optimization
    /// - Full monomorphization (pre-generate all possible type combinations)
    /// - Aggressive inlining
    /// - All optimization Passes
    /// - May increase compilation time and binary size
    /// - Use cases: extreme performance requirements
    O3,

    /// Auto: Automatic selection
    /// - Automatically select an optimization strategy based on the target platform and available resources
    /// - Use cases: scripting, rapid prototyping
    Auto,
}
```

#### 2. Optimization Pass Interface

```rust
/// Optimization Pass interface
pub trait OptimizationPass {
    /// Pass name (used for logging and dependency declarations)
    fn name(&self) -> &str;

    /// Run the Pass
    fn run(&self, module: &mut ModuleIR, config: &PassConfig) -> PassResult;

    /// Which other Passes this Pass depends on must run first
    fn dependencies(&self) -> Vec<&str> {
        vec![]
    }

    /// Whether this Pass should run under the current configuration
    fn should_run(&self, config: &PassConfig) -> bool {
        true
    }
}

/// Pass configuration
#[derive(Debug, Clone)]
pub struct PassConfig {
    /// Optimization level
    pub opt_level: OptLevel,
    /// Whether to enable debug information
    pub debug_info: bool,
    /// Target platform
    pub target_platform: TargetPlatform,
}

/// Pass execution result
#[derive(Debug, Default)]
pub struct PassResult {
    /// Whether the IR was modified
    pub changed: bool,
    /// Statistics
    pub stats: PassStats,
}

/// Pass statistics
#[derive(Debug, Default)]
pub struct PassStats {
    /// Number of functions inlined
    pub functions_inlined: usize,
    /// Number of functions monomorphized
    pub functions_monomorphized: usize,
    /// Number of dead code items removed
    pub dead_code_removed: usize,
    /// Number of constants folded
    pub constants_folded: usize,
}
```

#### 3. Pass Manager

```rust
/// Optimizer
pub struct Optimizer {
    /// List of registered Passes (sorted in dependency order)
    passes: Vec<Box<dyn OptimizationPass>>,
}

impl Optimizer {
    /// Create an optimizer based on the optimization level
    pub fn for_opt_level(level: OptLevel) -> Self {
        let passes = Self::create_passes_for_level(level);
        Self { passes }
    }

    /// Create the Pass list for a specified level
    fn create_passes_for_level(level: OptLevel) -> Vec<Box<dyn OptimizationPass>> {
        match level {
            OptLevel::O0 => {
                vec![
                    // Debug mode: minimal optimization, performing only necessary cleanup
                    Box::new(ConstFoldPass::minimal()),
                ]
            }
            OptLevel::O1 => {
                vec![
                    // Basic optimization
                    Box::new(ConstFoldPass::basic()),
                    Box::new(MonomorphizePass::on_demand()),
                    Box::new(DcePass::basic()),
                ]
            }
            OptLevel::O2 => {
                vec![
                    // Standard optimization
                    Box::new(ConstFoldPass::full()),
                    Box::new(MonomorphizePass::on_demand()),
                    Box::new(DcePass::full()),
                    Box::new(InlinePass::small_functions()),
                    Box::new(TcoPass::new()),
                ]
            }
            OptLevel::O3 => {
                vec![
                    // Aggressive optimization
                    Box::new(ConstFoldPass::full()),
                    Box::new(MonomorphizePass::full()),
                    Box::new(InlinePass::aggressive()),
                    Box::new(DcePass::full()),
                    Box::new(TcoPass::new()),
                    // More aggressive optimizations...
                ]
            }
            OptLevel::Auto => {
                // Automatic selection: determine based on the target platform
                Self::create_passes_for_level(OptLevel::O1)
            }
        }
    }

    /// Run all optimization Passes
    pub fn run(&self, module: &mut ModuleIR, config: &PassConfig) -> OptimizerResult {
        let mut total_stats = OptimizerStats::default();

        for pass in &self.passes {
            if !pass.should_run(config) {
                continue;
            }

            let result = pass.run(module, config);
            total_stats.merge(result.stats);
        }

        OptimizerResult {
            module: module.clone(),
            stats: total_stats,
        }
    }
}
```

### Examples

#### Command-Line Usage

```bash
# Debug mode: no optimization
yaoxiang build --opt-level O0

# Day-to-day development: basic optimization (default)
yaoxiang build

# Production release: standard optimization
yaoxiang build --opt-level O2

# Extreme performance: aggressive optimization
yaoxiang build --opt-level O3

# Automatic selection
yaoxiang build --opt-level Auto
```

#### Configuration File

```json
{
  "optimization_level": "O2",
  "mono": {
    "enabled": true,
    "strategy": "OnDemand"
  },
  "debug_info": false
}
```

#### API Usage

```rust
use yaoxiang::frontend::{Compiler, CompileConfig, OptLevel};

// Debug mode
let config = CompileConfig::new()
    .with_opt_level(OptLevel::O0);
let mut compiler = Compiler::with_config(config);

// Production mode
let config = CompileConfig::new()
    .with_opt_level(OptLevel::O2);
let mut compiler = Compiler::with_config(config);
```

### Syntax Changes

There are no syntax changes. Optimization levels are compiler configuration and do not affect the
language syntax.

## Detailed Design

### Optimization Level-to-Pass Mapping

| Pass                       | O0      | O1        | O2              | O3         | Description                                   |
| -------------------------- | ------- | --------- | --------------- | ---------- | --------------------------------------------- |
| **Constant Folding**       | Minimal | Basic     | Full            | Full       | Evaluate constant expressions at compile time |
| **Monomorphization**       | ❌      | On demand | On demand       | Full       | Specialize generic functions                  |
| **Dead Code Elimination**  | ❌      | Basic     | Full            | Full       | Remove unused code                            |
| **Function Inlining**      | ❌      | ❌        | Small functions | Aggressive | Insert the function body at the call site     |
| **Tail Call Optimization** | ❌      | ❌        | ✅              | ✅         | Convert tail recursion into a loop            |
| **Escape Analysis**        | ❌      | ❌        | ❌              | ✅         | Determine stack/heap allocation               |
| **Loop Optimization**      | ❌      | ❌        | ❌              | ✅         | Loop unrolling and invariant code motion      |

### Monomorphization Strategy

```rust
/// Monomorphization strategy
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MonoStrategy {
    /// No monomorphization — type erasure; generic functions have only one copy of the code
    /// Advantages: small binary, fast compilation
    /// Disadvantage: runtime dynamic dispatch overhead
    Erased,

    /// On-demand monomorphization — generate code only for type combinations that are actually used
    /// Advantages: zero-cost abstraction, no runtime overhead
    /// Disadvantage: binary size may increase
    #[default]
    OnDemand,

    /// Full monomorphization — pre-generate all possible type combinations
    /// Advantages: all calls resolved at compile time
    /// Disadvantage: slow compilation, large binary
    Full,
}

/// Monomorphization configuration
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonoConfig {
    /// Whether monomorphization is enabled
    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Monomorphization strategy
    #[serde(default)]
    pub strategy: MonoStrategy,

    /// Whether DCE (dead code elimination) is enabled
    #[serde(default = "default_true")]
    pub dce_enabled: bool,

    /// Maximum specialization depth (prevents infinitely recursive generic types)
    #[serde(default = "default_max_mono_depth")]
    pub max_depth: usize,
}

impl Default for MonoConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            strategy: MonoStrategy::OnDemand,
            dce_enabled: true,
            max_depth: 100,
        }
    }
}
```

### Compiler Pipeline Integration

```rust
// src/frontend/pipeline.rs

impl Pipeline {
    fn run_ir_generation(
        &mut self,
        source_name: &str,
        source: &str,
        ast: &Module,
        type_result: &TypeCheckResult,
        phase_durations: &mut Vec<(CompilationPhase, u64)>,
    ) -> IRResult {
        let start = Instant::now();

        // 1. Generate the base IR
        let mut ir = middle::generate_ir(ast, type_result)?;

        // 2. Run optimization Passes according to the optimization level
        let optimizer = Optimizer::for_opt_level(self.config.optimization_level);
        let pass_config = PassConfig {
            opt_level: self.config.optimization_level,
            debug_info: self.config.generate_debug_info,
            target_platform: TargetPlatform::detect(),
        };

        let result = optimizer.run(&mut ir, &pass_config);

        let duration = start.elapsed().as_millis() as u64;
        phase_durations.push((CompilationPhase::Optimization, duration));

        IRResult::success(result.module)
    }
}
```

### Type System Impact

There is no direct impact. Optimization Passes operate at the IR layer and do not affect the type
system.

### Runtime Behavior

| Optimization Level | Runtime Behavior                                   |
| ------------------ | -------------------------------------------------- |
| O0                 | No optimization, retain all debug information      |
| O1                 | Basic optimization, retain basic debug information |
| O2                 | Standard optimization, no debug information        |
| O3                 | Aggressive optimization, no debug information      |

**Key point: No runtime changes are required.** Optimization Passes affect only the IR layer and
code-generation layer; the runtime locates and executes functions by name/ID and is unaware of the
optimization process.

### Compiler Changes

| Component                  | Change                                      |
| -------------------------- | ------------------------------------------- |
| `frontend/config.rs`       | Add the `OptLevel` enum and `MonoConfig`    |
| `frontend/pipeline.rs`     | Integrate the Pass Manager                  |
| `middle/passes/optimizer/` | Add the optimization Pass module            |
| `middle/passes/mono/`      | Refactor to use the standard Pass interface |
| CLI                        | Add the `--opt-level` argument              |

### Backward Compatibility

- ✅ Fully backward compatible
- The default optimization level is O1, matching current behavior
- Users can explicitly specify an optimization level to override the default behavior

## Trade-offs

### Advantages

- **Flexibility**: Users can select an optimization strategy based on the scenario
- **Extensibility**: The standard Pass interface makes it easy to add new optimizations
- **Predictability**: The behavior of each optimization level is clearly defined
- **Debugging-friendly**: O0 mode retains complete debug information

### Disadvantages

- **Increased complexity**: Multiple optimization levels must be maintained
- **Larger test matrix**: The behavior of each optimization level must be tested
- **Documentation burden**: The meaning of each optimization level must be explained

## Alternatives

| Alternative                                      | Why It Was Not Chosen                                                                                       |
| ------------------------------------------------ | ----------------------------------------------------------------------------------------------------------- |
| Only on/off states                               | Optimization depth cannot be controlled precisely                                                           |
| GCC/LLVM-style `-O` numbers                      | Inconsistent with YaoXiang's configuration system                                                           |
| An independent switch for each optimization Pass | Users must understand the details of each Pass, making usage complex                                        |
| Deferral to v2.0                                 | Monomorphization is already implemented but not integrated; the architectural issues must be resolved first |

## Implementation Strategy

### Phase Breakdown

1. **Phase 1 (current)**: Define the optimization levels and Pass interface
2. **Phase 2**: Implement the monomorphization Pass (based on the existing `mono/` module)
3. **Phase 3**: Implement the constant folding and dead code elimination Passes
4. **Phase 4**: Implement the function inlining and tail call optimization Passes
5. **Phase 5**: Implement the aggressive optimization Passes (escape analysis and loop optimization)

### Dependencies

- Depends on the monomorphization module in RFC-011 (the generics system)
- Depends on the optimization Pass interface from RFC-028 (JIT compiler)
- Shares the optimization Pass design with RFC-018 (LLVM AOT)

### Risks

- **Performance regression**: Optimization Passes may introduce bugs and cause performance
  degradation
- **Increased compilation time**: Optimization Passes increase compilation time
- **Binary bloat**: Monomorphization may significantly increase binary size

## Open Questions

- [ ] Should escape analysis be enabled by default at O3? (@Chenxu: performance test data required)
- [ ] Are `Os` (optimize for size) and `Oz` (optimize aggressively for size) levels needed?
- [ ] Should the optimization level affect the level of detail in debug information?
- [ ] How should cyclic dependencies between optimization Passes be handled?

---

## Appendix A: Design Decision Record

| Decision                   | Resolution                      | Date       | Author |
| -------------------------- | ------------------------------- | ---------- | ------ |
| Optimization level naming  | Use O0-O3 + Auto                | 2026-06-16 | Chenxu |
| Default optimization level | O1 (basic optimization)         | 2026-06-16 | Chenxu |
| Monomorphization strategy  | Support Erased/OnDemand/Full    | 2026-06-16 | Chenxu |
| Pass interface design      | trait + dependency declarations | 2026-06-16 | Chenxu |

---

## Appendix B: Glossary

| Term                       | Definition                                                                                      |
| -------------------------- | ----------------------------------------------------------------------------------------------- |
| **Optimization Pass**      | An independent module that performs one transformation on the IR                                |
| **Monomorphization**       | A code-generation strategy that specializes generic functions into concrete types               |
| **Constant Folding**       | Evaluating constant expressions at compile time                                                 |
| **Dead Code Elimination**  | Removing unreachable or unused code from a program                                              |
| **Function Inlining**      | Inserting a function body at the call site to avoid call overhead                               |
| **Tail Call Optimization** | Converting tail recursion into a loop to avoid stack overflow                                   |
| **Escape Analysis**        | Determining whether a variable escapes its scope and deciding between stack and heap allocation |

---

## References

- [Rust Compiler Optimizations](https://rustc-dev-guide.rust-lang.org/optimizations.html)
- [GCC Optimization Levels](https://gcc.gnu.org/onlinedocs/gcc/Optimize-Options.html)
- [LLVM Pass Manager](https://llvm.org/docs/WritingAnLLVMNewPMPass.html)
- [V8 TurboFan Optimization Pipeline](https://v8.dev/docs/turbofan)

---

## Lifecycle and Disposition

This RFC defines the architectural design of optimization levels and provides a unified framework
for future optimization Passes.

**Relationship to monomorphization**: Monomorphization is one of the optimization Passes and will be
implemented as the first Pass after this RFC is accepted.
