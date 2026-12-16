//! 已证明子集的 LLVM 发射。类型与能力判定全部来自 `analysis`；
//! 值走独立映射，控制流按 `BasicBlock` 建 LLVM 基本块。
//!
//! 汇合映射（批次 3.5）：每个块的 `Phi` 在块首发射 LLVM phi，incoming 在前驱边
//! 发射时按前驱 label 登记；`Local` 槽位的 alloca 统一提到入口块，多前驱写—
//! 汇合读由入口块 alloca 支配，分支里只保留 store。

use std::collections::HashMap;
use std::fmt::Display;

use anyhow::{anyhow, bail, Result};
use inkwell::basic_block::BasicBlock as LlvmBlock;
use inkwell::module::{Linkage, Module};
use inkwell::targets::TargetData;
use inkwell::types::{AnyType, BasicMetadataTypeEnum, BasicType, BasicTypeEnum, StructType};
use inkwell::values::{
    BasicMetadataValueEnum, BasicValue, BasicValueEnum, FunctionValue, IntValue, PhiValue,
    PointerValue,
};
use inkwell::{AddressSpace, FloatPredicate, IntPredicate};

use crate::middle::ir::ir::{
    BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, ModuleIR, Operand,
};
use crate::util::span::Span;

use super::analysis::{
    owned_value_rule, owns_heap_object, ConstructorSpec, ContainerScalar, FunctionAnalysis,
    ModuleAnalysis, OwnedSignature, OwnedValueRule, ScalarType, StructFieldShape, StructShapeId,
    TupleShape,
};

#[derive(Clone, Copy)]
struct Slot<'ctx> {
    ty: ScalarType,
    pointer: Option<PointerValue<'ctx>>,
}

#[derive(Clone, Copy)]
struct Value<'ctx> {
    ty: ScalarType,
    repr: Option<BasicValueEnum<'ctx>>,
}

impl<'ctx> Value<'ctx> {
    fn void() -> Self {
        Self {
            ty: ScalarType::Void,
            repr: None,
        }
    }
}

/// 预建的块首 phi：incoming 在前驱边发射时按 label 登记。
struct PhiSlot<'ctx> {
    instruction_index: usize,
    id: u32,
    ty: ScalarType,
    phi: PhiValue<'ctx>,
}

struct RuntimeFunctions<'ctx> {
    add: FunctionValue<'ctx>,
    sub: FunctionValue<'ctx>,
    mul: FunctionValue<'ctx>,
    div: FunctionValue<'ctx>,
    rem: FunctionValue<'ctx>,
    neg: FunctionValue<'ctx>,
    assert: FunctionValue<'ctx>,
    /// `i64(i8*, i64, i8*, i64)`：内容判等，返回 1/0（显式长度，按字节比较）。
    str_eq: FunctionValue<'ctx>,
    /// `i64(i8*, i64, i8*, i64)`：字节字典序，返回 -1/0/1。
    str_cmp: FunctionValue<'ctx>,
    /// `i64(i8*, i64, i8*, i64)`：子串判定，返回 1/0。
    str_contains: FunctionValue<'ctx>,
    /// `i64(i8*, i64, i8*, i64)`：前缀判定，返回 1/0。
    str_starts_with: FunctionValue<'ctx>,
    /// `i64(i8*, i64, i8*, i64)`：后缀判定，返回 1/0。
    str_ends_with: FunctionValue<'ctx>,
    /// `i64(ptr lhs, ptr rhs, i64 elem_kind)`：Vec 按内容逐元素判等（S4.4）。
    /// 先比句柄（同一对象直接相等），再比 len，最后按元素种类逐元素比较；
    /// 元素种类标签与 Dict 的 key_kind/value_kind 共用一张表。
    vec_eq: FunctionValue<'ctx>,
    /// `void(location)`：位移量越界的失败入口（E6007 + 位置，noreturn）。
    shift_overflow: FunctionValue<'ctx>,
    /// `f64(f64, f64)`：floor 取模（符号随除数），与 VM 的 `floor_mod_f64` 同语义。
    floor_mod_f64: FunctionValue<'ctx>,
    /// `void(i64, i64)`：十进制输出；第二参数非 0 时追加换行（批次 4.6）。
    print_i64: FunctionValue<'ctx>,
    /// `void(i64, i64)`：`true`/`false` 输出；第二参数非 0 时追加换行。
    print_bool: FunctionValue<'ctx>,
    /// `void(i8*, i64, i64)`：按显式长度输出原始字节；第三参数非 0 时追加换行。
    print_str: FunctionValue<'ctx>,
    /// `void()`：多参数 print/println 的单个空格分隔符。
    print_space: FunctionValue<'ctx>,
    /// `{i8*, i64}()`：读一行并返回新建 owned 字符串（去行尾换行）。
    read_line: FunctionValue<'ctx>,
    /// `{i8*, i64}(ptr, i64)`：std.fs.read_file。
    fs_read_file: FunctionValue<'ctx>,
    /// `i64(ptr, i64, ptr, i64, i64)`：std.fs.write_file/append_file（最后参数 1 = append）。
    fs_write_file: FunctionValue<'ctx>,
    /// `i64(ptr, i64, i64)`：std.fs.exists/is_file/is_dir（kind 0/1/2）。
    fs_stat: FunctionValue<'ctx>,
    /// `{i8*, i64}(ptr, i64, ptr, i64)`：std.fs.path_join。
    fs_path_join: FunctionValue<'ctx>,
    /// `{i8*, i64}(ptr, i64)`：path_basename / path_dirname / path_extension。
    fs_path_basename: FunctionValue<'ctx>,
    fs_path_dirname: FunctionValue<'ctx>,
    fs_path_extension: FunctionValue<'ctx>,
    /// `i64(ptr, i64, i64)`：mkdir / mkdir_all（最后参数 1 = recursive）。
    fs_mkdir: FunctionValue<'ctx>,
    /// `i64(ptr, i64)`：rmdir / remove。
    fs_rmdir: FunctionValue<'ctx>,
    fs_remove: FunctionValue<'ctx>,
    /// `i64(ptr, i64, ptr, i64)`：copy / rename。
    fs_copy: FunctionValue<'ctx>,
    fs_rename: FunctionValue<'ctx>,
    /// `ptr(ptr, i64)`：read_dir / walk，返回新的 Vec(String) 句柄。
    fs_read_dir: FunctionValue<'ctx>,
    fs_walk: FunctionValue<'ctx>,
    /// `{i8*, i64}(i64)`：Int/Bool 的 to_string。
    int_to_string: FunctionValue<'ctx>,
    bool_to_string: FunctionValue<'ctx>,
    /// `{i8*, i64}(ptr, i64)`：String 的 to_string（复制为新的 owned 字符串）。
    string_copy: FunctionValue<'ctx>,
    /// `{i8*, i64}()`：系统临时目录。
    fs_temp_dir: FunctionValue<'ctx>,
    /// `{i8*, i64}(ptr, i64)`：mkdtemp / tmpfile。
    fs_mkdtemp: FunctionValue<'ctx>,
    fs_tmpfile: FunctionValue<'ctx>,
    /// `i64(i64)` / `i64(i64, i64)`：std.math 整数 abs/max/min。
    math_abs: FunctionValue<'ctx>,
    math_max: FunctionValue<'ctx>,
    math_min: FunctionValue<'ctx>,
    math_clamp: FunctionValue<'ctx>,
    /// `f64(f64)` / `f64(f64, f64)`：std.math 浮点入口。
    math_fabs: FunctionValue<'ctx>,
    math_fmax: FunctionValue<'ctx>,
    math_fmin: FunctionValue<'ctx>,
    math_sqrt: FunctionValue<'ctx>,
    math_floor: FunctionValue<'ctx>,
    math_ceil: FunctionValue<'ctx>,
    math_round: FunctionValue<'ctx>,
    math_pow: FunctionValue<'ctx>,
    math_sin: FunctionValue<'ctx>,
    math_cos: FunctionValue<'ctx>,
    math_tan: FunctionValue<'ctx>,

    /// `i64(i8*, i64)`：码点数（UTF-8，`std.string.len` 的口径）。
    str_len_codepoints: FunctionValue<'ctx>,
    /// `ptr(i64, ptr)`：堆闭包环境的分配入口（带头分配，返回载荷指针；失败即退出）。
    /// 第二参数是环境析构（按布局生成的 `void(ptr)`），无字符串字段时为 null。
    env_alloc: FunctionValue<'ctx>,
    /// `void(ptr)`：取走一个引用（对象头 refcount +1）；null 空转。
    retain: FunctionValue<'ctx>,
    /// `void(ptr)`：释放一个引用（计数归零时回收对象）；null 空转。
    release: FunctionValue<'ctx>,
    /// `void(ptr)`：登记模块级堆根（槽位地址）；程序退出时统一 release。
    register_global: FunctionValue<'ctx>,
    /// `void()`：显式释放全部模块级堆根（main 返回前调用；幂等）。
    release_globals: FunctionValue<'ctx>,
    /// `ptr(i8*, i64, i8*, i64)`：owned 字符串拼接（新分配带头对象，返回载荷指针；
    /// 失败即退出，永远不返回操作数指针）。
    str_concat: FunctionValue<'ctx>,
    /// `i64(i8*, i64, i8*, i64)`：首次出现位置的码点下标；未命中 -1。
    str_index_of: FunctionValue<'ctx>,
    /// `i64(i8*, i64, i64)`：第 index 个码点的标量值；越界/非法 -1。
    str_char_code: FunctionValue<'ctx>,
    /// `ptr(i8*, i64, i64)`：按次数重复，返回新建 owned 字符串载荷指针。
    str_repeat: FunctionValue<'ctx>,
    /// `{i8*, i64}(i8*, i64, i64, i64)`：码点区间切片，返回新建 owned 字符串。
    str_substring: FunctionValue<'ctx>,
    /// `ptr(ptr, i64, ptr, i64)`：切分成新的 `Vec(String)` 句柄。
    str_split: FunctionValue<'ctx>,
    /// `{i8*, i64}(ptr, i64, ptr, i64, ptr, i64)`：替换全部不重叠出现。
    str_replace: FunctionValue<'ctx>,
    /// `{i8*, i64}(ptr, i64)`：去掉首尾 Unicode White_Space。
    str_trim: FunctionValue<'ctx>,
    /// `ptr(i64 elem_size, i64 len, ptr destroy)`：容器分配（32 字节头 + 状态块 +
    /// 至少 4 个元素容量的零初始化数据区，返回状态块地址；失败即退出）。
    vec_alloc: FunctionValue<'ctx>,
    /// `ptr(ptr handle)`：容器元素数据指针（扩容会搬动，每次索引重新取）。
    vec_data: FunctionValue<'ctx>,
    /// `i64(ptr handle)`：容器当前元素数（null 句柄返回 0）。
    vec_len: FunctionValue<'ctx>,
    /// `void(ptr handle, i64 index, location)`：读路径越界检查（`0 <= index < len`），
    /// 越界报 E6003 + 位置并 exit 1（在范围内正常返回）。
    vec_read_check: FunctionValue<'ctx>,
    /// `void(ptr handle, i64 index, location)`：写路径检查（`0 <= index <= len`；
    /// `index == len` 时扩容并 `len += 1`，对齐 VM 的 append），越界报 E6003。
    vec_write_check: FunctionValue<'ctx>,
    /// `void(ptr handle)`：标量容器的析构（free 数据区）；登记进对象头。
    vec_destroy: FunctionValue<'ctx>,
    /// `void(ptr handle)`：`Vec(String)` 的容器析构（逐元素 release + free 数据区）；
    /// 作为函数指针登记进容器对象头。
    vec_string_destroy: FunctionValue<'ctx>,
    /// `ptr(i64 key_kind, i64 value_kind)`：字典分配（32 字节头 + 状态块
    /// `data`/`len`/`cap`/`key_kind`/`value_kind` + 零初始化条目区，返回状态块
    /// 地址；失败即退出）。kind 标签见 `ContainerScalar::runtime_slot_tag`。
    dict_alloc: FunctionValue<'ctx>,
    /// `ptr(ptr handle, ptr key, location)`：按键线性查找，返回值槽地址；
    /// 缺键写 `key not found: {key}` 的 E6008 + 位置并 exit 1。
    dict_get: FunctionValue<'ctx>,
    /// `void(ptr handle, ptr key, ptr value)`：插入或更新（重复键 last-wins）。
    /// String 键/值在这里 retain 新值、覆盖、再 release 被替换的旧值。
    dict_insert: FunctionValue<'ctx>,
    /// `i64(ptr handle, ptr key)`：键成员判定（1/0）；null 句柄返回 0。
    dict_contains: FunctionValue<'ctx>,
    /// `i64(ptr handle)`：条目数；null 句柄返回 0。
    dict_len: FunctionValue<'ctx>,
    /// `ptr(i64 size, ptr destroy)`：元组分配（32 字节头 + 固定字段区，零初始化，
    /// 返回载荷指针；第二参数是按形状生成的 `void(ptr)` 析构）。
    tuple_alloc: FunctionValue<'ctx>,
    /// `ptr(i64 bytes, ptr destroy)`：Struct 分配（32 字节头 + 固定字段区，
    /// 零初始化；第二参数是按形状生成的 `void(ptr)` 析构）。
    struct_alloc: FunctionValue<'ctx>,
}

pub(super) struct Emitter<'ctx> {
    context: &'ctx inkwell::context::Context,
    module: Module<'ctx>,
    builder: inkwell::builder::Builder<'ctx>,
    analysis: ModuleAnalysis,
    source_name: String,
    source_files: Vec<String>,
    current_source: String,
    functions: HashMap<String, FunctionValue<'ctx>>,
    globals: HashMap<usize, PointerValue<'ctx>>,
    runtime: RuntimeFunctions<'ctx>,
    /// 闭包环境析构：按闭包目标缓存。同一目标的 env 布局由分析层保证唯一
    /// （多站点逐位一致），因此每个目标至多发射一个析构函数，内部链接。
    env_destroyers: HashMap<String, PointerValue<'ctx>>,
    /// Dict 键/值的栈 spill 槽（S4.2）：运行时入口按指针收键/值，每类标量一份，
    /// 在函数入口块预分配（循环里的索引不逐迭代动态 alloca）。键与值分开两份：
    /// `Dict(String, String)` 的键、值类型相同，共用槽会让后写的值覆盖先写的键。
    dict_key_spill_slots: HashMap<ContainerScalar, PointerValue<'ctx>>,
    dict_value_spill_slots: HashMap<ContainerScalar, PointerValue<'ctx>>,
    /// 元组析构：按形状缓存；每个形状至多发射一个内部链接的 `void(ptr)`。
    tuple_destroyers: HashMap<TupleShape, PointerValue<'ctx>>,
    /// Struct 析构：按驻留形状 id 缓存；嵌套 Struct 只 release 子句柄。
    struct_destroyers: HashMap<StructShapeId, PointerValue<'ctx>>,
    string_serial: usize,
    /// 当前发射的函数名（模块 init 的全局 store 是转移，函数内的 store 是拷贝）。
    current_function: String,
    /// 目标数据布局：闭包环境的字节大小按它取 store size，不手算 ABI。
    target_data: TargetData,
}

impl<'ctx> Emitter<'ctx> {
    /// 目标三元组与数据布局在**发射前**落进模块：闭包环境的字节大小按同一份
    /// 数据布局取 `store size`（见 `closure_env_size`），模块与目标机器因此不会
    /// 各算一套 ABI。
    pub(super) fn new(
        context: &'ctx inkwell::context::Context,
        analysis: ModuleAnalysis,
        source_name: &str,
        triple: &inkwell::targets::TargetTriple,
        target_data: TargetData,
    ) -> Result<Self> {
        let module = context.create_module("yaoxiang_aot");
        module.set_triple(triple);
        module.set_data_layout(&target_data.get_data_layout());
        let builder = context.create_builder();
        let runtime = declare_runtime(context, &module)?;
        Ok(Self {
            context,
            module,
            builder,
            analysis,
            source_name: source_name.to_string(),
            source_files: Vec::new(),
            current_source: source_name.to_string(),
            functions: HashMap::new(),
            globals: HashMap::new(),
            runtime,
            env_destroyers: HashMap::new(),
            dict_key_spill_slots: HashMap::new(),
            dict_value_spill_slots: HashMap::new(),
            tuple_destroyers: HashMap::new(),
            struct_destroyers: HashMap::new(),
            string_serial: 0,
            current_function: String::new(),
            target_data,
        })
    }

    pub(super) fn emit(
        mut self,
        ir: &ModuleIR,
    ) -> Result<Module<'ctx>> {
        self.source_files = ir.source_files.clone();
        self.declare_globals(ir)?;
        let reachable = self.analysis.reachable.clone();
        let constructors: Vec<(String, ConstructorSpec)> = self
            .analysis
            .constructors
            .iter()
            .map(|(name, spec)| (name.clone(), spec.clone()))
            .collect();
        for function in ir
            .functions
            .iter()
            .filter(|function| reachable.contains(&function.name))
        {
            if matches!(function.body, FunctionBody::TypeDecl { .. }) {
                continue;
            }
            self.declare_function(function)?;
        }
        // S4.5：构造器由分析层从共享 builder 预生成，ModuleIR 里没有对应的
        // Code FunctionIR；这里按同一份签名与 blocks 声明内部函数。
        for (name, spec) in &constructors {
            let value = self.module.add_function(
                &mangle(name),
                function_type(self.context, &spec.signature),
                Some(Linkage::Internal),
            );
            self.functions.insert(name.clone(), value);
        }
        let init_signature = OwnedSignature {
            params: Vec::new(),
            return_type: ScalarType::Void,
            closure_env: None,
        };
        let init = self.module.add_function(
            "__yx_module_init",
            function_type(self.context, &init_signature),
            Some(Linkage::Internal),
        );
        self.functions.insert("__yx_module_init".to_string(), init);

        for function in ir
            .functions
            .iter()
            .filter(|function| reachable.contains(&function.name))
        {
            let FunctionBody::Code { blocks, .. } = &function.body else {
                continue;
            };
            // 签名（含闭包 env 布局）只由分析层给：发射层不再按 FunctionIR 重算
            // 一份，避免形参与 env 布局两处各说一套。
            let signature = self
                .analysis
                .signatures
                .get(&function.name)
                .cloned()
                .ok_or_else(|| anyhow!("function {:?} has no analysis signature", function.name))?;
            self.current_function = function.name.clone();
            let value = self.functions[&function.name];
            let function_source = ir
                .function_files
                .get(&function.name)
                .and_then(|file_id| ir.source_files.get(*file_id))
                .cloned()
                .unwrap_or_else(|| self.source_name.clone());
            self.emit_cfg(
                value,
                &signature,
                blocks,
                &self.analysis.functions[&function.name].clone(),
                Some(&function_source),
                None,
            )?;
        }

        // S4.5：发射分析层预生成的结构体构造器。函数体不是 ModuleIR 的
        // FunctionIR，但 blocks 来自 lower::constructor 的共享合成。
        for (name, spec) in &constructors {
            self.current_function = name.clone();
            let value = self.functions[name];
            let signature = spec.signature.clone();
            let body = self.analysis.functions[name].clone();
            let function_source = ir
                .function_files
                .get(name)
                .and_then(|file_id| ir.source_files.get(*file_id))
                .cloned()
                .unwrap_or_else(|| self.source_name.clone());
            self.emit_cfg(
                value,
                &signature,
                &spec.blocks,
                &body,
                Some(&function_source),
                None,
            )?;
        }

        let init_block = BasicBlock {
            label: 0,
            instructions: ir.init.clone(),
            successors: Vec::new(),
        };
        let init_source = self.source_name.clone();
        self.current_function = "__yx_module_init".to_string();
        self.emit_cfg(
            init,
            &init_signature,
            std::slice::from_ref(&init_block),
            &self.analysis.functions["__yx_module_init"].clone(),
            Some(&init_source),
            Some(&ir.init_file_ids),
        )?;
        let entry = ir
            .entry_function
            .as_ref()
            .and_then(|name| self.functions.get(name).copied());
        self.emit_c_main(init, entry)?;
        Ok(self.module)
    }

    fn declare_globals(
        &mut self,
        ir: &ModuleIR,
    ) -> Result<()> {
        for global in &ir.globals {
            let ty = self
                .analysis
                .globals
                .get(&global.index)
                .copied()
                .map_or_else(|| ScalarType::from_mono(&global.ty), Ok)?;
            let Some(llvm_ty) = llvm_type(self.context, ty) else {
                continue;
            };
            let value = self.module.add_global(
                llvm_ty,
                Some(AddressSpace::default()),
                &format!("yx.global.{}", global.index),
            );
            value.set_initializer(&llvm_ty.const_zero());
            value.set_linkage(Linkage::Internal);
            self.globals.insert(global.index, value.as_pointer_value());
        }
        Ok(())
    }

    fn declare_function(
        &mut self,
        function: &FunctionIR,
    ) -> Result<()> {
        // 签名（含闭包 env 布局）只由分析层给，见 `emit`。
        let signature = self
            .analysis
            .signatures
            .get(&function.name)
            .cloned()
            .ok_or_else(|| anyhow!("function {:?} has no analysis signature", function.name))?;
        let value = self.module.add_function(
            &mangle(&function.name),
            function_type(self.context, &signature),
            Some(Linkage::Internal),
        );
        self.functions.insert(function.name.clone(), value);
        Ok(())
    }

    fn emit_cfg(
        &mut self,
        function_value: FunctionValue<'ctx>,
        signature: &OwnedSignature,
        blocks: &[BasicBlock],
        analysis: &FunctionAnalysis,
        function_source: Option<&str>,
        init_file_ids: Option<&[usize]>,
    ) -> Result<()> {
        self.current_source = function_source.unwrap_or(&self.source_name).to_string();
        if blocks.is_empty() {
            let entry = self.context.append_basic_block(function_value, "entry");
            self.builder.position_at_end(entry);
            if signature.return_type == ScalarType::Void {
                llvm(self.builder.build_return(None))?;
                return Ok(());
            }
            bail!("scalar function without blocks reached LLVM emission")
        }

        let mut llvm_blocks = Vec::with_capacity(blocks.len());
        for block in blocks {
            llvm_blocks.push(
                self.context
                    .append_basic_block(function_value, &format!("bb{}", block.label)),
            );
        }
        // 每个 IR 块当前的「发射出口」：受检移位的守卫会把块切成 ok/fail/rest
        // 三段，出口随之变成 rest；后继块的 Phi incoming 必须登记真实出口。
        let mut block_exit = llvm_blocks.clone();
        let mut label_to_ordinal = HashMap::with_capacity(blocks.len());
        for (ordinal, block) in blocks.iter().enumerate() {
            label_to_ordinal.insert(block.label, ordinal);
        }
        let mut flat_to_block = HashMap::new();
        let mut flat = 0;
        for (ordinal, block) in blocks.iter().enumerate() {
            for _ in &block.instructions {
                flat_to_block.insert(flat, ordinal);
                flat += 1;
            }
        }

        // Phi 节点先于所有指令建立：前驱边可能在本块发射前就要登记 incoming，
        // 而 phi 节点必须位于所在块首（LLVM 的分组要求）。
        let mut values: HashMap<u32, Value<'ctx>> = HashMap::new();
        let mut block_phis: Vec<Vec<PhiSlot<'ctx>>> = Vec::with_capacity(blocks.len());
        for (ordinal, block) in blocks.iter().enumerate() {
            self.builder.position_at_end(llvm_blocks[ordinal]);
            let mut phis = Vec::new();
            for (instruction_index, instruction) in block.instructions.iter().enumerate() {
                let Instruction::Phi { dst, .. } = instruction else {
                    break;
                };
                let Operand::Value(id) = dst else {
                    bail!("Phi destination must be an SSA value, got {dst:?}")
                };
                let ty = analysis.value_type(*id)?;
                let name = format!("phi.v{}", id.0);
                let phi = match llvm_type(self.context, ty) {
                    Some(BasicTypeEnum::IntType(int_type)) => {
                        llvm(self.builder.build_phi(int_type, &name))?
                    }
                    Some(BasicTypeEnum::StructType(struct_type)) => {
                        llvm(self.builder.build_phi(struct_type, &name))?
                    }
                    Some(BasicTypeEnum::FloatType(float_type)) => {
                        llvm(self.builder.build_phi(float_type, &name))?
                    }
                    // 容器句柄（S4.1）：LLVM phi 类型是 `ptr`。
                    Some(BasicTypeEnum::PointerType(pointer_type)) => {
                        llvm(self.builder.build_phi(pointer_type, &name))?
                    }
                    Some(_) => bail!("Phi ValueId({}) has no supported LLVM type", id.0),
                    // Void 汇合值没有 LLVM 形态：读取方一律得到 Void，不建节点。
                    None => {
                        values.insert(id.0, Value::void());
                        continue;
                    }
                };
                values.insert(
                    id.0,
                    Value {
                        ty,
                        repr: Some(phi.as_basic_value()),
                    },
                );
                phis.push(PhiSlot {
                    instruction_index,
                    id: id.0,
                    ty,
                    phi,
                });
            }
            block_phis.push(phis);
        }

        // Local 槽位的 alloca 统一提到入口块：多前驱写—汇合读时汇合点的 load
        // 由入口块 alloca 支配；分支里只保留 store。
        self.builder.position_at_end(llvm_blocks[0]);
        let mut slots: Vec<(usize, ScalarType)> = analysis
            .locals
            .iter()
            .map(|(slot, ty)| (*slot, *ty))
            .collect();
        slots.sort_unstable_by_key(|(slot, _)| *slot);
        let mut locals: HashMap<usize, Slot<'ctx>> = HashMap::with_capacity(slots.len());
        for (slot, ty) in slots {
            // 无类型临时槽（模块 init 的 `next_temp_reg`）按 **每次写入** 分配存储：
            // 一个槽会被复用来承载不同类型的值，入口块预分配会在类型变化时
            // 落错存储。这里只占位，`write_local` 按写入类型惰性建 alloca。
            if analysis.temp_locals.contains(&slot) {
                locals.insert(
                    slot,
                    Slot {
                        ty: ScalarType::Void,
                        pointer: None,
                    },
                );
                continue;
            }
            let pointer = match llvm_type(self.context, ty) {
                Some(llvm_ty) => Some(llvm(
                    self.builder.build_alloca(llvm_ty, &format!("slot.{slot}")),
                )?),
                None => None,
            };
            // S4.1 / S3.6：隐式出口释放的容器槽与重赋值时释放旧值的拥有槽
            // 在入口块零初始化——某些路径上可能从未写入，release(null) 必须
            // 空转而不是读到未初始化的栈内容。其余槽保持原样（写后读由
            // must-def 判据保证）。
            if Self::local_slot_owns_release(analysis, slot, ty) {
                if let (Some(pointer), Some(llvm_ty)) = (pointer, llvm_type(self.context, ty)) {
                    llvm(self.builder.build_store(pointer, llvm_ty.const_zero()))?;
                }
            }
            locals.insert(slot, Slot { ty, pointer });
        }

        // Dict 的键/值在调用运行时入口前按值落到栈上（入口收指针）：这里在
        // 入口块**预分配**每类标量一份 spill 槽，循环里的索引不会逐迭代动态
        // alloca。类型集合由分析层按 Dict 指令形态收齐（`dict_spill_types`）。
        self.dict_key_spill_slots.clear();
        self.dict_value_spill_slots.clear();
        for scalar in &analysis.dict_spill_types {
            let llvm_ty = dict_slot_llvm_type(self.context, *scalar)?;
            let key_pointer = llvm(
                self.builder
                    .build_alloca(llvm_ty, &format!("dict.key.spill.{scalar:?}")),
            )?;
            self.dict_key_spill_slots.insert(*scalar, key_pointer);
            let value_pointer = llvm(
                self.builder
                    .build_alloca(llvm_ty, &format!("dict.value.spill.{scalar:?}")),
            )?;
            self.dict_value_spill_slots.insert(*scalar, value_pointer);
        }

        // 闭包函数 ABI 在第一位多一个隐藏 env 指针；帧前段由 env 铺入
        // `0..env.len()`，IR 形参位于 `env.len()..`（与 VM 的 `final_args = env + args`
        // 及 `Frame::with_args` 同一布局，见 `src/middle/ir/verify.rs` 的
        // `FnView::env_len`）。非闭包函数的 env 布局是 `None`，形参从槽 0 开始。
        let env_pointer = match signature.closure_env.as_deref() {
            Some(env) => {
                let raw = function_value
                    .get_nth_param(0)
                    .ok_or_else(|| anyhow!("missing hidden env parameter"))?
                    .into_pointer_value();
                for index in 0..env.len() {
                    let value = self.load_env_field(env, raw, index)?;
                    self.write_local(&mut locals, &Operand::Local(index), value, analysis)?;
                }
                Some(raw)
            }
            None => None,
        };
        let param_offset = u32::from(signature.closure_env.is_some());
        let param_base = signature.env().len();
        for (index, ty) in signature.params.iter().enumerate() {
            let repr = function_value.get_nth_param(index as u32 + param_offset);
            let value = if *ty == ScalarType::Void {
                Value::void()
            } else {
                Value {
                    ty: *ty,
                    repr: Some(repr.ok_or_else(|| anyhow!("missing LLVM parameter {index}"))?),
                }
            };
            self.write_local(
                &mut locals,
                &Operand::Local(param_base + index),
                value,
                analysis,
            )?;
        }

        // 扁平指令下标：按块起点一次算好，块内按 offset 递增。不能只靠一个运行
        // 计数器——不可达填充块的 `unreachable` 与终结指令后的提前 break 会让
        // 计数器与 IR 下标漂移。
        let mut block_starts = Vec::with_capacity(blocks.len());
        let mut flat = 0usize;
        for block in blocks {
            block_starts.push(flat);
            flat += block.instructions.len();
        }
        for (ordinal, block) in blocks.iter().enumerate() {
            self.builder.position_at_end(llvm_blocks[ordinal]);
            let mut terminated = false;
            // lower 在显式返回后追加的仅含 Ret(None) 无前驱块是标量函数的
            // 不可达填充；生成 unreachable，不产生类型错误的 ret void。
            if ordinal > 0
                && signature.return_type != ScalarType::Void
                && block.successors.is_empty()
                && block.instructions.len() == 1
                && matches!(block.instructions[0], Instruction::Ret { value: None, .. })
            {
                llvm(self.builder.build_unreachable())?;
                continue;
            }
            for (offset, instruction) in block.instructions.iter().enumerate() {
                let instruction_index = block_starts[ordinal] + offset;
                if let Some(file_ids) = init_file_ids {
                    if let Some(file_id) = file_ids.get(instruction_index) {
                        if let Some(file) = self.source_files.get(*file_id) {
                            self.current_source = file.clone();
                        }
                    }
                }
                match instruction {
                    Instruction::Phi { .. } => {}
                    Instruction::Jmp { target, .. } => {
                        let target_block = flat_to_block
                            .get(target)
                            .copied()
                            .ok_or_else(|| anyhow!("jump target {target} has no basic block"))?;
                        llvm(
                            self.builder
                                .build_unconditional_branch(llvm_blocks[target_block]),
                        )?;
                        terminated = true;
                        break;
                    }
                    Instruction::JmpIf { cond, target, .. }
                    | Instruction::JmpIfNot { cond, target, .. } => {
                        let target_block = flat_to_block
                            .get(target)
                            .copied()
                            .ok_or_else(|| anyhow!("jump target {target} has no basic block"))?;
                        if blocks.get(ordinal + 1).is_none() {
                            bail!("conditional branch at last block has no fallthrough");
                        }
                        let fallthrough_ordinal = ordinal + 1;
                        let condition = self
                            .read(&locals, &values, cond, analysis)?
                            .repr
                            .ok_or_else(|| anyhow!("branch condition has no LLVM value"))?
                            .into_int_value();
                        if target_block == fallthrough_ordinal {
                            // 条件两条边落到同一基本块：IR 的 `successors` 已去重，
                            // 汇合块的 phi 也只登记一条 incoming；发射无条件分支，
                            // 避免 LLVM 看到两条边而 phi 少一条（verifier 会拒绝）。
                            llvm(
                                self.builder
                                    .build_unconditional_branch(llvm_blocks[fallthrough_ordinal]),
                            )?;
                            terminated = true;
                            break;
                        }
                        if matches!(instruction, Instruction::JmpIf { .. }) {
                            llvm(self.builder.build_conditional_branch(
                                condition,
                                llvm_blocks[target_block],
                                llvm_blocks[fallthrough_ordinal],
                            ))?;
                        } else {
                            llvm(self.builder.build_conditional_branch(
                                condition,
                                llvm_blocks[fallthrough_ordinal],
                                llvm_blocks[target_block],
                            ))?;
                        }
                        terminated = true;
                        break;
                    }
                    _ => {
                        let (flow_terminated, split_exit) = self.emit_instruction(
                            &mut locals,
                            &mut values,
                            signature,
                            instruction,
                            analysis,
                            env_pointer,
                        )?;
                        if let Some(exit) = split_exit {
                            block_exit[ordinal] = exit;
                        }
                        if flow_terminated {
                            terminated = true;
                            break;
                        }
                    }
                }
            }
            if !terminated {
                if ordinal + 1 < blocks.len() {
                    llvm(
                        self.builder
                            .build_unconditional_branch(llvm_blocks[ordinal + 1]),
                    )?;
                } else if signature.return_type == ScalarType::Void {
                    self.release_implicit_local_slots(&locals, analysis)?;
                    llvm(self.builder.build_return(None))?;
                } else {
                    bail!("scalar function without return reached LLVM emission")
                }
            }
            self.emit_phi_incoming(
                ordinal,
                block_exit[ordinal],
                blocks,
                &label_to_ordinal,
                &block_phis,
                &locals,
                &values,
                analysis,
            )?;
        }
        Ok(())
    }

    /// 发射一条指令。返回 `(是否终结当前块, 新的发射出口块)`：受检移位会把
    /// 当前块切成 ok/fail/rest 三段，出口块随之改变（见 `emit_checked_shift`）。
    #[allow(clippy::too_many_arguments)]
    fn emit_instruction(
        &mut self,
        locals: &mut HashMap<usize, Slot<'ctx>>,
        values: &mut HashMap<u32, Value<'ctx>>,
        signature: &OwnedSignature,
        instruction: &Instruction,
        analysis: &FunctionAnalysis,
        env_pointer: Option<PointerValue<'ctx>>,
    ) -> Result<(bool, Option<LlvmBlock<'ctx>>)> {
        let mut split_exit: Option<LlvmBlock<'ctx>> = None;
        match instruction {
            Instruction::Move { dst, src, .. }
            | Instruction::Load { dst, src, .. }
            | Instruction::Store { dst, src, .. } => {
                let value = self.read(&*locals, values, src, analysis)?;
                // R2 拷贝即 retain：把带对象头的值写进新位置前取走一个引用。
                // 参数绑定（`Store`/`Load`/`Move` 的 `Local <- Arg` 形态）是借用——
                // 实参的引用属于调用方，callee 的帧槽不增加持有者；帧前段槽由
                // #614 的 D1（帧前段不释放）在分析层拒绝，在这里 retain 只会把
                // 调用方最后一次 release 变成泄漏。
                let parameter_binding =
                    matches!(dst, Operand::Local(_)) && matches!(src, Operand::Arg(_));
                // 模块 init 写堆根是**转移**：init 临时值没有后续 Drop，源值的引用
                // 直接交给全局槽；函数内的全局赋值是拷贝（源局部值仍会被 Drop），
                // 在 store 处 retain，旧根由 write 释放。全局根统一由
                // `__yx_rt_release_global_roots` 回收。
                let global_move = self.current_function == "__yx_module_init"
                    && matches!(dst, Operand::Global(_))
                    && is_global_heap_root(value.ty);
                // 从借用参数槽读出的值只借用调用方的引用，不在拷贝点 retain。
                let borrowed_copy = matches!(
                    dst,
                    Operand::Value(id) if analysis.borrowed_values.contains(&id.0)
                );
                if !parameter_binding && !global_move && !borrowed_copy {
                    self.retain_owned_value(value)?;
                }
                self.write(&mut *locals, values, dst, value, analysis)?;
            }
            Instruction::Add {
                dst,
                lhs,
                rhs,
                span,
            }
            | Instruction::Sub {
                dst,
                lhs,
                rhs,
                span,
            }
            | Instruction::Mul {
                dst,
                lhs,
                rhs,
                span,
            }
            | Instruction::Div {
                dst,
                lhs,
                rhs,
                span,
            }
            | Instruction::Mod {
                dst,
                lhs,
                rhs,
                span,
            } => {
                let left = self.read(locals, values, lhs, analysis)?;
                let right = self.read(locals, values, rhs, analysis)?;
                let value = if left.ty == ScalarType::String && right.ty == ScalarType::String {
                    // S3.2：String + String 新建带头对象（__yx_rt_str_concat），结果由
                    // dst 收养（R1 同构），这里不再 retain。
                    self.emit_string_concat(left, right)?
                } else if left.ty == ScalarType::Float && right.ty == ScalarType::Float {
                    let lhs = left
                        .repr
                        .ok_or_else(|| anyhow!("float operand has no LLVM value"))?
                        .into_float_value();
                    let rhs = right
                        .repr
                        .ok_or_else(|| anyhow!("float operand has no LLVM value"))?
                        .into_float_value();
                    let repr = match instruction {
                        Instruction::Add { .. } => {
                            llvm(self.builder.build_float_add(lhs, rhs, "fadd"))?
                        }
                        Instruction::Sub { .. } => {
                            llvm(self.builder.build_float_sub(lhs, rhs, "fsub"))?
                        }
                        Instruction::Mul { .. } => {
                            llvm(self.builder.build_float_mul(lhs, rhs, "fmul"))?
                        }
                        Instruction::Div { .. } => {
                            llvm(self.builder.build_float_div(lhs, rhs, "fdiv"))?
                        }
                        // `%` 是 VM 的 floor 取模（符号随除数），不是 LLVM `frem` 的
                        // 截断语义（`-7.5 % 2.0` VM 得 0.5、frem 得 -1.5）——走运行时。
                        Instruction::Mod { .. } => {
                            let call = llvm(self.builder.build_call(
                                self.runtime.floor_mod_f64,
                                &[lhs.into(), rhs.into()],
                                "floor_mod",
                            ))?;
                            call.try_as_basic_value()
                                .basic()
                                .ok_or_else(|| anyhow!("floor mod runtime returned no value"))?
                                .into_float_value()
                        }
                        _ => unreachable!(),
                    };
                    Value {
                        ty: ScalarType::Float,
                        repr: Some(repr.into()),
                    }
                } else {
                    let left = left
                        .repr
                        .ok_or_else(|| anyhow!("integer operand has no LLVM value"))?
                        .into_int_value();
                    let right = right
                        .repr
                        .ok_or_else(|| anyhow!("integer operand has no LLVM value"))?
                        .into_int_value();
                    let runtime = match instruction {
                        Instruction::Add { .. } => self.runtime.add,
                        Instruction::Sub { .. } => self.runtime.sub,
                        Instruction::Mul { .. } => self.runtime.mul,
                        Instruction::Div { .. } => self.runtime.div,
                        Instruction::Mod { .. } => self.runtime.rem,
                        _ => unreachable!(),
                    };
                    let mut args = vec![left.into(), right.into()];
                    args.extend(self.location_args(*span)?);
                    let call = llvm(self.builder.build_call(runtime, &args, "checked"))?;
                    Value {
                        ty: ScalarType::Int,
                        repr: call.try_as_basic_value().basic(),
                    }
                };
                self.write(&mut *locals, values, dst, value, analysis)?;
            }
            Instruction::Neg { dst, src, span } => {
                let operand = self.read(locals, values, src, analysis)?;
                let result = if operand.ty == ScalarType::Float {
                    let value = operand
                        .repr
                        .ok_or_else(|| anyhow!("float operand has no LLVM value"))?
                        .into_float_value();
                    Value {
                        ty: ScalarType::Float,
                        repr: Some(llvm(self.builder.build_float_neg(value, "fneg"))?.into()),
                    }
                } else {
                    let value = operand
                        .repr
                        .ok_or_else(|| anyhow!("integer operand has no LLVM value"))?
                        .into_int_value();
                    let mut args = vec![value.into()];
                    args.extend(self.location_args(*span)?);
                    let call = llvm(self.builder.build_call(
                        self.runtime.neg,
                        &args,
                        "checked_neg",
                    ))?;
                    Value {
                        ty: ScalarType::Int,
                        repr: call.try_as_basic_value().basic(),
                    }
                };
                self.write(&mut *locals, values, dst, result, analysis)?;
            }
            Instruction::Not { dst, src, .. } => {
                let value = self
                    .read(locals, values, src, analysis)?
                    .repr
                    .unwrap()
                    .into_int_value();
                let result = Value {
                    ty: ScalarType::Bool,
                    repr: Some(llvm(self.builder.build_not(value, "not"))?.into()),
                };
                self.write(&mut *locals, values, dst, result, analysis)?;
            }
            Instruction::Eq { dst, lhs, rhs, .. }
            | Instruction::Ne { dst, lhs, rhs, .. }
            | Instruction::Lt { dst, lhs, rhs, .. }
            | Instruction::Le { dst, lhs, rhs, .. }
            | Instruction::Gt { dst, lhs, rhs, .. }
            | Instruction::Ge { dst, lhs, rhs, .. } => {
                let left = self.read(locals, values, lhs, analysis)?;
                let right = self.read(locals, values, rhs, analysis)?;
                // S4.4：容器判等只打开同型 Vec(T) 与同形状 Tuple(...) 的 Eq/Ne；
                // 顺序比较仍不在支持集（分析层已拒绝，这里按不变量响亮失败）。
                let compared = if let (
                    ScalarType::Vec(left_element),
                    ScalarType::Vec(right_element),
                ) = (left.ty, right.ty)
                {
                    if left_element != right_element {
                        bail!(
                            "Vec equality requires the same element type, got {left_element:?} and {right_element:?}"
                        );
                    }
                    let negate = match instruction {
                        Instruction::Eq { .. } => false,
                        Instruction::Ne { .. } => true,
                        other => bail!(
                            "Vec ordering reached LLVM emission: {other:?}; analysis only accepts equality for containers"
                        ),
                    };
                    self.vec_eq_value(left, right, left_element, negate)?
                } else if let (ScalarType::Tuple(left_shape), ScalarType::Tuple(right_shape)) =
                    (left.ty, right.ty)
                {
                    if left_shape != right_shape {
                        bail!(
                            "Tuple equality requires the same shape, got {left_shape:?} and {right_shape:?}"
                        );
                    }
                    let negate = match instruction {
                        Instruction::Eq { .. } => false,
                        Instruction::Ne { .. } => true,
                        other => bail!(
                            "Tuple ordering reached LLVM emission: {other:?}; analysis only accepts equality for containers"
                        ),
                    };
                    self.tuple_eq_value(left, right, left_shape, negate)?
                } else if let (ScalarType::Struct(left_shape), ScalarType::Struct(right_shape)) =
                    (left.ty, right.ty)
                {
                    if left_shape != right_shape {
                        bail!(
                            "Struct equality requires the same shape, got {left_shape:?} and {right_shape:?}"
                        );
                    }
                    let negate = match instruction {
                        Instruction::Eq { .. } => false,
                        Instruction::Ne { .. } => true,
                        other => bail!(
                            "Struct ordering reached LLVM emission: {other:?}; analysis only accepts equality for containers"
                        ),
                    };
                    self.struct_eq_value(left, right, left_shape, negate)?
                } else if !matches!(
                    left.ty,
                    ScalarType::Int | ScalarType::Bool | ScalarType::Float | ScalarType::String
                ) || !matches!(
                    right.ty,
                    ScalarType::Int | ScalarType::Bool | ScalarType::Float | ScalarType::String
                ) {
                    bail!(
                        "comparison operands of type {:?} and {:?} reached LLVM emission; analysis only accepts scalar comparison or same-type container equality",
                        left.ty,
                        right.ty
                    )
                } else if left.ty == ScalarType::String && right.ty == ScalarType::String {
                    // 字符串比较走运行时：显式长度、UTF-8 字节字典序。内容相等不等于
                    // 指针相等——两个内容相同的独立字面量是两个全局，必须比较相等。
                    let (lhs_ptr, lhs_len) = self.string_parts(left)?;
                    let (rhs_ptr, rhs_len) = self.string_parts(right)?;
                    let runtime = match instruction {
                        Instruction::Eq { .. } | Instruction::Ne { .. } => self.runtime.str_eq,
                        _ => self.runtime.str_cmp,
                    };
                    let call = llvm(self.builder.build_call(
                        runtime,
                        &[
                            lhs_ptr.into(),
                            lhs_len.into(),
                            rhs_ptr.into(),
                            rhs_len.into(),
                        ],
                        "str.compare",
                    ))?;
                    let ordering = call
                        .try_as_basic_value()
                        .basic()
                        .ok_or_else(|| anyhow!("string comparison runtime returned no value"))?
                        .into_int_value();
                    // eq 返回 1/0、cmp 返回 -1/0/1，两者都与 0 比较得到 Bool。
                    let predicate = match instruction {
                        Instruction::Eq { .. } => IntPredicate::NE,
                        Instruction::Ne { .. } => IntPredicate::EQ,
                        Instruction::Lt { .. } => IntPredicate::SLT,
                        Instruction::Le { .. } => IntPredicate::SLE,
                        Instruction::Gt { .. } => IntPredicate::SGT,
                        Instruction::Ge { .. } => IntPredicate::SGE,
                        _ => unreachable!(),
                    };
                    llvm(self.builder.build_int_compare(
                        predicate,
                        ordering,
                        self.context.i64_type().const_zero(),
                        "str.compare.result",
                    ))?
                } else if left.ty == ScalarType::Float {
                    let left = left
                        .repr
                        .ok_or_else(|| anyhow!("float operand has no LLVM value"))?
                        .into_float_value();
                    let right = right
                        .repr
                        .ok_or_else(|| anyhow!("float operand has no LLVM value"))?
                        .into_float_value();
                    // 谓词按 IEEE 语义逐项对齐 VM（Rust f64 比较）：NaN 与任何值
                    // 比较都「不等于」，且 `<`/`<=`/`>`/`>=` 全假。因此 `Ne` 必须用
                    // **无序** UNE（ordered ONE 会把 `NaN != NaN` 判成假），其余四个
                    // 用 ordered 谓词即可。
                    let predicate = match instruction {
                        Instruction::Eq { .. } => FloatPredicate::OEQ,
                        Instruction::Ne { .. } => FloatPredicate::UNE,
                        Instruction::Lt { .. } => FloatPredicate::OLT,
                        Instruction::Le { .. } => FloatPredicate::OLE,
                        Instruction::Gt { .. } => FloatPredicate::OGT,
                        Instruction::Ge { .. } => FloatPredicate::OGE,
                        _ => unreachable!(),
                    };
                    llvm(
                        self.builder
                            .build_float_compare(predicate, left, right, "fcompare"),
                    )?
                } else {
                    let left = left
                        .repr
                        .ok_or_else(|| anyhow!("comparison operand has no LLVM value"))?
                        .into_int_value();
                    let right = right
                        .repr
                        .ok_or_else(|| anyhow!("comparison operand has no LLVM value"))?
                        .into_int_value();
                    let predicate = match instruction {
                        Instruction::Eq { .. } => IntPredicate::EQ,
                        Instruction::Ne { .. } => IntPredicate::NE,
                        Instruction::Lt { .. } => IntPredicate::SLT,
                        Instruction::Le { .. } => IntPredicate::SLE,
                        Instruction::Gt { .. } => IntPredicate::SGT,
                        Instruction::Ge { .. } => IntPredicate::SGE,
                        _ => unreachable!(),
                    };
                    llvm(
                        self.builder
                            .build_int_compare(predicate, left, right, "compare"),
                    )?
                };
                self.write(
                    locals,
                    values,
                    dst,
                    Value {
                        ty: ScalarType::Bool,
                        repr: Some(compared.into()),
                    },
                    analysis,
                )?;
            }
            Instruction::MakeClosure { dst, func, env, .. } => {
                // 函数值形状恒为 `{ fnptr, envptr }`：非捕获闭包的 envptr 是 null；
                // 捕获闭包（curry 的逐层固化）把 env 操作数**按值拷贝**进堆环境，
                // 该指针即 envptr，调用点原样作为隐藏的第一实参传回。
                let function = *self
                    .functions
                    .get(func)
                    .ok_or_else(|| anyhow!("closure function {func:?} is not declared"))?;
                let function_pointer = function.as_global_value().as_pointer_value();
                // R1 创建即持有：`__yx_rt_env_alloc` 返回 refcount=1 的载荷指针，
                // 写入 dst 是**收养**——不再 retain（下面的 `write` 不参与计数）。
                let env_pointer = if env.is_empty() {
                    self.context.ptr_type(AddressSpace::default()).const_null()
                } else {
                    self.allocate_closure_env(func, env, &*locals, &*values, analysis)?
                };
                let closure = llvm(self.builder.build_insert_value(
                    closure_type(self.context).get_undef(),
                    function_pointer,
                    0,
                    "closure.fn",
                ))?;
                let closure =
                    llvm(
                        self.builder
                            .build_insert_value(closure, env_pointer, 1, "closure.env"),
                    )?;
                self.write(
                    locals,
                    values,
                    dst,
                    Value {
                        ty: ScalarType::Closure,
                        repr: Some(closure.as_basic_value_enum()),
                    },
                    analysis,
                )?;
            }
            Instruction::CallDyn {
                dst, func, args, ..
            } => {
                // 间接调用：从 `{ fnptr, envptr }` 取两个字段，envptr 作为隐藏的第一
                // 个实参（非捕获时为 null，函数体不会读它）。
                let callee = self.read(&*locals, values, func, analysis)?;
                let representation = callee
                    .repr
                    .ok_or_else(|| anyhow!("CallDyn callee has no LLVM value"))?
                    .into_struct_value();
                let function_pointer = llvm(self.builder.build_extract_value(
                    representation,
                    0,
                    "calldyn.fnptr",
                ))?
                .into_pointer_value();
                let environment = llvm(self.builder.build_extract_value(
                    representation,
                    1,
                    "calldyn.envptr",
                ))?;
                let mut call_arguments: Vec<BasicMetadataValueEnum<'ctx>> =
                    vec![environment.into()];
                let mut param_types: Vec<BasicMetadataTypeEnum<'ctx>> =
                    vec![self.context.ptr_type(AddressSpace::default()).into()];
                for arg in args {
                    let value = self.read(&*locals, values, arg, analysis)?;
                    let llvm_ty = llvm_type(self.context, value.ty)
                        .ok_or_else(|| anyhow!("CallDyn argument has no LLVM type"))?;
                    param_types.push(llvm_ty.into());
                    call_arguments.push(
                        value
                            .repr
                            .ok_or_else(|| anyhow!("CallDyn argument has no LLVM value"))?
                            .into(),
                    );
                }
                let return_type = self.destination_scalar_type(dst.as_ref(), analysis)?;
                let signature = llvm_type(self.context, return_type).map_or_else(
                    || self.context.void_type().fn_type(&param_types, false),
                    |ty| ty.fn_type(&param_types, false),
                );
                let call = llvm(self.builder.build_indirect_call(
                    signature,
                    function_pointer,
                    &call_arguments,
                    "calldyn",
                ))?;
                if let Some(dst) = dst {
                    let returned = if return_type == ScalarType::Void {
                        Value::void()
                    } else {
                        Value {
                            ty: return_type,
                            repr: call.try_as_basic_value().basic(),
                        }
                    };
                    // R3 转移：被调闭包的 Ret 把引用交给 caller，CallDyn 的 dst
                    // 收养（不再 retain）。
                    self.write(&mut *locals, values, dst, returned, analysis)?;
                }
            }
            Instruction::LoadUpvalue {
                dst, upvalue_idx, ..
            } => {
                // 只读取值：闭包体按创建点给出的 env 布局取字段（与 VM 的
                // `LoadUpvalue` 读 `Frame::upvalues` 同语义）。
                let env = signature
                    .closure_env
                    .as_deref()
                    .ok_or_else(|| anyhow!("LoadUpvalue outside a closure function"))?;
                let raw = env_pointer
                    .ok_or_else(|| anyhow!("closure function has no hidden env parameter"))?;
                let value = self.load_env_field(env, raw, *upvalue_idx)?;
                // R2 拷贝即 retain：环境字段是环境对象持有的那份引用，读进新值
                // 前取走一份——否则该值的 Drop(Value) 会释放环境仍要用的引用，
                // 环境字段随即悬空（D 类 UAF）。
                self.retain_owned_value(value)?;
                self.write(&mut *locals, values, dst, value, analysis)?;
            }
            Instruction::StoreUpvalue { .. } => {
                bail!("StoreUpvalue reached LLVM emission; the closure environment is read-only and analysis must reject it")
            }
            Instruction::CloseUpvalue { .. } => {
                bail!("CloseUpvalue reached LLVM emission; the closure environment is a heap copy with no stack slot to close")
            }
            Instruction::Call {
                dst,
                func,
                args,
                def,
                span,
            } => {
                let call_values = args
                    .iter()
                    .map(|arg| self.read(&*locals, values, arg, analysis))
                    .collect::<Result<Vec<_>>>()?;
                let Operand::Const(ConstValue::String(name)) = func else {
                    bail!("indirect call reached LLVM emission")
                };
                let resolved_target = def
                    .and_then(|id| self.analysis.definitions.get(&id.0))
                    .map_or(name.as_str(), String::as_str);
                let generic_key = (
                    span.start.line,
                    span.start.column,
                    resolved_target.to_string(),
                );
                if let Some(shape_id) = analysis.generic_struct_calls.get(&generic_key).copied() {
                    let destination = dst.as_ref().ok_or_else(|| {
                        anyhow!(
                            "generic Struct construction {resolved_target:?} has no destination"
                        )
                    })?;
                    self.emit_struct_create(
                        destination,
                        shape_id,
                        args,
                        &mut *locals,
                        values,
                        analysis,
                    )?;
                } else if name == "std.assert.assert" {
                    self.emit_assert(call_values, *span)?;
                    if let Some(dst) = dst {
                        self.write(&mut *locals, values, dst, Value::void(), analysis)?;
                    }
                } else if let Some(builtin) = super::analysis::std_builtin(name) {
                    let returned = self.emit_std_builtin(name, &call_values, &builtin, *span)?;
                    if let Some(dst) = dst {
                        self.write(&mut *locals, values, dst, returned, analysis)?;
                    }
                } else {
                    let resolved = def
                        .and_then(|id| self.analysis.definitions.get(&id.0))
                        .unwrap_or(name);
                    let target = self.functions[resolved];
                    let signature = &self.analysis.signatures[resolved];
                    let return_type = signature.return_type;
                    let mut call_args = call_values
                        .iter()
                        .filter_map(|value| value.repr.map(Into::into))
                        .collect::<Vec<BasicMetadataValueEnum<'_>>>();
                    if signature.closure_env.is_some() {
                        // 闭包函数 ABI 的第一位是隐藏 env 指针。直接调用没有函数值
                        // 可依，只有非捕获闭包（空布局）能走到这里——捕获闭包的直调
                        // 已由分析层带位置拒绝。
                        call_args.insert(
                            0,
                            self.context
                                .ptr_type(AddressSpace::default())
                                .const_null()
                                .into(),
                        );
                    }
                    let call = llvm(self.builder.build_call(target, &call_args, "call"))?;
                    if let Some(dst) = dst {
                        let returned = if return_type == ScalarType::Void {
                            Value::void()
                        } else {
                            Value {
                                ty: return_type,
                                repr: call.try_as_basic_value().basic(),
                            }
                        };
                        // R3 转移：callee 的 Ret 把引用交给 caller，Call 的 dst
                        // 收养（不再 retain）。
                        self.write(&mut *locals, values, dst, returned, analysis)?;
                    }
                }
            }
            Instruction::Ret { value, .. } => {
                if signature.return_type == ScalarType::Void {
                    // S4.1 / S3.6：没有 Drop(Local) 的拥有局部槽在作用域出口补一次
                    // release（每条 Ret 路径各一次；集合只含非帧前段、非临时、带对象头的槽）。
                    self.release_implicit_local_slots(locals, analysis)?;
                    llvm(self.builder.build_return(None))?;
                } else {
                    let returned = self.read(
                        locals,
                        values,
                        value.as_ref().expect("analysis checked scalar return"),
                        analysis,
                    )?;
                    // R3：Shared（String）的借用返回是**复制**——先 retain 再交出，
                    // 调用方收养的是它自己的一份引用（RFC-009 的 Dup 表）。拥有
                    // 引用的 SSA 值照旧按转移处理；从借用参数槽读出、尚未持有
                    // 自己引用的值也按借用返回复制一次。
                    let borrowed_return = match value.as_ref() {
                        Some(Operand::Value(id)) => analysis.borrowed_values.contains(&id.0),
                        Some(_) => true,
                        None => false,
                    };
                    if owned_value_rule(signature.return_type) == OwnedValueRule::Shared
                        && borrowed_return
                        && !analysis.is_constructor
                    {
                        self.retain_owned_value(returned)?;
                    }
                    // 返回值先取（借用返回已 retain），再释放被移出的容器槽——
                    // 返回的引用不依赖槽位那份引用存活。
                    self.release_implicit_local_slots(locals, analysis)?;
                    llvm(
                        self.builder
                            .build_return(returned.repr.as_ref().map(|v| v as &dyn BasicValue<'_>)),
                    )?;
                }
            }
            Instruction::And { dst, lhs, rhs, .. }
            | Instruction::Or { dst, lhs, rhs, .. }
            | Instruction::Xor { dst, lhs, rhs, .. } => {
                // 位运算按二进制补码逐位处理，不做值范围检查（与 VM 同一语义）。
                let left = self
                    .read(locals, values, lhs, analysis)?
                    .repr
                    .ok_or_else(|| anyhow!("bitwise operand has no LLVM value"))?
                    .into_int_value();
                let right = self
                    .read(locals, values, rhs, analysis)?
                    .repr
                    .ok_or_else(|| anyhow!("bitwise operand has no LLVM value"))?
                    .into_int_value();
                let bits = match instruction {
                    Instruction::And { .. } => {
                        llvm(self.builder.build_and(left, right, "bitwise.and"))?
                    }
                    Instruction::Or { .. } => {
                        llvm(self.builder.build_or(left, right, "bitwise.or"))?
                    }
                    Instruction::Xor { .. } => {
                        llvm(self.builder.build_xor(left, right, "bitwise.xor"))?
                    }
                    _ => unreachable!(),
                };
                self.write(
                    &mut *locals,
                    values,
                    dst,
                    Value {
                        ty: ScalarType::Int,
                        repr: Some(bits.into()),
                    },
                    analysis,
                )?;
            }
            Instruction::Shl {
                dst,
                lhs,
                rhs,
                span,
                ..
            }
            | Instruction::Shr {
                dst,
                lhs,
                rhs,
                span,
                ..
            }
            | Instruction::Sar {
                dst,
                lhs,
                rhs,
                span,
                ..
            } => {
                let left = self
                    .read(locals, values, lhs, analysis)?
                    .repr
                    .ok_or_else(|| anyhow!("shift lhs has no LLVM value"))?
                    .into_int_value();
                let right = self
                    .read(locals, values, rhs, analysis)?
                    .repr
                    .ok_or_else(|| anyhow!("shift rhs has no LLVM value"))?
                    .into_int_value();
                // 移位种类决定发射哪条 LLVM 指令：左移 shl、逻辑右移 lshr、
                // 算术右移 ashr。`>>` 由前端落到 `Sar`（算术），`Shr` 是逻辑右移。
                let arithmetic_right = match instruction {
                    Instruction::Shl { .. } => None,
                    Instruction::Shr { .. } => Some(false),
                    Instruction::Sar { .. } => Some(true),
                    _ => unreachable!(),
                };
                let (shifted, exit) =
                    self.emit_checked_shift(left, right, arithmetic_right, *span)?;
                split_exit = Some(exit);
                self.write(
                    &mut *locals,
                    values,
                    dst,
                    Value {
                        ty: ScalarType::Int,
                        repr: Some(shifted.into()),
                    },
                    analysis,
                )?;
            }
            Instruction::CreateStruct { dst, fields, .. } => {
                // S4.5：结构体构造 = 一次 `struct_alloc` + 逐字段存值。分配
                // 返回 refcount = 1 的句柄，写入 dst 是收养（R1）；第一片只有
                // 标量字段，没有字段 retain/release。
                let ty = self.destination_scalar_type(Some(dst), analysis)?;
                let ScalarType::Struct(shape_id) = ty else {
                    bail!("CreateStruct destination type {ty:?} is not a Struct")
                };
                self.emit_struct_create(dst, shape_id, fields, &mut *locals, values, analysis)?;
            }
            Instruction::NewTuple { dst, items, .. } => {
                // S4.3：元组字面量 = 一次 `tuple_alloc` + 逐字段存值。分配返回
                // refcount = 1 的句柄，写入 dst 是收养（R1）；String 字段在存值前
                // retain（R2），与字段析构的 release 成对。
                let ty = self.destination_scalar_type(Some(dst), analysis)?;
                let ScalarType::Tuple(shape) = ty else {
                    bail!("NewTuple destination type {ty:?} is not a Tuple")
                };
                let struct_ty = tuple_struct_type(self.context, shape)?;
                let size = self
                    .target_data
                    .get_store_size(&struct_ty as &dyn AnyType<'_>);
                let destroy = self
                    .tuple_destroyer(shape)?
                    .map(|pointer| pointer.into())
                    .unwrap_or_else(|| {
                        self.context
                            .ptr_type(AddressSpace::default())
                            .const_null()
                            .into()
                    });
                let call = llvm(self.builder.build_call(
                    self.runtime.tuple_alloc,
                    &[
                        self.context.i64_type().const_int(size, false).into(),
                        destroy,
                    ],
                    "tuple.alloc",
                ))?;
                let handle = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("tuple allocation returned no pointer"))?
                    .into_pointer_value();
                self.write(
                    &mut *locals,
                    values,
                    dst,
                    Value {
                        ty,
                        repr: Some(handle.into()),
                    },
                    analysis,
                )?;
                for (position, item) in items.iter().enumerate() {
                    let value = self.read(&*locals, values, item, analysis)?;
                    let expected = shape
                        .field(position)
                        .expect("analysis checked tuple arity")
                        .scalar();
                    if value.ty != expected {
                        bail!(
                            "NewTuple field {position} is {:?} but the tuple shape says {:?}",
                            value.ty,
                            expected
                        );
                    }
                    if value.ty == ScalarType::String {
                        self.retain_owned_value(value)?;
                    }
                    let field_pointer = self.tuple_field_pointer(handle, shape, position)?;
                    let representation = value
                        .repr
                        .ok_or_else(|| anyhow!("NewTuple field {position} has no LLVM value"))?;
                    llvm(self.builder.build_store(field_pointer, representation))?;
                }
            }
            Instruction::NewDict {
                dst,
                keys,
                values: entries,
                ..
            } => {
                // S4.2：字典字面量 = 一次 `dict_alloc` + 逐对 insert（重复键
                // last-wins 由运行时的插入语义给出）。分配返回 refcount = 1 的
                // 句柄，写入 dst 是收养（R1）；键/值的 String 引用由运行时在
                // 插入时 retain，与 IR 对键/值临时值的 `Drop` 成对。
                let ty = self.destination_scalar_type(Some(dst), analysis)?;
                let ScalarType::Dict { key, value } = ty else {
                    bail!("NewDict destination type {ty:?} is not a Dict container")
                };
                let call = llvm(
                    self.builder.build_call(
                        self.runtime.dict_alloc,
                        &[
                            self.context
                                .i64_type()
                                .const_int(key.runtime_slot_tag(), false)
                                .into(),
                            self.context
                                .i64_type()
                                .const_int(value.runtime_slot_tag(), false)
                                .into(),
                        ],
                        "dict.alloc",
                    ),
                )?;
                let handle = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("dictionary allocation returned no pointer"))?
                    .into_pointer_value();
                self.write(
                    &mut *locals,
                    values,
                    dst,
                    Value {
                        ty,
                        repr: Some(handle.into()),
                    },
                    analysis,
                )?;
                for (key_operand, value_operand) in keys.iter().zip(entries.iter()) {
                    let key_value = self.read(&*locals, values, key_operand, analysis)?;
                    if key_value.ty != key.scalar() {
                        bail!(
                            "NewDict key is {:?} but the Dict key type is {:?}",
                            key_value.ty,
                            key.scalar()
                        )
                    }
                    let value_value = self.read(&*locals, values, value_operand, analysis)?;
                    if value_value.ty != value.scalar() {
                        bail!(
                            "NewDict value is {:?} but the Dict value type is {:?}",
                            value_value.ty,
                            value.scalar()
                        )
                    }
                    let key_pointer = self.spill_dict_key(key_value)?;
                    let value_pointer = self.spill_dict_value(value_value)?;
                    llvm(self.builder.build_call(
                        self.runtime.dict_insert,
                        &[handle.into(), key_pointer.into(), value_pointer.into()],
                        "",
                    ))?;
                }
            }

            Instruction::AllocArray { dst, size, .. } => {
                // S4.1：容器只由**列表字面量**构造（长度是常量），分配走运行时
                // `__yx_rt_vec_alloc`：32 字节头 + 状态块（data/len/cap/elem_size）
                // + 至少 4 个元素容量的零初始化数据区，返回状态块地址（句柄）。
                // 元素字节数按目标数据布局的 store size 求，不手算 ABI。
                let length = match size {
                    Operand::Const(ConstValue::Int(value))
                        if *value >= 0 && *value <= i64::MAX as i128 =>
                    {
                        *value as u64
                    }
                    other => bail!(
                        "AllocArray length operand {other:?} reached LLVM emission; analysis only accepts constant list-literal lengths"
                    ),
                };
                let ty = self.destination_scalar_type(Some(dst), analysis)?;
                let ScalarType::Vec(element) = ty else {
                    bail!("AllocArray destination type {ty:?} is not a Vec container")
                };
                let elem_size = self.vec_element_size(element)?;
                let destroy = self.vec_element_destroy(element);
                let call = llvm(self.builder.build_call(
                    self.runtime.vec_alloc,
                    &[
                        self.context.i64_type().const_int(elem_size, false).into(),
                        self.context.i64_type().const_int(length, false).into(),
                        destroy.into(),
                    ],
                    "vec.alloc",
                ))?;
                let pointer = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("vector allocation returned no pointer"))?
                    .into_pointer_value();
                // R1 创建即持有：分配返回 refcount = 1 的句柄，写入 dst 是收养。
                self.write(
                    &mut *locals,
                    values,
                    dst,
                    Value {
                        ty,
                        repr: Some(pointer.into()),
                    },
                    analysis,
                )?;
            }
            Instruction::LoadField {
                dst, src, field, ..
            } => {
                // S4.5/S4.6：字段读按 StructShape 做类型化 GEP + load。String
                // 字段是拥有值：类型证据存在（lower 会发 Drop）时 retain；类型
                // 显式未知的字段读只按借用读取（`borrowed_field_results`）。
                let container = self.read(&*locals, values, src, analysis)?;
                let ScalarType::Struct(shape_id) = container.ty else {
                    bail!("LoadField source is {:?}, not a Struct", container.ty)
                };
                let shape = self.analysis.struct_shape_table.get(shape_id);
                let field_ty = shape
                    .field(*field)
                    .ok_or_else(|| {
                        anyhow!(
                            "LoadField index {field} is out of range for a {}-field struct",
                            shape.len()
                        )
                    })?
                    .scalar();
                let handle = container
                    .repr
                    .ok_or_else(|| anyhow!("Struct value has no LLVM representation"))?
                    .into_pointer_value();
                let field_pointer = self.struct_field_pointer(handle, shape_id, *field)?;
                let llvm_ty = llvm_type(self.context, field_ty)
                    .ok_or_else(|| anyhow!("Struct field {field_ty:?} has no LLVM form"))?;
                let loaded = llvm(
                    self.builder
                        .build_load(llvm_ty, field_pointer, "struct.field"),
                )?;
                let borrows = matches!(
                    dst,
                    Operand::Value(id) if analysis.borrowed_field_results.contains(&id.0)
                );
                if owns_heap_object(field_ty) && !borrows {
                    self.retain_owned_value(Value {
                        ty: field_ty,
                        repr: Some(loaded),
                    })?;
                }
                self.write(
                    &mut *locals,
                    values,
                    dst,
                    Value {
                        ty: field_ty,
                        repr: Some(loaded),
                    },
                    analysis,
                )?;
            }
            Instruction::StoreField {
                dst, field, src, ..
            } => {
                // S4.5：字段写是原地写共享 Struct；接收者可以是 Ref<Struct>
                // （lower 的自动借用），分析层把它透明映射成 Struct。
                let container = self.read(&*locals, values, dst, analysis)?;
                let ScalarType::Struct(shape_id) = container.ty else {
                    bail!("StoreField destination is {:?}, not a Struct", container.ty)
                };
                let shape = self.analysis.struct_shape_table.get(shape_id);
                let field_ty = shape
                    .field(*field)
                    .ok_or_else(|| {
                        anyhow!(
                            "StoreField index {field} is out of range for a {}-field struct",
                            shape.len()
                        )
                    })?
                    .scalar();
                let value = self.read(&*locals, values, src, analysis)?;
                if value.ty != field_ty {
                    bail!(
                        "StoreField writes {:?} but the struct field type is {field_ty:?}",
                        value.ty
                    );
                }
                let handle = container
                    .repr
                    .ok_or_else(|| anyhow!("Struct value has no LLVM representation"))?
                    .into_pointer_value();
                let field_pointer = self.struct_field_pointer(handle, shape_id, *field)?;
                let representation = value
                    .repr
                    .ok_or_else(|| anyhow!("StoreField value has no LLVM value"))?;
                if owns_heap_object(field_ty) {
                    self.retain_owned_value(value)?;
                    let old = llvm(self.builder.build_load(
                        llvm_type(self.context, field_ty).ok_or_else(|| {
                            anyhow!("StoreField old field {field_ty:?} has no LLVM form")
                        })?,
                        field_pointer,
                        "struct.old.field",
                    ))?;
                    self.release_owned_value(Value {
                        ty: field_ty,
                        repr: Some(old),
                    })?;
                }
                llvm(self.builder.build_store(field_pointer, representation))?;
            }
            Instruction::LoadIndex {
                dst,
                src,
                index,
                span,
            } => {
                let container = self.read(&*locals, values, src, analysis)?;
                // 值表没有类型证据的索引结果只按**借用**读取（IR 没有它的释放
                // 事实）；出现在转移位置的结果在分析层已排除出借用集合，照常
                // 取一份自己的引用（见 `FunctionAnalysis::borrowed_index_results`）。
                let borrows = matches!(
                    dst,
                    Operand::Value(id) if analysis.borrowed_index_results.contains(&id.0)
                );
                match container.ty {
                    ScalarType::Vec(element) => {
                        // S4.1：有符号越界检查（负索引与 `>= len` 同归 E6003，带本
                        // 条指令的位置）→ 按元素布局取地址 → 读取。String 元素读取
                        // 是新持有者（R2 retain），与 lower 为索引结果插入的
                        // Drop(Value) 成对。
                        let handle = container
                            .repr
                            .ok_or_else(|| anyhow!("Vec container has no LLVM representation"))?
                            .into_pointer_value();
                        let index_value = self
                            .read(&*locals, values, index, analysis)?
                            .repr
                            .ok_or_else(|| anyhow!("Vec index has no LLVM value"))?
                            .into_int_value();
                        self.vec_read_check(handle, index_value, *span)?;
                        let element_pointer =
                            self.vec_element_pointer(handle, element, index_value)?;
                        let value = self.vec_element_load(element_pointer, element, !borrows)?;
                        self.write(&mut *locals, values, dst, value, analysis)?;
                    }
                    ScalarType::Tuple(shape) => {
                        // S4.3：常量索引直接按形状做类型化 GEP；索引与边界在分析层
                        // 已按指令形态判定，这里只取常量值。
                        let handle = container
                            .repr
                            .ok_or_else(|| anyhow!("Tuple container has no LLVM representation"))?
                            .into_pointer_value();
                        let index_value = self
                            .read(&*locals, values, index, analysis)?
                            .repr
                            .ok_or_else(|| anyhow!("Tuple index has no LLVM value"))?
                            .into_int_value();
                        let constant = index_value
                            .get_zero_extended_constant()
                            .ok_or_else(|| anyhow!("Tuple index is not a compile-time constant"))?
                            as usize;
                        let field = shape
                            .field(constant)
                            .ok_or_else(|| {
                                anyhow!("Tuple index {constant} is outside the tuple shape")
                            })?
                            .scalar();
                        let field_pointer = self.tuple_field_pointer(handle, shape, constant)?;
                        let field_ty = llvm_type(self.context, field)
                            .ok_or_else(|| anyhow!("Tuple field {field:?} has no LLVM form"))?;
                        let loaded = llvm(self.builder.build_load(
                            field_ty,
                            field_pointer,
                            "tuple.field",
                        ))?;
                        if field == ScalarType::String && !borrows {
                            let handle_pointer = llvm(self.builder.build_struct_gep(
                                string_type(self.context),
                                field_pointer,
                                0,
                                "tuple.string.handle",
                            ))?;
                            let string_handle = llvm(self.builder.build_load(
                                self.context.ptr_type(AddressSpace::default()),
                                handle_pointer,
                                "tuple.string",
                            ))?
                            .into_pointer_value();
                            llvm(self.builder.build_call(
                                self.runtime.retain,
                                &[string_handle.into()],
                                "tuple.string.retain",
                            ))?;
                        }
                        self.write(
                            &mut *locals,
                            values,
                            dst,
                            Value {
                                ty: field,
                                repr: Some(loaded),
                            },
                            analysis,
                        )?;
                    }
                    ScalarType::Dict { key, value } => {
                        // S4.2：按键线性查找（运行时入口）。缺键在运行时写 E6008 +
                        // 本条指令的位置并 exit 1；命中的值槽由运行时给出，发射层
                        // 只做一次类型化读取（String 值按 `borrows` 决定是否 retain）。
                        let handle = container
                            .repr
                            .ok_or_else(|| anyhow!("Dict container has no LLVM representation"))?
                            .into_pointer_value();
                        let key_value = self.read(&*locals, values, index, analysis)?;
                        if key_value.ty != key.scalar() {
                            bail!(
                                "LoadIndex key is {:?} but the Dict key type is {:?}",
                                key_value.ty,
                                key.scalar()
                            )
                        }
                        let key_pointer = self.spill_dict_key(key_value)?;
                        let mut arguments = vec![
                            handle.into(),
                            self.context
                                .i64_type()
                                .const_int(key.runtime_slot_tag(), false)
                                .into(),
                            key_pointer.into(),
                        ];
                        arguments.extend(self.location_args(*span)?);
                        let call = llvm(self.builder.build_call(
                            self.runtime.dict_get,
                            &arguments,
                            "dict.get",
                        ))?;
                        let value_pointer = call
                            .try_as_basic_value()
                            .basic()
                            .ok_or_else(|| anyhow!("dictionary lookup returned no value slot"))?
                            .into_pointer_value();
                        let value =
                            self.load_dict_value(value_pointer, value, !borrows, "dict.value")?;
                        self.write(&mut *locals, values, dst, value, analysis)?;
                    }
                    other => bail!("LoadIndex container is {other:?}, not a Vec or Dict"),
                }
            }
            Instruction::StoreIndex {
                dst,
                index,
                src,
                span,
            } => {
                let container = self.read(&*locals, values, dst, analysis)?;
                match container.ty {
                    ScalarType::Vec(element) => {
                        // S4.1：写共享容器（别名可见）。写路径检查对齐 VM 的
                        // StoreElement：`idx > len` 报 E6003；`idx == len` 是**追加**
                        // ——检查入口扩容并 `len += 1`，随后按当前数据指针写入
                        // （扩容可能搬动数据区，指针必须重新取）。String 元素先
                        // retain 新值、再覆盖、最后 release 旧值；追加槽的旧值是零
                        // 初始化的 null，release 空转；标量元素直接写。
                        let handle = container
                            .repr
                            .ok_or_else(|| anyhow!("Vec container has no LLVM representation"))?
                            .into_pointer_value();
                        let index_value = self
                            .read(&*locals, values, index, analysis)?
                            .repr
                            .ok_or_else(|| anyhow!("Vec index has no LLVM value"))?
                            .into_int_value();
                        let value = self.read(&*locals, values, src, analysis)?;
                        self.vec_write_check(handle, index_value, *span)?;
                        let element_pointer =
                            self.vec_element_pointer(handle, element, index_value)?;
                        self.vec_element_store(element_pointer, element, value)?;
                    }
                    ScalarType::Dict { key, value } => {
                        // S4.2：按键插入或更新（重复键 last-wins）。String 键/值的
                        // 「先 retain 新值 → 覆盖 → release 旧值」由运行时插入入口
                        // 完成——条目区的布局与所有权只有运行时一份。
                        let handle = container
                            .repr
                            .ok_or_else(|| anyhow!("Dict container has no LLVM representation"))?
                            .into_pointer_value();
                        let key_value = self.read(&*locals, values, index, analysis)?;
                        if key_value.ty != key.scalar() {
                            bail!(
                                "StoreIndex key is {:?} but the Dict key type is {:?}",
                                key_value.ty,
                                key.scalar()
                            )
                        }
                        let value_value = self.read(&*locals, values, src, analysis)?;
                        if value_value.ty != value.scalar() {
                            bail!(
                                "StoreIndex value is {:?} but the Dict value type is {:?}",
                                value_value.ty,
                                value.scalar()
                            )
                        }
                        let key_pointer = self.spill_dict_key(key_value)?;
                        let value_pointer = self.spill_dict_value(value_value)?;
                        llvm(self.builder.build_call(
                            self.runtime.dict_insert,
                            &[handle.into(), key_pointer.into(), value_pointer.into()],
                            "",
                        ))?;
                    }
                    other => bail!("StoreIndex container is {other:?}, not a Vec or Dict"),
                }
            }
            Instruction::StringLength { dst, src, .. } => {
                // `StringLength` 对容器是元素数/条目数口径（S4.1 Vec、S4.2 Dict）：
                // 长度由运行时从状态块的 len 读，发射层不另算一份布局。
                let container = self.read(locals, values, src, analysis)?;
                let len = match container.ty {
                    ScalarType::Vec(_) => {
                        let handle = container
                            .repr
                            .ok_or_else(|| anyhow!("Vec container has no LLVM representation"))?;
                        self.vec_len(handle.into_pointer_value(), "vec.len")?
                    }
                    ScalarType::Dict { .. } => {
                        let handle = container
                            .repr
                            .ok_or_else(|| anyhow!("Dict container has no LLVM representation"))?;
                        self.dict_len(handle.into_pointer_value())?
                    }
                    other => {
                        bail!("StringLength container is {other:?}, not a Vec or Dict")
                    }
                };
                self.write(
                    &mut *locals,
                    values,
                    dst,
                    Value {
                        ty: ScalarType::Int,
                        repr: Some(len.into()),
                    },
                    analysis,
                )?;
            }
            Instruction::Contains {
                dst,
                elem,
                container,
                ..
            } => {
                // S4.2：Dict 的键成员判定（`k in d`）。命中返回 true、未命中
                // false；null 句柄按「没有该键」返回 0（与 VM 的未命中同结果，
                // 不释放键）。
                let container_value = self.read(&*locals, values, container, analysis)?;
                let ScalarType::Dict { key, .. } = container_value.ty else {
                    bail!("Contains container is {:?}, not a Dict", container_value.ty)
                };
                let handle = container_value
                    .repr
                    .ok_or_else(|| anyhow!("Dict container has no LLVM representation"))?
                    .into_pointer_value();
                let element = self.read(&*locals, values, elem, analysis)?;
                if element.ty != key.scalar() {
                    bail!(
                        "Contains element is {:?} but the Dict key type is {:?}",
                        element.ty,
                        key.scalar()
                    )
                }
                let key_pointer = self.spill_dict_key(element)?;
                let call = llvm(self.builder.build_call(
                    self.runtime.dict_contains,
                    &[handle.into(), key_pointer.into()],
                    "dict.contains",
                ))?;
                let found = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("dictionary membership returned no value"))?
                    .into_int_value();
                let boolean = llvm(self.builder.build_int_compare(
                    IntPredicate::NE,
                    found,
                    self.context.i64_type().const_zero(),
                    "dict.contains.bool",
                ))?;
                self.write(
                    &mut *locals,
                    values,
                    dst,
                    Value {
                        ty: ScalarType::Bool,
                        repr: Some(boolean.into()),
                    },
                    analysis,
                )?;
            }
            Instruction::Drop { src, .. } => {
                // R4 释放即取走：`Drop(Value)` 消费该 SSA 值持有的那一个引用，
                // 并把值从发射层值表取走——IR 保证此后不再读取（release.rs 的
                // 释放点事实）；若后续读取发生，发射层响亮失败，而不是静默使用
                // 已释放的句柄。
                match src {
                    Operand::Value(id) => {
                        let value = values.get(&id.0).copied().ok_or_else(|| {
                            anyhow!(
                                "Drop of ValueId({}) has no live LLVM definition; a value can be released at most once",
                                id.0
                            )
                        })?;
                        // 借用参数槽读出的值没有自己的引用；Drop 只从值表取走，
                        // 不 release 调用方的那一份。
                        if analysis.borrowed_values.contains(&id.0) {
                            values.remove(&id.0);
                        } else if owns_heap_object(value.ty) {
                            self.release_owned_value(value)?;
                            values.remove(&id.0);
                        }
                    }
                    // Drop(Local)：L3 释放事实的唯一来源（#614）保证每槽恰好一条、
                    // 之后任何路径都不再读；L4 只断言上游契约，发射层对带对象头的
                    // 槽执行「读槽值 → release → 写零」。写零是兜底：若上游事实被
                    // 破坏，读已释放槽退化为确定性空值而不是悬垂指针的 UAF。
                    // 标量/无对象头槽没有 LLVM 释放形态，天然 no-op。
                    Operand::Local(slot) => {
                        let slot_state = locals.get(slot).copied().ok_or_else(|| {
                            anyhow!(
                                "Drop(Local({slot})) has no entry-block alloca; the local release fact must target a declared local"
                            )
                        })?;
                        if owns_heap_object(slot_state.ty) {
                            let value = self.load_slot(slot_state)?;
                            self.release_owned_value(value)?;
                            self.zero_local_slot(slot_state)?;
                        }
                    }
                    // Drop(Global)：全局槽与局部槽同一形态——带对象头的槽执行
                    // 「读槽值 → release → 写零」，标量槽天然 no-op。写零让
                    // 「读已释放的全局槽」退化成确定性空值（String 是空串、
                    // 闭包值是 null），而不是悬垂指针。类型判定复用
                    // `owns_heap_object`：全局边界今天只开到 Int/Bool/String，
                    // 闭包全局在分析层仍被拒绝，这里不为它另立一份名单。
                    Operand::Global(index) => {
                        let ty = self.analysis.globals.get(index).copied().ok_or_else(|| {
                            anyhow!("global slot {index} has no established type")
                        })?;
                        if owns_heap_object(ty) {
                            let pointer = self.globals.get(index).copied().ok_or_else(|| {
                                anyhow!(
                                    "Drop(Global({index})) names a {ty:?} slot with no materialized LLVM pointer; analysis only types declared globals"
                                )
                            })?;
                            let value = self.load_slot(Slot {
                                ty,
                                pointer: Some(pointer),
                            })?;
                            self.release_owned_value(value)?;
                            let llvm_ty = llvm_type(self.context, ty).ok_or_else(|| {
                                anyhow!(
                                    "Drop(Global({index})) names a {ty:?} slot with no LLVM form"
                                )
                            })?;
                            llvm(self.builder.build_store(pointer, llvm_ty.const_zero()))?;
                        }
                    }
                    other => bail!(
                        "Drop of a borrowed operand reached LLVM emission: {other:?}; analysis rejects Arg/Const operands"
                    ),
                }
            }
            Instruction::Phi { .. } => {
                bail!("Phi instruction reached LLVM instruction emitter; Phi must be grouped at block head")
            }
            Instruction::Jmp { .. } | Instruction::JmpIf { .. } | Instruction::JmpIfNot { .. } => {
                bail!("control-flow instruction reached instruction emitter")
            }
            other => bail!("unsupported instruction reached LLVM emission: {other:?}"),
        }
        Ok((matches!(instruction, Instruction::Ret { .. }), split_exit))
    }

    /// 容器（S4.1）元素布局：LLVM 元素类型按目标数据布局取 store size。
    ///
    /// 元素大小由同一份数据布局给出（模块在发射前已带 triple 与 data layout），
    /// C 运行时与发射层不各算一套 ABI：`Bool` 在内存里 1 字节，`String` 是
    /// `{ ptr, i64 }` 的 16 字节（与 `__yx_rt_vec_string_destroy` 的布局断言同源）。
    fn vec_element_size(
        &self,
        element: ContainerScalar,
    ) -> Result<u64> {
        let llvm_ty = llvm_type(self.context, element.scalar())
            .ok_or_else(|| anyhow!("Vec element {element:?} has no LLVM form"))?;
        Ok(self
            .target_data
            .get_store_size(&llvm_ty as &dyn AnyType<'_>))
    }

    /// 容器析构函数指针：标量元素登记 `__yx_rt_vec_destroy`（free 数据区），
    /// `Vec(String)` 登记 `__yx_rt_vec_string_destroy`（逐元素 release + free）。
    fn vec_element_destroy(
        &self,
        element: ContainerScalar,
    ) -> PointerValue<'ctx> {
        let destroy = if element == ContainerScalar::String {
            self.runtime.vec_string_destroy
        } else {
            self.runtime.vec_destroy
        };
        destroy.as_global_value().as_pointer_value()
    }

    /// 容器元素数据指针：`__yx_rt_vec_data(handle)`。扩容会搬动数据区，调用点
    /// 必须在每次索引前重新取，不缓存。
    fn vec_data(
        &mut self,
        handle: PointerValue<'ctx>,
        name: &str,
    ) -> Result<PointerValue<'ctx>> {
        let call = llvm(
            self.builder
                .build_call(self.runtime.vec_data, &[handle.into()], name),
        )?;
        Ok(call
            .try_as_basic_value()
            .basic()
            .ok_or_else(|| anyhow!("vector data returned no pointer"))?
            .into_pointer_value())
    }

    /// 字典条目数：`__yx_rt_dict_len(handle)`（null 句柄返回 0）。
    fn dict_len(
        &mut self,
        handle: PointerValue<'ctx>,
    ) -> Result<inkwell::values::IntValue<'ctx>> {
        let call = llvm(self.builder.build_call(
            self.runtime.dict_len,
            &[handle.into()],
            "dict.len",
        ))?;
        Ok(call
            .try_as_basic_value()
            .basic()
            .ok_or_else(|| anyhow!("dictionary length returned no value"))?
            .into_int_value())
    }

    /// 把一个 Dict 键按值落到入口块预分配的 spill 槽，返回运行时入口要的指针。
    ///
    /// 键与值各有一份槽位表（同一个 `Dict(String, String)` 的键、值类型相同，
    /// 共用一个槽会让后写的值覆盖先写的键）。`Bool` 在这里先零扩展成 `i8`
    /// 再落栈（运行时按 1 字节比较/格式化），其余类型按存储形态直接 store。
    fn spill_dict_key(
        &mut self,
        value: Value<'ctx>,
    ) -> Result<PointerValue<'ctx>> {
        let pointer = self.dict_spill_slot(value.ty, false)?;
        self.write_dict_spill(value, pointer)?;
        Ok(pointer)
    }

    /// 把一个 Dict 值按值落到入口块预分配的值 spill 槽（与键槽分开）。
    fn spill_dict_value(
        &mut self,
        value: Value<'ctx>,
    ) -> Result<PointerValue<'ctx>> {
        let pointer = self.dict_spill_slot(value.ty, true)?;
        self.write_dict_spill(value, pointer)?;
        Ok(pointer)
    }

    /// 取键/值各自的 spill 槽地址；槽位在函数入口块预分配（见 `emit_cfg`）。
    fn dict_spill_slot(
        &self,
        ty: ScalarType,
        value_side: bool,
    ) -> Result<PointerValue<'ctx>> {
        let scalar = ContainerScalar::try_from(ty)
            .map_err(|()| anyhow!("Dict key/value type {ty:?} has no scalar slot form"))?;
        let slots = if value_side {
            &self.dict_value_spill_slots
        } else {
            &self.dict_key_spill_slots
        };
        slots.get(&scalar).copied().ok_or_else(|| {
            anyhow!(
                "Dict slot {scalar:?} has no preallocated spill slot; analysis must record every key/value type"
            )
        })
    }

    /// 按键/值的存储形态写进 spill 槽：`Bool` 零扩展成 `i8`，其余原样 store。
    fn write_dict_spill(
        &mut self,
        value: Value<'ctx>,
        pointer: PointerValue<'ctx>,
    ) -> Result<()> {
        let scalar = ContainerScalar::try_from(value.ty)
            .map_err(|()| anyhow!("Dict key/value type {:?} has no scalar slot form", value.ty))?;
        let repr = value
            .repr
            .ok_or_else(|| anyhow!("Dict key/value has no LLVM representation"))?;
        match scalar {
            ContainerScalar::Int | ContainerScalar::Float | ContainerScalar::String => {
                llvm(self.builder.build_store(pointer, repr))?;
            }
            ContainerScalar::Bool => {
                let widened = llvm(self.builder.build_int_z_extend(
                    repr.into_int_value(),
                    self.context.i64_type(),
                    "dict.spill.bool",
                ))?;
                llvm(self.builder.build_store(pointer, widened))?;
            }
        }
        Ok(())
    }

    /// 从运行时给出的值槽指针读出一个 Dict 值；`own` 决定 `String` 是否取走
    /// 一份引用（R2 retain，与 IR 的释放事实配对）。
    fn load_dict_value(
        &mut self,
        pointer: PointerValue<'ctx>,
        scalar: ContainerScalar,
        own: bool,
        name: &str,
    ) -> Result<Value<'ctx>> {
        let llvm_ty = dict_slot_llvm_type(self.context, scalar)?;
        let loaded = llvm(self.builder.build_load(llvm_ty, pointer, name))?;
        let value = if scalar == ContainerScalar::Bool {
            // Bool 槽是零扩展的 i64：截到 i1 即得布尔值（槽里只有 0/1）。
            let narrowed = llvm(self.builder.build_int_truncate(
                loaded.into_int_value(),
                self.context.bool_type(),
                "dict.value.bool",
            ))?;
            Value {
                ty: ScalarType::Bool,
                repr: Some(narrowed.into()),
            }
        } else {
            Value {
                ty: scalar.scalar(),
                repr: Some(loaded),
            }
        };
        if own && scalar == ContainerScalar::String {
            self.retain_owned_value(value)?;
        }
        Ok(value)
    }

    /// 容器元素数：`__yx_rt_vec_len(handle)`（null 句柄返回 0）。
    fn vec_len(
        &mut self,
        handle: PointerValue<'ctx>,
        name: &str,
    ) -> Result<inkwell::values::IntValue<'ctx>> {
        let call = llvm(
            self.builder
                .build_call(self.runtime.vec_len, &[handle.into()], name),
        )?;
        Ok(call
            .try_as_basic_value()
            .basic()
            .ok_or_else(|| anyhow!("vector length returned no value"))?
            .into_int_value())
    }

    /// Vec 内容判等（S4.4）：走运行时入口，避免发射层为动态长度写循环和
    /// 逐元素分支。入口先比句柄（同一对象直接相等，NaN 元素也因此自反），再比
    /// len，最后按元素种类逐元素比较；Float 按 VM 容器 deep_eq 的位模式比较
    ///（NaN 与同 bit 的 NaN 相等、0.0 与 -0.0 不等），String 按内容比较
    ///（不看元素里的地址）。
    fn vec_eq_value(
        &mut self,
        left: Value<'ctx>,
        right: Value<'ctx>,
        element: ContainerScalar,
        negate: bool,
    ) -> Result<inkwell::values::IntValue<'ctx>> {
        let lhs = left
            .repr
            .ok_or_else(|| anyhow!("Vec lhs has no LLVM representation"))?
            .into_pointer_value();
        let rhs = right
            .repr
            .ok_or_else(|| anyhow!("Vec rhs has no LLVM representation"))?
            .into_pointer_value();
        let kind = self
            .context
            .i64_type()
            .const_int(element.runtime_slot_tag(), false);
        let call = llvm(self.builder.build_call(
            self.runtime.vec_eq,
            &[lhs.into(), rhs.into(), kind.into()],
            "vec.eq",
        ))?;
        let equal = call
            .try_as_basic_value()
            .basic()
            .ok_or_else(|| anyhow!("vector equality returned no value"))?
            .into_int_value();
        // 入口返回 1/0；Eq 看「不等于 0」，Ne 看「等于 0」。
        let predicate = if negate {
            IntPredicate::EQ
        } else {
            IntPredicate::NE
        };
        llvm(self.builder.build_int_compare(
            predicate,
            equal,
            self.context.i64_type().const_zero(),
            "vec.eq.result",
        ))
    }

    /// Tuple 内容判等（S4.4）：字段数固定（1–4），按形状逐字段比较；同一
    /// 句柄先短路为相等（与 VM 的 deep_eq 快速路径一致，含 NaN 字段时也自反）；
    /// 不同句柄要求所有字段都相等（逐字段 AND），再与短路结果做逻辑或。
    /// String 字段按内容比较。
    fn tuple_eq_value(
        &mut self,
        left: Value<'ctx>,
        right: Value<'ctx>,
        shape: TupleShape,
        negate: bool,
    ) -> Result<inkwell::values::IntValue<'ctx>> {
        let lhs = left
            .repr
            .ok_or_else(|| anyhow!("Tuple lhs has no LLVM representation"))?
            .into_pointer_value();
        let rhs = right
            .repr
            .ok_or_else(|| anyhow!("Tuple rhs has no LLVM representation"))?
            .into_pointer_value();
        // 句柄相同 ⇒ 相等（含 NaN 字段）。这不是优化：VM 的 deep_eq 对同一
        // Handle 直接返回 true，逐字段比较 NaN 会给出相反结果。
        let same_handle =
            llvm(
                self.builder
                    .build_int_compare(IntPredicate::EQ, lhs, rhs, "tuple.same"),
            )?;
        // 不同句柄必须**所有**字段都相等（逐字段 AND），再与同一句柄短路
        // 结果做 OR。字段比较不能写成 OR——那会让「一个字段相等」被误判为
        // 整个元组相等。
        let mut fields_equal = self.context.bool_type().const_all_ones();
        for (index, field) in shape.fields().enumerate() {
            let left_pointer = self.tuple_field_pointer(lhs, shape, index)?;
            let right_pointer = self.tuple_field_pointer(rhs, shape, index)?;
            let field_ty = llvm_type(self.context, field.scalar())
                .ok_or_else(|| anyhow!("Tuple field {field:?} has no LLVM form"))?;
            let left_field = llvm(
                self.builder
                    .build_load(field_ty, left_pointer, "tuple.left"),
            )?;
            let right_field = llvm(self.builder.build_load(
                field_ty,
                right_pointer,
                "tuple.right",
            ))?;
            let field_equal =
                self.scalar_field_eq_value(left_field, right_field, field.scalar())?;
            fields_equal = llvm(self.builder.build_and(
                fields_equal,
                field_equal,
                "tuple.field.eq",
            ))?;
        }
        let equal = llvm(
            self.builder
                .build_or(same_handle, fields_equal, "tuple.equal"),
        )?;
        if negate {
            llvm(self.builder.build_not(equal, "tuple.ne"))
        } else {
            Ok(equal)
        }
    }

    /// 标量字段比较：Tuple/Struct 共用。String 按内容、Float 按 VM deep_eq
    /// 的位模式、Int/Bool 按值。
    fn scalar_field_eq_value(
        &mut self,
        left_field: BasicValueEnum<'ctx>,
        right_field: BasicValueEnum<'ctx>,
        ty: ScalarType,
    ) -> Result<IntValue<'ctx>> {
        match ty {
            ScalarType::String => {
                let left_value = Value {
                    ty: ScalarType::String,
                    repr: Some(left_field),
                };
                let right_value = Value {
                    ty: ScalarType::String,
                    repr: Some(right_field),
                };
                let (left_data, left_len) = self.string_parts(left_value)?;
                let (right_data, right_len) = self.string_parts(right_value)?;
                let call = llvm(self.builder.build_call(
                    self.runtime.str_eq,
                    &[
                        left_data.into(),
                        left_len.into(),
                        right_data.into(),
                        right_len.into(),
                    ],
                    "field.str.eq",
                ))?;
                let equal = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("string field equality returned no value"))?
                    .into_int_value();
                llvm(self.builder.build_int_compare(
                    IntPredicate::NE,
                    equal,
                    self.context.i64_type().const_zero(),
                    "field.str.eq.result",
                ))
            }
            ScalarType::Float => {
                let left_bits = llvm(self.builder.build_bit_cast(
                    left_field,
                    self.context.i64_type(),
                    "field.float.left.bits",
                ))?
                .into_int_value();
                let right_bits = llvm(self.builder.build_bit_cast(
                    right_field,
                    self.context.i64_type(),
                    "field.float.right.bits",
                ))?
                .into_int_value();
                llvm(self.builder.build_int_compare(
                    IntPredicate::EQ,
                    left_bits,
                    right_bits,
                    "field.float.eq",
                ))
            }
            ScalarType::Int | ScalarType::Bool => llvm(self.builder.build_int_compare(
                IntPredicate::EQ,
                left_field.into_int_value(),
                right_field.into_int_value(),
                "field.int.eq",
            )),
            other => bail!("field {other:?} has no equality form"),
        }
    }
    /// Struct 内容判等（S4.6）：同一句柄短路；不同句柄逐字段 AND。标量字段
    /// 用 `scalar_field_eq_value`；嵌套 Struct 字段递归比较。
    fn struct_eq_value(
        &mut self,
        left: Value<'ctx>,
        right: Value<'ctx>,
        shape_id: StructShapeId,
        negate: bool,
    ) -> Result<IntValue<'ctx>> {
        let lhs = left
            .repr
            .ok_or_else(|| anyhow!("Struct lhs has no LLVM representation"))?
            .into_pointer_value();
        let rhs = right
            .repr
            .ok_or_else(|| anyhow!("Struct rhs has no LLVM representation"))?
            .into_pointer_value();
        let same_handle =
            llvm(
                self.builder
                    .build_int_compare(IntPredicate::EQ, lhs, rhs, "struct.same"),
            )?;
        let shape = self.analysis.struct_shape_table.get(shape_id);
        let mut fields_equal = self.context.bool_type().const_all_ones();
        for (index, field) in shape.fields().enumerate() {
            let left_pointer = self.struct_field_pointer(lhs, shape_id, index)?;
            let right_pointer = self.struct_field_pointer(rhs, shape_id, index)?;
            let field_equal = match field {
                StructFieldShape::Scalar(slot) => {
                    let field_ty = llvm_type(self.context, slot.scalar())
                        .ok_or_else(|| anyhow!("Struct field {slot:?} has no LLVM form"))?;
                    let left_field = llvm(self.builder.build_load(
                        field_ty,
                        left_pointer,
                        "struct.left",
                    ))?;
                    let right_field = llvm(self.builder.build_load(
                        field_ty,
                        right_pointer,
                        "struct.right",
                    ))?;
                    self.scalar_field_eq_value(left_field, right_field, slot.scalar())?
                }
                StructFieldShape::Struct(child) => {
                    let pointer_type = self.context.ptr_type(AddressSpace::default());
                    let left_child = llvm(self.builder.build_load(
                        pointer_type,
                        left_pointer,
                        "struct.left.child",
                    ))?
                    .into_pointer_value();
                    let right_child = llvm(self.builder.build_load(
                        pointer_type,
                        right_pointer,
                        "struct.right.child",
                    ))?
                    .into_pointer_value();
                    self.struct_eq_value(
                        Value {
                            ty: ScalarType::Struct(child),
                            repr: Some(left_child.into()),
                        },
                        Value {
                            ty: ScalarType::Struct(child),
                            repr: Some(right_child.into()),
                        },
                        child,
                        false,
                    )?
                }
            };
            fields_equal = llvm(self.builder.build_and(
                fields_equal,
                field_equal,
                "struct.field.eq",
            ))?;
        }
        let equal = llvm(
            self.builder
                .build_or(same_handle, fields_equal, "struct.equal"),
        )?;
        if negate {
            llvm(self.builder.build_not(equal, "struct.ne"))
        } else {
            Ok(equal)
        }
    }
    /// 读路径越界检查：`0 <= index < len`，否则 E6003 + 位置（范围内正常返回）。
    fn vec_read_check(
        &mut self,
        handle: PointerValue<'ctx>,
        index: inkwell::values::IntValue<'ctx>,
        span: Span,
    ) -> Result<()> {
        let mut args = vec![handle.into(), index.into()];
        args.extend(self.location_args(span)?);
        llvm(
            self.builder
                .build_call(self.runtime.vec_read_check, &args, ""),
        )?;
        Ok(())
    }

    /// 写路径检查：`0 <= index <= len`；`index == len` 时运行时扩容并
    /// `len += 1`（对齐 VM 的 append），越界写 E6003 + 位置并 exit 1。
    fn vec_write_check(
        &mut self,
        handle: PointerValue<'ctx>,
        index: inkwell::values::IntValue<'ctx>,
        span: Span,
    ) -> Result<()> {
        let mut args = vec![handle.into(), index.into()];
        args.extend(self.location_args(span)?);
        llvm(
            self.builder
                .build_call(self.runtime.vec_write_check, &args, ""),
        )?;
        Ok(())
    }

    /// 容器第 `index` 个元素的地址：按元素类型做类型化 GEP（不手算偏移）。
    fn vec_element_pointer(
        &mut self,
        handle: PointerValue<'ctx>,
        element: ContainerScalar,
        index: inkwell::values::IntValue<'ctx>,
    ) -> Result<PointerValue<'ctx>> {
        let llvm_ty = llvm_type(self.context, element.scalar())
            .ok_or_else(|| anyhow!("Vec element {element:?} has no LLVM form"))?;
        // 扩容可能搬动数据区：每次索引都从状态块重新取数据指针，不缓存。
        let data = self.vec_data(handle, "vec.data")?;
        // SAFETY: 索引在调用点已经过读/写路径检查；GEP 的元素类型与分配时的
        // 元素大小同源（同一份目标数据布局）。
        llvm(unsafe {
            self.builder
                .build_gep(llvm_ty, data, &[index], "vec.element")
        })
    }

    /// 读取容器元素：String 元素读取是**新持有者**（R2 retain），标量按值。
    ///
    /// `own` 为 false 时按借用读取（不 retain）：值表对这条 `LoadIndex` 结果没有
    /// 类型证据、IR 也没有它的释放事实，借用是唯一不需要凭空造释放点的语义。
    fn vec_element_load(
        &mut self,
        pointer: PointerValue<'ctx>,
        element: ContainerScalar,
        own: bool,
    ) -> Result<Value<'ctx>> {
        let llvm_ty = llvm_type(self.context, element.scalar())
            .ok_or_else(|| anyhow!("Vec element {element:?} has no LLVM form"))?;
        let loaded = llvm(self.builder.build_load(llvm_ty, pointer, "vec.load"))?;
        let value = Value {
            ty: element.scalar(),
            repr: Some(loaded),
        };
        if own && element == ContainerScalar::String {
            self.retain_owned_value(value)?;
        }
        Ok(value)
    }

    /// 写入容器元素：String 元素先 retain 新值、再覆盖、最后 release 旧值；
    /// 标量直接写。旧值在覆盖前已读进寄存器，释放它不会动到新值。
    fn vec_element_store(
        &mut self,
        pointer: PointerValue<'ctx>,
        element: ContainerScalar,
        value: Value<'ctx>,
    ) -> Result<()> {
        let repr = value
            .repr
            .ok_or_else(|| anyhow!("Vec element value has no LLVM representation"))?;
        if element != ContainerScalar::String {
            llvm(self.builder.build_store(pointer, repr))?;
            return Ok(());
        }
        let string_ty = string_type(self.context);
        let previous = llvm(self.builder.build_load(string_ty, pointer, "vec.previous"))?;
        self.retain_owned_value(value)?;
        llvm(self.builder.build_store(pointer, repr))?;
        self.release_owned_value(Value {
            ty: ScalarType::String,
            repr: Some(previous),
        })?;
        Ok(())
    }

    /// 没有 `Drop(Local)` 事实的拥有局部槽在作用域出口补一次 release（S4.1/S3.6）。
    ///
    /// 所有权层把值的绑定/传参/返回记成 **Move** 时，源槽不再进入释放计划
    /// （本函数里没有它的 `Drop(Local)`）。AOT 的调用 ABI 是**借用**（callee 不
    /// 拥有实参，见 R2/R3），所以这份引用仍由调用方在作用域出口释放。集合由
    /// 分析层给出（`FunctionAnalysis::implicit_local_releases`）：非帧前段、
    /// 非临时槽、带对象头且没有 `Drop(Local)` 事实的槽位。每条 `Ret` 路径各发一次，
    /// 槽位在入口块零初始化，未写过的路径上 release(null) 空转。
    ///
    /// release.rs 头部明说：后端拷贝语义让每个持有者各持一份引用；释放点不够时
    /// 由后端按 IR 事实自己收紧——这条就是那次收紧。
    fn release_implicit_local_slots(
        &mut self,
        locals: &HashMap<usize, Slot<'ctx>>,
        analysis: &FunctionAnalysis,
    ) -> Result<()> {
        for slot in &analysis.implicit_local_releases {
            let Some(slot_state) = locals.get(slot).copied() else {
                continue;
            };
            if !owns_heap_object(slot_state.ty) {
                continue;
            }
            let value = self.load_slot(slot_state)?;
            self.release_owned_value(value)?;
            self.zero_local_slot(slot_state)?;
        }
        Ok(())
    }
    /// 受检移位：位移量先截断成 `u32`（与 VM 的 `b as u32` 同口径），只有 `< 64`
    /// 才发射移位指令；越界进入带位置的运行时失败块（E6007），不静默 wrap。
    ///
    /// `arithmetic_right` 决定发射哪条指令：`None` = 左移 `shl`，`Some(false)` =
    /// 逻辑右移 `lshr`，`Some(true)` = 算术右移 `ashr`。前端把 `>>` 降到 `Sar`，
    /// 因此有符号右移走 `ashr`；`Shr` 是逻辑右移，留给未来的无符号右移运算符。
    ///
    /// 守卫把当前块切成三段：`shift.ok`（移位）→ `shift.rest`（本 IR 块的余下
    /// 指令与新出口）、`shift.fail`（失败入口 + `unreachable`）。调用方必须把
    /// 返回的出口块登记到 IR 块的发射出口上，否则后继块的 Phi incoming 会登记错
    /// 前驱。
    fn emit_checked_shift(
        &mut self,
        lhs: inkwell::values::IntValue<'ctx>,
        rhs: inkwell::values::IntValue<'ctx>,
        arithmetic_right: Option<bool>,
        span: Span,
    ) -> Result<(inkwell::values::IntValue<'ctx>, LlvmBlock<'ctx>)> {
        let function = self
            .builder
            .get_insert_block()
            .and_then(|block| block.get_parent())
            .ok_or_else(|| anyhow!("shift guard needs an enclosing function"))?;
        let amount = llvm(self.builder.build_int_truncate(
            rhs,
            self.context.i32_type(),
            "shift.amount",
        ))?;
        let in_range = llvm(self.builder.build_int_compare(
            IntPredicate::ULT,
            amount,
            self.context.i32_type().const_int(64, false),
            "shift.in_range",
        ))?;
        let ok_block = self.context.append_basic_block(function, "shift.ok");
        let fail_block = self.context.append_basic_block(function, "shift.fail");
        let rest_block = self.context.append_basic_block(function, "shift.rest");
        llvm(
            self.builder
                .build_conditional_branch(in_range, ok_block, fail_block),
        )?;

        self.builder.position_at_end(ok_block);
        let amount = llvm(self.builder.build_int_z_extend(
            amount,
            self.context.i64_type(),
            "shift.amount.i64",
        ))?;
        let shifted = match arithmetic_right {
            None => llvm(self.builder.build_left_shift(lhs, amount, "shift.value"))?,
            // `sign_extend = true` 得 ashr（算术右移），`false` 得 lshr（逻辑右移）。
            Some(sign_extend) => {
                llvm(
                    self.builder
                        .build_right_shift(lhs, amount, sign_extend, "shift.value"),
                )?
            }
        };
        llvm(self.builder.build_unconditional_branch(rest_block))?;

        self.builder.position_at_end(fail_block);
        let args = self.location_args(span)?;
        llvm(
            self.builder
                .build_call(self.runtime.shift_overflow, &args, ""),
        )?;
        llvm(self.builder.build_unreachable())?;

        self.builder.position_at_end(rest_block);
        Ok((shifted, rest_block))
    }

    fn emit_assert(
        &mut self,
        values: Vec<Value<'ctx>>,
        span: Span,
    ) -> Result<()> {
        let condition = values[0].repr.unwrap().into_int_value();
        let condition = llvm(self.builder.build_int_z_extend(
            condition,
            self.context.i64_type(),
            "assert_condition",
        ))?;
        let message = if values.len() == 2 {
            values[1]
        } else {
            self.string_value("assert condition is false")?
        };
        let repr = message.repr.unwrap().into_struct_value();
        let pointer = llvm(
            self.builder
                .build_extract_value(repr, 0, "assert_message_ptr"),
        )?;
        let length = llvm(
            self.builder
                .build_extract_value(repr, 1, "assert_message_len"),
        )?;
        let mut args = vec![condition.into()];
        args.extend(self.location_args(span)?);
        args.push(pointer.into());
        args.push(length.into());
        llvm(self.builder.build_call(self.runtime.assert, &args, ""))?;
        Ok(())
    }

    /// 目标操作数的标量类型（CallDyn 的返回类型）：值看值表、槽位看分析层的槽位类型。
    fn destination_scalar_type(
        &self,
        dst: Option<&Operand>,
        analysis: &FunctionAnalysis,
    ) -> Result<ScalarType> {
        match dst {
            None => Ok(ScalarType::Void),
            Some(Operand::Value(id)) => analysis.value_type(*id),
            Some(Operand::Local(slot)) => {
                let declared = analysis.locals.get(slot).copied();
                if let Some(ty) = declared.filter(|ty| *ty != ScalarType::Void) {
                    return Ok(ty);
                }
                // 模块 init 的无类型临时槽可能只在全局 store 处有类型事实；
                // 其余 Void/缺失槽保持原有错误或 Void 语义。
                analysis
                    .global_local_hints
                    .get(slot)
                    .copied()
                    .or(declared)
                    .ok_or_else(|| anyhow!("CallDyn destination slot {slot} has no analysis type"))
            }
            Some(Operand::Global(index)) => self
                .analysis
                .globals
                .get(index)
                .copied()
                .ok_or_else(|| anyhow!("destination global slot {index} has no analysis type")),
            Some(other) => bail!("CallDyn destination {other:?} has no scalar type"),
        }
    }

    /// 发射 `std` 白名单里的一条内建（批次 4.6）。
    ///
    /// 显示口径与 VM 的 `format_value_with_prefix` 逐字节对齐：`Int` 十进制、
    /// `Bool` 为 `true`/`false`、`String` 按显式长度输出原始 UTF-8 字节（不以 NUL
    /// 为界）；换行只由 `println` 追加。
    fn emit_std_builtin(
        &mut self,
        name: &str,
        args: &[Value<'ctx>],
        _builtin: &super::analysis::StdBuiltin,
        span: Span,
    ) -> Result<Value<'ctx>> {
        match name {
            "std.math.abs" => self.emit_math_i64_unary(self.runtime.math_abs, args, "abs"),
            "std.math.max" => self.emit_math_i64_binary(self.runtime.math_max, args, "max"),
            "std.math.clamp" => {
                let (value, min, max) = match args {
                    [value, min, max, ..] => (value, min, max),
                    _ => bail!("std.math.clamp expects three arguments"),
                };
                let value = value
                    .repr
                    .ok_or_else(|| anyhow!("std.math.clamp value has no LLVM value"))?
                    .into_int_value();
                let min = min
                    .repr
                    .ok_or_else(|| anyhow!("std.math.clamp min has no LLVM value"))?
                    .into_int_value();
                let max = max
                    .repr
                    .ok_or_else(|| anyhow!("std.math.clamp max has no LLVM value"))?
                    .into_int_value();
                let mut call_args = vec![value.into(), min.into(), max.into()];
                call_args.extend(self.location_args(span)?);
                let call = llvm(self.builder.build_call(
                    self.runtime.math_clamp,
                    &call_args,
                    "math.clamp",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("std.math.clamp returned no value"))?;
                Ok(Value {
                    ty: ScalarType::Int,
                    repr: Some(result),
                })
            }
            "std.math.min" => self.emit_math_i64_binary(self.runtime.math_min, args, "min"),
            "std.math.fabs" => self.emit_math_f64_unary(self.runtime.math_fabs, args, "fabs"),
            "std.math.fmax" => self.emit_math_f64_binary(self.runtime.math_fmax, args, "fmax"),
            "std.math.fmin" => self.emit_math_f64_binary(self.runtime.math_fmin, args, "fmin"),
            "std.math.sqrt" => self.emit_math_f64_unary(self.runtime.math_sqrt, args, "sqrt"),
            "std.math.floor" => self.emit_math_f64_unary(self.runtime.math_floor, args, "floor"),
            "std.math.ceil" => self.emit_math_f64_unary(self.runtime.math_ceil, args, "ceil"),
            "std.math.round" => self.emit_math_f64_unary(self.runtime.math_round, args, "round"),
            "std.math.pow" => self.emit_math_f64_binary(self.runtime.math_pow, args, "pow"),
            "std.math.sin" => self.emit_math_f64_unary(self.runtime.math_sin, args, "sin"),
            "std.math.cos" => self.emit_math_f64_unary(self.runtime.math_cos, args, "cos"),
            "std.math.tan" => self.emit_math_f64_unary(self.runtime.math_tan, args, "tan"),
            "std.math.PI" => Ok(Value {
                ty: ScalarType::Float,
                repr: Some(
                    self.context
                        .f64_type()
                        .const_float(std::f64::consts::PI)
                        .into(),
                ),
            }),
            "std.math.E" => Ok(Value {
                ty: ScalarType::Float,
                repr: Some(
                    self.context
                        .f64_type()
                        .const_float(std::f64::consts::E)
                        .into(),
                ),
            }),
            "std.math.TAU" => Ok(Value {
                ty: ScalarType::Float,
                repr: Some(
                    self.context
                        .f64_type()
                        .const_float(std::f64::consts::TAU)
                        .into(),
                ),
            }),

            "std.io.read_line" => {
                let call = llvm(
                    self.builder
                        .build_call(self.runtime.read_line, &[], "read_line"),
                )?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("std.io.read_line returned no value"))?;
                Ok(Value {
                    ty: ScalarType::String,
                    repr: Some(result),
                })
            }
            "std.fs.read_file" => {
                let path = args
                    .first()
                    .ok_or_else(|| anyhow!("std.fs.read_file has no path"))?;
                let (path_ptr, path_len) = self.string_parts(*path)?;
                let call = llvm(self.builder.build_call(
                    self.runtime.fs_read_file,
                    &[path_ptr.into(), path_len.into()],
                    "fs.read_file",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("std.fs.read_file returned no value"))?;
                Ok(Value {
                    ty: ScalarType::String,
                    repr: Some(result),
                })
            }
            "std.fs.write_file" | "std.fs.append_file" => {
                let (path, content) = match args {
                    [path, content, ..] => (path, content),
                    _ => bail!("{name} expects a path and content"),
                };
                let (path_ptr, path_len) = self.string_parts(*path)?;
                let (content_ptr, content_len) = self.string_parts(*content)?;
                let append = self
                    .context
                    .i64_type()
                    .const_int(u64::from(name == "std.fs.append_file"), false);
                let call = llvm(self.builder.build_call(
                    self.runtime.fs_write_file,
                    &[
                        path_ptr.into(),
                        path_len.into(),
                        content_ptr.into(),
                        content_len.into(),
                        append.into(),
                    ],
                    "fs.write_file",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("{name} returned no value"))?
                    .into_int_value();
                let success = llvm(self.builder.build_int_compare(
                    IntPredicate::NE,
                    result,
                    self.context.i64_type().const_zero(),
                    "fs.write.success",
                ))?;
                Ok(Value {
                    ty: ScalarType::Bool,
                    repr: Some(success.into()),
                })
            }
            "std.fs.exists" | "std.fs.is_file" | "std.fs.is_dir" => {
                let path = args.first().ok_or_else(|| anyhow!("{name} has no path"))?;
                let (path_ptr, path_len) = self.string_parts(*path)?;
                let kind = match name {
                    "std.fs.exists" => 0,
                    "std.fs.is_file" => 1,
                    _ => 2,
                };
                let call = llvm(self.builder.build_call(
                    self.runtime.fs_stat,
                    &[
                        path_ptr.into(),
                        path_len.into(),
                        self.context.i64_type().const_int(kind, false).into(),
                    ],
                    "fs.stat",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("{name} returned no value"))?
                    .into_int_value();
                let found = llvm(self.builder.build_int_compare(
                    IntPredicate::NE,
                    result,
                    self.context.i64_type().const_zero(),
                    "fs.stat.found",
                ))?;
                Ok(Value {
                    ty: ScalarType::Bool,
                    repr: Some(found.into()),
                })
            }
            "std.fs.path_join" => {
                let (base, rel) = match args {
                    [base, rel, ..] => (base, rel),
                    _ => bail!("std.fs.path_join expects two string arguments"),
                };
                let (base_ptr, base_len) = self.string_parts(*base)?;
                let (rel_ptr, rel_len) = self.string_parts(*rel)?;
                let call = llvm(self.builder.build_call(
                    self.runtime.fs_path_join,
                    &[
                        base_ptr.into(),
                        base_len.into(),
                        rel_ptr.into(),
                        rel_len.into(),
                    ],
                    "fs.path_join",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("std.fs.path_join returned no value"))?;
                Ok(Value {
                    ty: ScalarType::String,
                    repr: Some(result),
                })
            }
            "std.fs.path_basename" | "std.fs.path_dirname" | "std.fs.path_extension" => {
                let path = args.first().ok_or_else(|| anyhow!("{name} has no path"))?;
                let (path_ptr, path_len) = self.string_parts(*path)?;
                let runtime = match name {
                    "std.fs.path_basename" => self.runtime.fs_path_basename,
                    "std.fs.path_dirname" => self.runtime.fs_path_dirname,
                    _ => self.runtime.fs_path_extension,
                };
                let call = llvm(self.builder.build_call(
                    runtime,
                    &[path_ptr.into(), path_len.into()],
                    "fs.path_part",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("{name} returned no value"))?;
                Ok(Value {
                    ty: ScalarType::String,
                    repr: Some(result),
                })
            }
            "std.fs.mkdir" | "std.fs.mkdir_all" => {
                let path = args.first().ok_or_else(|| anyhow!("{name} has no path"))?;
                let (path_ptr, path_len) = self.string_parts(*path)?;
                let recursive = self
                    .context
                    .i64_type()
                    .const_int(u64::from(name == "std.fs.mkdir_all"), false);
                let call = llvm(self.builder.build_call(
                    self.runtime.fs_mkdir,
                    &[path_ptr.into(), path_len.into(), recursive.into()],
                    "fs.mkdir",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("{name} returned no value"))?
                    .into_int_value();
                let success = llvm(self.builder.build_int_compare(
                    IntPredicate::NE,
                    result,
                    self.context.i64_type().const_zero(),
                    "fs.mkdir.success",
                ))?;
                Ok(Value {
                    ty: ScalarType::Bool,
                    repr: Some(success.into()),
                })
            }
            "std.fs.rmdir" | "std.fs.remove" => {
                let path = args.first().ok_or_else(|| anyhow!("{name} has no path"))?;
                let (path_ptr, path_len) = self.string_parts(*path)?;
                let runtime = if name == "std.fs.rmdir" {
                    self.runtime.fs_rmdir
                } else {
                    self.runtime.fs_remove
                };
                let call = llvm(self.builder.build_call(
                    runtime,
                    &[path_ptr.into(), path_len.into()],
                    "fs.remove",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("{name} returned no value"))?
                    .into_int_value();
                let success = llvm(self.builder.build_int_compare(
                    IntPredicate::NE,
                    result,
                    self.context.i64_type().const_zero(),
                    "fs.remove.success",
                ))?;
                Ok(Value {
                    ty: ScalarType::Bool,
                    repr: Some(success.into()),
                })
            }
            "std.fs.copy" | "std.fs.rename" => {
                let (src, dst) = match args {
                    [src, dst, ..] => (src, dst),
                    _ => bail!("{name} expects a source and destination"),
                };
                let (src_ptr, src_len) = self.string_parts(*src)?;
                let (dst_ptr, dst_len) = self.string_parts(*dst)?;
                let runtime = if name == "std.fs.copy" {
                    self.runtime.fs_copy
                } else {
                    self.runtime.fs_rename
                };
                let call = llvm(self.builder.build_call(
                    runtime,
                    &[
                        src_ptr.into(),
                        src_len.into(),
                        dst_ptr.into(),
                        dst_len.into(),
                    ],
                    "fs.copy",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("{name} returned no value"))?
                    .into_int_value();
                let success = llvm(self.builder.build_int_compare(
                    IntPredicate::NE,
                    result,
                    self.context.i64_type().const_zero(),
                    "fs.copy.success",
                ))?;
                Ok(Value {
                    ty: ScalarType::Bool,
                    repr: Some(success.into()),
                })
            }
            "std.fs.read_dir" | "std.fs.walk" => {
                let path = args.first().ok_or_else(|| anyhow!("{name} has no path"))?;
                let (path_ptr, path_len) = self.string_parts(*path)?;
                let runtime = if name == "std.fs.read_dir" {
                    self.runtime.fs_read_dir
                } else {
                    self.runtime.fs_walk
                };
                let call = llvm(self.builder.build_call(
                    runtime,
                    &[path_ptr.into(), path_len.into()],
                    "fs.entries",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("{name} returned no value"))?;
                Ok(Value {
                    ty: ScalarType::Vec(ContainerScalar::String),
                    repr: Some(result),
                })
            }
            "std.convert.to_string" => {
                let argument = args
                    .first()
                    .ok_or_else(|| anyhow!("std.convert.to_string has no argument"))?;
                let call = match argument.ty {
                    ScalarType::Int => {
                        let raw = argument
                            .repr
                            .ok_or_else(|| anyhow!("integer to_string has no value"))?
                            .into_int_value();
                        let widened = if raw.get_type().get_bit_width() < 64 {
                            llvm(self.builder.build_int_s_extend(
                                raw,
                                self.context.i64_type(),
                                "to_string.int",
                            ))?
                        } else {
                            raw
                        };
                        llvm(self.builder.build_call(
                            self.runtime.int_to_string,
                            &[widened.into()],
                            "to_string.int",
                        ))?
                    }
                    ScalarType::Bool => {
                        let raw = argument
                            .repr
                            .ok_or_else(|| anyhow!("bool to_string has no value"))?
                            .into_int_value();
                        let widened = llvm(self.builder.build_int_z_extend(
                            raw,
                            self.context.i64_type(),
                            "to_string.bool",
                        ))?;
                        llvm(self.builder.build_call(
                            self.runtime.bool_to_string,
                            &[widened.into()],
                            "to_string.bool",
                        ))?
                    }
                    ScalarType::String => {
                        let (value_ptr, value_len) = self.string_parts(*argument)?;
                        llvm(self.builder.build_call(
                            self.runtime.string_copy,
                            &[value_ptr.into(), value_len.into()],
                            "to_string.string",
                        ))?
                    }
                    other => bail!("std.convert.to_string does not support {other:?}"),
                };
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("std.convert.to_string returned no value"))?;
                Ok(Value {
                    ty: ScalarType::String,
                    repr: Some(result),
                })
            }
            "std.fs.temp_dir" => {
                let call = llvm(self.builder.build_call(
                    self.runtime.fs_temp_dir,
                    &[],
                    "fs.temp_dir",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("std.fs.temp_dir returned no value"))?;
                Ok(Value {
                    ty: ScalarType::String,
                    repr: Some(result),
                })
            }
            "std.fs.mkdtemp" | "std.fs.tmpfile" => {
                let prefix = args
                    .first()
                    .ok_or_else(|| anyhow!("{name} has no prefix"))?;
                let (prefix_ptr, prefix_len) = self.string_parts(*prefix)?;
                let runtime = if name == "std.fs.mkdtemp" {
                    self.runtime.fs_mkdtemp
                } else {
                    self.runtime.fs_tmpfile
                };
                let call = llvm(self.builder.build_call(
                    runtime,
                    &[prefix_ptr.into(), prefix_len.into()],
                    "fs.temp",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("{name} returned no value"))?;
                Ok(Value {
                    ty: ScalarType::String,
                    repr: Some(result),
                })
            }
            "std.io.print" | "std.io.println" => {
                if args.is_empty() {
                    bail!("{name} has no argument to print");
                }
                for (index, argument) in args.iter().enumerate() {
                    if index != 0 {
                        llvm(self.builder.build_call(
                            self.runtime.print_space,
                            &[],
                            "print_space",
                        ))?;
                    }
                    let newline = self.context.i64_type().const_int(
                        u64::from(index + 1 == args.len() && name == "std.io.println"),
                        false,
                    );
                    self.emit_console_argument(*argument, newline)?;
                }
                Ok(Value::void())
            }
            "std.string.len" => {
                let argument = args
                    .first()
                    .ok_or_else(|| anyhow!("std.string.len has no argument"))?;
                let (pointer, length) = self.string_parts(*argument)?;
                let call = llvm(self.builder.build_call(
                    self.runtime.str_len_codepoints,
                    &[pointer.into(), length.into()],
                    "str_len",
                ))?;
                Ok(Value {
                    ty: ScalarType::Int,
                    repr: call.try_as_basic_value().basic(),
                })
            }
            "std.string.contains" | "std.string.starts_with" | "std.string.ends_with" => {
                let (haystack, needle) = match args {
                    [haystack, needle, ..] => (haystack, needle),
                    _ => bail!("{name} expects two string arguments"),
                };
                let (haystack_ptr, haystack_len) = self.string_parts(*haystack)?;
                let (needle_ptr, needle_len) = self.string_parts(*needle)?;
                let runtime = match name {
                    "std.string.contains" => self.runtime.str_contains,
                    "std.string.starts_with" => self.runtime.str_starts_with,
                    _ => self.runtime.str_ends_with,
                };
                let call = llvm(self.builder.build_call(
                    runtime,
                    &[
                        haystack_ptr.into(),
                        haystack_len.into(),
                        needle_ptr.into(),
                        needle_len.into(),
                    ],
                    "str.predicate",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("{name} returned no value"))?
                    .into_int_value();
                let predicate = llvm(self.builder.build_int_compare(
                    IntPredicate::NE,
                    result,
                    self.context.i64_type().const_zero(),
                    "str.predicate.bool",
                ))?;
                Ok(Value {
                    ty: ScalarType::Bool,
                    repr: Some(predicate.into()),
                })
            }
            "std.string.is_empty" => {
                let argument = args
                    .first()
                    .ok_or_else(|| anyhow!("std.string.is_empty has no argument"))?;
                let (_, length) = self.string_parts(*argument)?;
                let empty = llvm(self.builder.build_int_compare(
                    IntPredicate::EQ,
                    length.into_int_value(),
                    self.context.i64_type().const_zero(),
                    "str.is_empty",
                ))?;
                Ok(Value {
                    ty: ScalarType::Bool,
                    repr: Some(empty.into()),
                })
            }
            "std.string.concat" => {
                let (left, right) = match args {
                    [left, right, ..] => (left, right),
                    _ => bail!("std.string.concat expects two string arguments"),
                };
                self.emit_string_concat(*left, *right)
            }
            "std.string.index_of" => {
                let (haystack, needle) = match args {
                    [haystack, needle, ..] => (haystack, needle),
                    _ => bail!("std.string.index_of expects two string arguments"),
                };
                let (haystack_ptr, haystack_len) = self.string_parts(*haystack)?;
                let (needle_ptr, needle_len) = self.string_parts(*needle)?;
                let call = llvm(self.builder.build_call(
                    self.runtime.str_index_of,
                    &[
                        haystack_ptr.into(),
                        haystack_len.into(),
                        needle_ptr.into(),
                        needle_len.into(),
                    ],
                    "str.index_of",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("std.string.index_of returned no value"))?;
                Ok(Value {
                    ty: ScalarType::Int,
                    repr: Some(result),
                })
            }
            "std.string.char_code" => {
                let (text, index) = match args {
                    [text, index, ..] => (text, index),
                    _ => bail!("std.string.char_code expects a string and an int"),
                };
                let (pointer, length) = self.string_parts(*text)?;
                let index = index
                    .repr
                    .ok_or_else(|| anyhow!("std.string.char_code index has no LLVM value"))?
                    .into_int_value();
                let call = llvm(self.builder.build_call(
                    self.runtime.str_char_code,
                    &[pointer.into(), length.into(), index.into()],
                    "str.char_code",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("std.string.char_code returned no value"))?;
                Ok(Value {
                    ty: ScalarType::Int,
                    repr: Some(result),
                })
            }
            "std.string.repeat" => {
                let (text, count) = match args {
                    [text, count, ..] => (text, count),
                    _ => bail!("std.string.repeat expects a string and an int"),
                };
                let (pointer, length) = self.string_parts(*text)?;
                let count = count
                    .repr
                    .ok_or_else(|| anyhow!("std.string.repeat count has no LLVM value"))?
                    .into_int_value();
                let call = llvm(self.builder.build_call(
                    self.runtime.str_repeat,
                    &[pointer.into(), length.into(), count.into()],
                    "str.repeat",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("std.string.repeat returned no pointer"))?;
                let byte_len = llvm(self.builder.build_int_mul(
                    length.into_int_value(),
                    count,
                    "str.repeat.byte_len",
                ))?;
                self.owned_string_value(result, byte_len.into())
            }
            "std.string.substring" => {
                let (text, start, end) = match args {
                    [text, start, end, ..] => (text, start, end),
                    _ => bail!("std.string.substring expects a string and two ints"),
                };
                let (pointer, length) = self.string_parts(*text)?;
                let start = start
                    .repr
                    .ok_or_else(|| anyhow!("std.string.substring start has no LLVM value"))?
                    .into_int_value();
                let end = end
                    .repr
                    .ok_or_else(|| anyhow!("std.string.substring end has no LLVM value"))?
                    .into_int_value();
                let call = llvm(self.builder.build_call(
                    self.runtime.str_substring,
                    &[pointer.into(), length.into(), start.into(), end.into()],
                    "str.substring",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("std.string.substring returned no value"))?;
                Ok(Value {
                    ty: ScalarType::String,
                    repr: Some(result),
                })
            }
            "std.string.split" => {
                let (text, separator) = match args {
                    [text, separator, ..] => (text, separator),
                    _ => bail!("std.string.split expects two string arguments"),
                };
                let (text_ptr, text_len) = self.string_parts(*text)?;
                let (separator_ptr, separator_len) = self.string_parts(*separator)?;
                let call = llvm(self.builder.build_call(
                    self.runtime.str_split,
                    &[
                        text_ptr.into(),
                        text_len.into(),
                        separator_ptr.into(),
                        separator_len.into(),
                    ],
                    "str.split",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("std.string.split returned no vector"))?;
                Ok(Value {
                    ty: ScalarType::Vec(ContainerScalar::String),
                    repr: Some(result),
                })
            }
            "std.string.chars" => {
                let text = args
                    .first()
                    .ok_or_else(|| anyhow!("std.string.chars has no argument"))?;
                let (text_ptr, text_len) = self.string_parts(*text)?;
                let empty = self.context.ptr_type(AddressSpace::default()).const_null();
                let call = llvm(self.builder.build_call(
                    self.runtime.str_split,
                    &[
                        text_ptr.into(),
                        text_len.into(),
                        empty.into(),
                        self.context.i64_type().const_zero().into(),
                    ],
                    "str.chars",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("std.string.chars returned no vector"))?;
                Ok(Value {
                    ty: ScalarType::Vec(ContainerScalar::String),
                    repr: Some(result),
                })
            }
            "std.string.replace" => {
                let (text, old, replacement) = match args {
                    [text, old, replacement, ..] => (text, old, replacement),
                    _ => bail!("std.string.replace expects three string arguments"),
                };
                let (text_ptr, text_len) = self.string_parts(*text)?;
                let (old_ptr, old_len) = self.string_parts(*old)?;
                let (replacement_ptr, replacement_len) = self.string_parts(*replacement)?;
                let call = llvm(self.builder.build_call(
                    self.runtime.str_replace,
                    &[
                        text_ptr.into(),
                        text_len.into(),
                        old_ptr.into(),
                        old_len.into(),
                        replacement_ptr.into(),
                        replacement_len.into(),
                    ],
                    "str.replace",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("std.string.replace returned no value"))?;
                Ok(Value {
                    ty: ScalarType::String,
                    repr: Some(result),
                })
            }
            "std.string.trim" => {
                let text = args
                    .first()
                    .ok_or_else(|| anyhow!("std.string.trim has no argument"))?;
                let (pointer, length) = self.string_parts(*text)?;
                let call = llvm(self.builder.build_call(
                    self.runtime.str_trim,
                    &[pointer.into(), length.into()],
                    "str.trim",
                ))?;
                let result = call
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| anyhow!("std.string.trim returned no value"))?;
                Ok(Value {
                    ty: ScalarType::String,
                    repr: Some(result),
                })
            }
            other => bail!("std builtin {other:?} reached emission without a handler"),
        }
    }

    fn emit_math_i64_unary(
        &mut self,
        function: FunctionValue<'ctx>,
        args: &[Value<'ctx>],
        name: &str,
    ) -> Result<Value<'ctx>> {
        let argument = args
            .first()
            .ok_or_else(|| anyhow!("std.math.{name} has no argument"))?
            .repr
            .ok_or_else(|| anyhow!("std.math.{name} argument has no LLVM value"))?
            .into_int_value();
        let call = llvm(
            self.builder
                .build_call(function, &[argument.into()], "math.unary"),
        )?;
        let value = call
            .try_as_basic_value()
            .basic()
            .ok_or_else(|| anyhow!("std.math.{name} returned no value"))?;
        Ok(Value {
            ty: ScalarType::Int,
            repr: Some(value),
        })
    }

    fn emit_math_i64_binary(
        &mut self,
        function: FunctionValue<'ctx>,
        args: &[Value<'ctx>],
        name: &str,
    ) -> Result<Value<'ctx>> {
        let (lhs, rhs) = match args {
            [lhs, rhs, ..] => (lhs, rhs),
            _ => bail!("std.math.{name} expects two arguments"),
        };
        let lhs = lhs
            .repr
            .ok_or_else(|| anyhow!("std.math.{name} lhs has no LLVM value"))?
            .into_int_value();
        let rhs = rhs
            .repr
            .ok_or_else(|| anyhow!("std.math.{name} rhs has no LLVM value"))?
            .into_int_value();
        let call = llvm(self.builder.build_call(
            function,
            &[lhs.into(), rhs.into()],
            "math.binary",
        ))?;
        let value = call
            .try_as_basic_value()
            .basic()
            .ok_or_else(|| anyhow!("std.math.{name} returned no value"))?;
        Ok(Value {
            ty: ScalarType::Int,
            repr: Some(value),
        })
    }

    fn emit_math_f64_unary(
        &mut self,
        function: FunctionValue<'ctx>,
        args: &[Value<'ctx>],
        name: &str,
    ) -> Result<Value<'ctx>> {
        let argument = args
            .first()
            .ok_or_else(|| anyhow!("std.math.{name} has no argument"))?
            .repr
            .ok_or_else(|| anyhow!("std.math.{name} argument has no LLVM value"))?
            .into_float_value();
        let call = llvm(
            self.builder
                .build_call(function, &[argument.into()], "math.unary"),
        )?;
        let value = call
            .try_as_basic_value()
            .basic()
            .ok_or_else(|| anyhow!("std.math.{name} returned no value"))?;
        Ok(Value {
            ty: ScalarType::Float,
            repr: Some(value),
        })
    }

    fn emit_math_f64_binary(
        &mut self,
        function: FunctionValue<'ctx>,
        args: &[Value<'ctx>],
        name: &str,
    ) -> Result<Value<'ctx>> {
        let (lhs, rhs) = match args {
            [lhs, rhs, ..] => (lhs, rhs),
            _ => bail!("std.math.{name} expects two arguments"),
        };
        let lhs = lhs
            .repr
            .ok_or_else(|| anyhow!("std.math.{name} lhs has no LLVM value"))?
            .into_float_value();
        let rhs = rhs
            .repr
            .ok_or_else(|| anyhow!("std.math.{name} rhs has no LLVM value"))?
            .into_float_value();
        let call = llvm(self.builder.build_call(
            function,
            &[lhs.into(), rhs.into()],
            "math.binary",
        ))?;
        let value = call
            .try_as_basic_value()
            .basic()
            .ok_or_else(|| anyhow!("std.math.{name} returned no value"))?;
        Ok(Value {
            ty: ScalarType::Float,
            repr: Some(value),
        })
    }

    /// 输出一个控制台参数；`newline` 只由最后一个 println 参数携带。
    fn emit_console_argument(
        &mut self,
        argument: Value<'ctx>,
        newline: IntValue<'ctx>,
    ) -> Result<()> {
        let call = match argument.ty {
            ScalarType::Int => {
                let value = argument
                    .repr
                    .ok_or_else(|| anyhow!("print Int argument has no LLVM value"))?
                    .into_int_value();
                self.builder.build_call(
                    self.runtime.print_i64,
                    &[value.into(), newline.into()],
                    "print_i64",
                )
            }
            ScalarType::Bool => {
                let value = argument
                    .repr
                    .ok_or_else(|| anyhow!("print Bool argument has no LLVM value"))?
                    .into_int_value();
                let widened = llvm(self.builder.build_int_z_extend(
                    value,
                    self.context.i64_type(),
                    "print_bool_value",
                ))?;
                self.builder.build_call(
                    self.runtime.print_bool,
                    &[widened.into(), newline.into()],
                    "print_bool",
                )
            }
            ScalarType::String => {
                let (pointer, length) = self.string_parts(argument)?;
                self.builder.build_call(
                    self.runtime.print_str,
                    &[pointer.into(), length.into(), newline.into()],
                    "print_str",
                )
            }
            other => bail!("console has no form for {other:?}"),
        };
        llvm(call)?;
        Ok(())
    }

    /// 发射 `String + String` / `std.string.concat` 的共享实现：新建带头对象，
    /// 返回 `{ ptr, len }`；结果所有权由调用方收养（R1 同构），这里不 retain。
    fn emit_string_concat(
        &mut self,
        left: Value<'ctx>,
        right: Value<'ctx>,
    ) -> Result<Value<'ctx>> {
        let (lhs_ptr, lhs_len) = self.string_parts(left)?;
        let (rhs_ptr, rhs_len) = self.string_parts(right)?;
        let call = llvm(self.builder.build_call(
            self.runtime.str_concat,
            &[
                lhs_ptr.into(),
                lhs_len.into(),
                rhs_ptr.into(),
                rhs_len.into(),
            ],
            "str.concat",
        ))?;
        let pointer = call
            .try_as_basic_value()
            .basic()
            .ok_or_else(|| anyhow!("string concat runtime returned no pointer"))?;
        let length = llvm(self.builder.build_int_add(
            lhs_len.into_int_value(),
            rhs_len.into_int_value(),
            "str.concat.byte_len",
        ))?;
        self.owned_string_value(pointer, length.into())
    }

    /// 把运行时返回的 owned 载荷指针与字节长度组成 String 值。
    /// 所有权由调用方收养（R1 同构），这里不 retain。
    fn owned_string_value(
        &self,
        pointer: BasicValueEnum<'ctx>,
        length: BasicValueEnum<'ctx>,
    ) -> Result<Value<'ctx>> {
        let repr = llvm(self.builder.build_insert_value(
            string_type(self.context).get_undef(),
            pointer,
            0,
            "str.owned.ptr",
        ))?;
        let repr = llvm(
            self.builder
                .build_insert_value(repr, length, 1, "str.owned.len"),
        )?;
        Ok(Value {
            ty: ScalarType::String,
            repr: Some(repr.as_basic_value_enum()),
        })
    }

    /// 取 String 值的 `(ptr, len)` 两个字段。
    ///
    /// ABI 见设计文档「运行时 ABI 约定（首版）」：`String` 是 `{ i8*, i64 }`，
    /// `len` 是 UTF-8 **字节数**（不是码点数），字符串不以 NUL 结尾——运行时
    /// 一律按显式长度处理，禁止 `strlen`/`strcmp` 一类以 NUL 为界的调用。
    fn string_parts(
        &self,
        value: Value<'ctx>,
    ) -> Result<(BasicValueEnum<'ctx>, BasicValueEnum<'ctx>)> {
        let repr = value
            .repr
            .ok_or_else(|| anyhow!("string value has no LLVM representation"))?
            .into_struct_value();
        Ok((
            llvm(self.builder.build_extract_value(repr, 0, "str.ptr"))?,
            llvm(self.builder.build_extract_value(repr, 1, "str.len"))?,
        ))
    }

    /// 带对象头值的**引用计数句柄**（对象头载荷指针）。
    ///
    /// 这是「按类型取句柄」的唯一实现：String 取第一个字段（UTF-8 字节首地址），
    /// 闭包值取第二个字段（envptr；非捕获闭包是 null，运行时入口对 null 空转）。
    /// 无堆资源的类型返回 `None`，调用点因此不必再各自判断类型。
    fn rc_handle(
        &self,
        value: Value<'ctx>,
    ) -> Result<Option<PointerValue<'ctx>>> {
        let field = match value.ty {
            // 容器句柄本身就是对象头载荷指针（状态块首地址），不在结构体里。
            ScalarType::Vec(_)
            | ScalarType::Dict { .. }
            | ScalarType::Tuple(_)
            | ScalarType::Struct(_) => {
                let handle = value
                    .repr
                    .ok_or_else(|| anyhow!("container-typed value has no LLVM representation"))?
                    .into_pointer_value();
                return Ok(Some(handle));
            }
            ScalarType::String => 0,
            ScalarType::Closure => 1,
            _ => return Ok(None),
        };
        let representation = value
            .repr
            .ok_or_else(|| anyhow!("{:?}-typed value has no LLVM representation", value.ty))?
            .into_struct_value();
        Ok(Some(
            llvm(
                self.builder
                    .build_extract_value(representation, field, "rc.handle"),
            )?
            .into_pointer_value(),
        ))
    }

    /// R2 拷贝即 retain：把带对象头的值写进新位置前取走一个引用。
    ///
    /// 只对带对象头的类型发调用；字面量是 immortal（运行时按计数哨兵空转），
    /// 因此拷贝点不需要区分「字面量 / owned」。
    fn retain_owned_value(
        &mut self,
        value: Value<'ctx>,
    ) -> Result<()> {
        let Some(handle) = self.rc_handle(value)? else {
            return Ok(());
        };
        llvm(
            self.builder
                .build_call(self.runtime.retain, &[handle.into()], "rc.retain"),
        )?;
        Ok(())
    }

    /// R4 释放即取走：消费一个带对象头的值持有的引用。
    fn release_owned_value(
        &mut self,
        value: Value<'ctx>,
    ) -> Result<()> {
        let Some(handle) = self.rc_handle(value)? else {
            return Ok(());
        };
        llvm(
            self.builder
                .build_call(self.runtime.release, &[handle.into()], "rc.release"),
        )?;
        Ok(())
    }

    /// 局部槽释放后的写零兜底：把槽重新写成零值（String 为 `{null, 0}`、
    /// Closure 为 `{null, null}`）。L3 释放事实（每槽一条、之后不读）与 D3 保证
    /// 之后没有可达读取；写零让「读已释放槽位」从 UAF 退化成确定性的空值。
    fn zero_local_slot(
        &mut self,
        slot: Slot<'ctx>,
    ) -> Result<()> {
        let Some(pointer) = slot.pointer else {
            bail!(
                "release point names a {:?} slot with no LLVM storage",
                slot.ty
            );
        };
        let Some(llvm_ty) = llvm_type(self.context, slot.ty) else {
            bail!("release point names a {:?} slot with no LLVM form", slot.ty);
        };
        llvm(self.builder.build_store(pointer, llvm_ty.const_zero()))?;
        Ok(())
    }

    /// 把 `MakeClosure.env` 的操作数**按值拷贝**进堆环境，返回 env 指针。
    ///
    /// 分配走运行时 `__yx_rt_env_alloc`（`malloc` 包装 + 对象头 refcount=1），
    /// 第二参数是按**同一份布局**生成的环境析构：环境计数归零时由运行时调用，
    /// 逐个 release 字符串字段（S3.4）。没有字符串字段的布局传 null，运行时
    /// 析构入口对 null 空转。释放由 R1–R4 的 retain/release 处理：
    /// `Drop(Value)` 一律 release；`Drop(Local)` 按 #614 的唯一释放事实，对带
    /// 对象头的局部槽 release + 写零；`Drop(Global)` 读槽值 → release → 写零。
    fn allocate_closure_env(
        &mut self,
        func: &str,
        env: &[Operand],
        locals: &HashMap<usize, Slot<'ctx>>,
        values: &HashMap<u32, Value<'ctx>>,
        analysis: &FunctionAnalysis,
    ) -> Result<PointerValue<'ctx>> {
        let layout = self
            .analysis
            .signatures
            .get(func)
            .and_then(|signature| signature.closure_env.clone())
            .ok_or_else(|| anyhow!("closure function {func:?} has no environment layout"))?;
        if layout.len() != env.len() {
            bail!(
                "MakeClosure {func:?} passes {} env operand(s) but the layout has {} field(s)",
                env.len(),
                layout.len()
            );
        }
        let size = self.closure_env_size(&layout)?;
        let destroy = self.ensure_env_destroyer(func, &layout)?;
        let call = llvm(
            self.builder.build_call(
                self.runtime.env_alloc,
                &[
                    self.context.i64_type().const_int(size, false).into(),
                    destroy
                        .unwrap_or_else(|| {
                            self.context.ptr_type(AddressSpace::default()).const_null()
                        })
                        .into(),
                ],
                "env.alloc",
            ),
        )?;
        let env_pointer = call
            .try_as_basic_value()
            .basic()
            .ok_or_else(|| anyhow!("closure environment allocation returned no pointer"))?
            .into_pointer_value();
        for (index, operand) in env.iter().enumerate() {
            let value = self.read(locals, values, operand, analysis)?;
            if value.ty != layout[index] {
                bail!(
                    "MakeClosure {func:?} env operand {index} is {:?} but the layout says {:?}",
                    value.ty,
                    layout[index]
                );
            }
            let pointer = self.env_field_pointer(&layout, env_pointer, index)?;
            let repr = value
                .repr
                .ok_or_else(|| anyhow!("closure env operand {index} has no LLVM value"))?;
            llvm(self.builder.build_store(pointer, repr))?;
            // 环境字段是**一份新的持有者**：字符串字段必须 retain，否则源值
            // Drop 之后环境里的 {ptr, len} 悬空。这份引用由环境析构在环境计数
            // 归零时释放（见 `ensure_env_destroyer`），与这里的 retain 配对。
            self.retain_owned_value(value)?;
        }
        Ok(env_pointer)
    }

    /// 闭包环境的环境析构（S3.4/S6.2b）：按 env 布局生成 `void(ptr)`，逐字段
    /// release 拥有堆资源的字段（String、Vec、Dict、Tuple、Struct），每个恰好
    /// 一次；`Int`/`Bool`/`Float` 字段不参与引用计数，析构不碰它们。
    ///
    /// 布局里没有拥有字段时返回 `None`——环境分配登记 null 析构，运行时入口
    /// 对 null 空转。这样「没有字段要释放」不产生一个空函数，也不改变计数。
    ///
    /// 缓存键是闭包目标：分析层保证同一目标的全部创建点逐位一致
    /// （`test_native_closure_env_layout_mismatch_is_rejected`），所以每个目标
    /// 至多发射一个析构，重复的 `MakeClosure` 站点复用同一份。析构是内部链接
    /// 的实现细节，不进入对外 ABI。
    ///
    /// 发射时机：这里在创建点的发射过程中按需生成，先把 builder 插回点存下来、
    /// 在析构函数里发射完再原位恢复——闭包环境的创建点因此不必预扫描整个模块。
    fn ensure_env_destroyer(
        &mut self,
        func: &str,
        layout: &[ScalarType],
    ) -> Result<Option<PointerValue<'ctx>>> {
        if !layout.iter().any(|field| owns_heap_object(*field)) {
            return Ok(None);
        }
        if let Some(destroyer) = self.env_destroyers.get(func) {
            return Ok(Some(*destroyer));
        }
        let pointer_type = self.context.ptr_type(AddressSpace::default());
        let destroyer = self.module.add_function(
            &format!("{}.env_destroy", mangle(func)),
            self.context
                .void_type()
                .fn_type(&[pointer_type.into()], false),
            Some(Linkage::Internal),
        );
        let block = self.context.append_basic_block(destroyer, "entry");
        let resume_at = self.builder.get_insert_block();
        self.builder.position_at_end(block);
        let environment = destroyer
            .get_first_param()
            .ok_or_else(|| anyhow!("closure env destroyer has no environment parameter"))?
            .into_pointer_value();
        for (index, field) in layout.iter().enumerate() {
            if !owns_heap_object(*field) {
                continue;
            }
            let field_pointer = self.env_field_pointer(layout, environment, index)?;
            let handle = if *field == ScalarType::String {
                // 字符串字段是 `{ i8*, i64 }`：句柄是第一个字段（字节首地址），
                // 与发射层其他取句柄的地方同一形状（`rc_handle`）。
                let handle_pointer = llvm(self.builder.build_struct_gep(
                    string_type(self.context),
                    field_pointer,
                    0,
                    "env.string.handle",
                ))?;
                llvm(
                    self.builder
                        .build_load(pointer_type, handle_pointer, "env.string"),
                )?
                .into_pointer_value()
            } else {
                // Vec/Dict/Tuple/Struct 字段是 ptr 句柄；release 会按对象头
                // 回调该对象自己的析构。
                llvm(
                    self.builder
                        .build_load(pointer_type, field_pointer, "env.handle"),
                )?
                .into_pointer_value()
            };
            llvm(
                self.builder
                    .build_call(self.runtime.release, &[handle.into()], "env.release"),
            )?;
        }
        llvm(self.builder.build_return(None))?;
        if let Some(resume_at) = resume_at {
            self.builder.position_at_end(resume_at);
        }
        let destroyer_pointer = destroyer.as_global_value().as_pointer_value();
        self.env_destroyers
            .insert(func.to_string(), destroyer_pointer);
        Ok(Some(destroyer_pointer))
    }

    /// 元组形状的析构：按形状缓存。只有 String 字段需要释放；没有 String 字段
    /// 时返回 `None`（运行时析构槽登记 NULL 并空转）。
    fn tuple_destroyer(
        &mut self,
        shape: TupleShape,
    ) -> Result<Option<PointerValue<'ctx>>> {
        if !shape
            .fields()
            .any(|field| field.scalar() == ScalarType::String)
        {
            return Ok(None);
        }
        if let Some(destroyer) = self.tuple_destroyers.get(&shape) {
            return Ok(Some(*destroyer));
        }
        let pointer_type = self.context.ptr_type(AddressSpace::default());
        let name = format!("tuple{}.destroy", self.string_serial);
        self.string_serial += 1;
        let destroyer = self.module.add_function(
            &name,
            self.context
                .void_type()
                .fn_type(&[pointer_type.into()], false),
            Some(Linkage::Internal),
        );
        let block = self.context.append_basic_block(destroyer, "entry");
        let resume_at = self.builder.get_insert_block();
        self.builder.position_at_end(block);
        let payload = destroyer
            .get_first_param()
            .ok_or_else(|| anyhow!("tuple destroyer has no payload parameter"))?
            .into_pointer_value();
        for (index, field) in shape.fields().enumerate() {
            if field.scalar() != ScalarType::String {
                continue;
            }
            let field_pointer = self.tuple_field_pointer(payload, shape, index)?;
            let handle_pointer = llvm(self.builder.build_struct_gep(
                string_type(self.context),
                field_pointer,
                0,
                "tuple.string.handle",
            ))?;
            let handle = llvm(self.builder.build_load(
                pointer_type,
                handle_pointer,
                "tuple.string",
            ))?
            .into_pointer_value();
            llvm(self.builder.build_call(
                self.runtime.release,
                &[handle.into()],
                "tuple.string.release",
            ))?;
        }
        llvm(self.builder.build_return(None))?;
        if let Some(resume_at) = resume_at {
            self.builder.position_at_end(resume_at);
        }
        let pointer = destroyer.as_global_value().as_pointer_value();
        self.tuple_destroyers.insert(shape, pointer);
        Ok(Some(pointer))
    }

    /// 一次 Struct 构造：分配 + 逐字段存值。`CreateStruct` 与泛型类型构造
    /// 调用点共用这一条路径。
    #[allow(clippy::too_many_arguments)]
    fn emit_struct_create(
        &mut self,
        dst: &Operand,
        shape_id: StructShapeId,
        fields: &[Operand],
        locals: &mut HashMap<usize, Slot<'ctx>>,
        values: &mut HashMap<u32, Value<'ctx>>,
        analysis: &FunctionAnalysis,
    ) -> Result<()> {
        let shape = self.analysis.struct_shape_table.get(shape_id);
        let struct_ty = self.struct_struct_type(shape_id)?;
        let size = self
            .target_data
            .get_store_size(&struct_ty as &dyn AnyType<'_>);
        let destroy = self
            .struct_destroyer(shape_id)?
            .map(|pointer| pointer.into())
            .unwrap_or_else(|| {
                self.context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()
            });
        let call = llvm(self.builder.build_call(
            self.runtime.struct_alloc,
            &[
                self.context.i64_type().const_int(size, false).into(),
                destroy,
            ],
            "struct.alloc",
        ))?;
        let handle = call
            .try_as_basic_value()
            .basic()
            .ok_or_else(|| anyhow!("struct allocation returned no pointer"))?
            .into_pointer_value();
        self.write(
            locals,
            values,
            dst,
            Value {
                ty: ScalarType::Struct(shape_id),
                repr: Some(handle.into()),
            },
            analysis,
        )?;
        for (position, operand) in fields.iter().enumerate() {
            let value = self.read(locals, values, operand, analysis)?;
            let expected = shape
                .field(position)
                .expect("analysis checked struct arity")
                .scalar();
            if value.ty != expected {
                bail!(
                    "Struct field {position} is {:?} but the shape says {:?}",
                    value.ty,
                    expected
                );
            }
            if owns_heap_object(value.ty) {
                self.retain_owned_value(value)?;
            }
            let field_pointer = self.struct_field_pointer(handle, shape_id, position)?;
            let representation = value
                .repr
                .ok_or_else(|| anyhow!("Struct field {position} has no LLVM value"))?;
            llvm(self.builder.build_store(field_pointer, representation))?;
        }
        Ok(())
    }
    /// Struct 载荷的 LLVM 结构体：字段顺序与驻留形状一致；嵌套 Struct 字段
    /// 的 LLVM 形态是 `ptr`，String 仍按 `{ptr, len}` 的定长布局。
    fn struct_struct_type(
        &self,
        shape_id: StructShapeId,
    ) -> Result<StructType<'ctx>> {
        let shape = self.analysis.struct_shape_table.get(shape_id);
        let fields = shape
            .fields()
            .map(|field| match field {
                StructFieldShape::Scalar(slot) => llvm_type(self.context, slot.scalar())
                    .ok_or_else(|| anyhow!("Struct field {slot:?} has no LLVM form")),
                StructFieldShape::Struct(_) => {
                    Ok(self.context.ptr_type(AddressSpace::default()).into())
                }
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(self.context.struct_type(&fields, false))
    }

    /// Struct 第 `index` 个字段的地址：按驻留形状做类型化 GEP。
    fn struct_field_pointer(
        &self,
        payload: PointerValue<'ctx>,
        shape_id: StructShapeId,
        index: usize,
    ) -> Result<PointerValue<'ctx>> {
        let struct_ty = self.struct_struct_type(shape_id)?;
        let zero = self.context.i32_type().const_zero();
        let field = self.context.i32_type().const_int(index as u64, false);
        llvm(unsafe {
            self.builder
                .build_gep(struct_ty, payload, &[zero, field], "struct.field")
        })
    }

    /// Struct 析构：String 字段 release 父对象持有的引用；嵌套 Struct 字段
    /// release 子句柄，由子句柄自己的析构继续。没有拥有字段时返回 None。
    fn struct_destroyer(
        &mut self,
        shape_id: StructShapeId,
    ) -> Result<Option<PointerValue<'ctx>>> {
        if let Some(destroyer) = self.struct_destroyers.get(&shape_id) {
            return Ok(Some(*destroyer));
        }
        let shape = self.analysis.struct_shape_table.get(shape_id);
        if !shape.fields().any(|field| owns_heap_object(field.scalar())) {
            return Ok(None);
        }
        self.string_serial += 1;
        let name = format!("yx.struct.destroy.{}", self.string_serial);
        let pointer_type = self.context.ptr_type(AddressSpace::default());
        let destroyer = self.module.add_function(
            &name,
            self.context
                .void_type()
                .fn_type(&[pointer_type.into()], false),
            Some(Linkage::Internal),
        );
        let entry = self.context.append_basic_block(destroyer, "entry");
        let resume_at = self.builder.get_insert_block();
        self.builder.position_at_end(entry);
        let payload = destroyer
            .get_first_param()
            .ok_or_else(|| anyhow!("Struct destroyer has no payload parameter"))?
            .into_pointer_value();
        for (index, field) in shape.fields().enumerate() {
            match field {
                StructFieldShape::Scalar(ContainerScalar::String) => {
                    let field_pointer = self.struct_field_pointer(payload, shape_id, index)?;
                    let loaded = llvm(self.builder.build_load(
                        string_type(self.context),
                        field_pointer,
                        "struct.destroy.string",
                    ))?;
                    let handle = llvm(self.builder.build_extract_value(
                        loaded.into_struct_value(),
                        0,
                        "struct.destroy.handle",
                    ))?
                    .into_pointer_value();
                    llvm(self.builder.build_call(
                        self.runtime.release,
                        &[handle.into()],
                        "struct.destroy.release",
                    ))?;
                }
                StructFieldShape::Struct(_) => {
                    let field_pointer = self.struct_field_pointer(payload, shape_id, index)?;
                    let handle = llvm(self.builder.build_load(
                        pointer_type,
                        field_pointer,
                        "struct.destroy.child",
                    ))?
                    .into_pointer_value();
                    llvm(self.builder.build_call(
                        self.runtime.release,
                        &[handle.into()],
                        "struct.destroy.release",
                    ))?;
                }
                _ => {}
            }
        }
        llvm(self.builder.build_return(None))?;
        if let Some(resume_at) = resume_at {
            self.builder.position_at_end(resume_at);
        }
        let pointer = destroyer.as_global_value().as_pointer_value();
        self.struct_destroyers.insert(shape_id, pointer);
        Ok(Some(pointer))
    }
    /// 元组第 `index` 个字段的地址（按形状做类型化 GEP）。
    fn tuple_field_pointer(
        &self,
        payload: PointerValue<'ctx>,
        shape: TupleShape,
        index: usize,
    ) -> Result<PointerValue<'ctx>> {
        let struct_ty = tuple_struct_type(self.context, shape)?;
        let zero = self.context.i32_type().const_zero();
        let field = self.context.i32_type().const_int(index as u64, false);
        // SAFETY: 字段索引由分析层按形状校验，GEP 的结构体类型与分配时的
        // store size 同源（同一份目标数据布局）。
        llvm(unsafe {
            self.builder
                .build_gep(struct_ty, payload, &[zero, field], "tuple.field")
        })
    }

    /// 闭包环境的字节大小：按目标数据布局取 `store size`（不手算字段偏移）。
    fn closure_env_size(
        &self,
        env: &[ScalarType],
    ) -> Result<u64> {
        let env_ty = closure_env_type(self.context, env)
            .ok_or_else(|| anyhow!("closure env layout {env:?} has no LLVM form"))?;
        Ok(self.target_data.get_store_size(&env_ty as &dyn AnyType<'_>))
    }

    /// 环境第 `index` 个字段的地址（按布局做类型化 GEP）。
    fn env_field_pointer(
        &self,
        env: &[ScalarType],
        env_pointer: PointerValue<'ctx>,
        index: usize,
    ) -> Result<PointerValue<'ctx>> {
        let env_ty = closure_env_type(self.context, env)
            .ok_or_else(|| anyhow!("closure env layout {env:?} has no LLVM form"))?;
        let position = u32::try_from(index)
            .map_err(|_| anyhow!("closure env field {index} is out of range"))?;
        llvm(
            self.builder
                .build_struct_gep(env_ty, env_pointer, position, "env.field"),
        )
    }

    /// 按布局读环境第 `index` 个字段（closures 的 `LoadUpvalue` 与闭包入口铺帧共用）。
    fn load_env_field(
        &self,
        env: &[ScalarType],
        env_pointer: PointerValue<'ctx>,
        index: usize,
    ) -> Result<Value<'ctx>> {
        let ty = *env.get(index).ok_or_else(|| {
            anyhow!(
                "closure env field {index} is outside {} field(s)",
                env.len()
            )
        })?;
        let pointer = self.env_field_pointer(env, env_pointer, index)?;
        let llvm_ty = llvm_type(self.context, ty)
            .ok_or_else(|| anyhow!("closure env field {index} of type {ty:?} has no LLVM form"))?;
        let repr = llvm(self.builder.build_load(llvm_ty, pointer, "env.load"))?;
        Ok(Value {
            ty,
            repr: Some(repr),
        })
    }

    fn emit_c_main(
        &self,
        init: FunctionValue<'ctx>,
        entry_function: Option<FunctionValue<'ctx>>,
    ) -> Result<()> {
        let main_type = self.context.i32_type().fn_type(&[], false);
        let main = self.module.add_function("main", main_type, None);
        let entry = self.context.append_basic_block(main, "entry");
        self.builder.position_at_end(entry);
        llvm(self.builder.build_call(init, &[], ""))?;
        // 模块级堆根：init 写完后登记槽位，程序退出时 atexit 统一 release。
        // 顺序按槽位排序，模块 IR 与产物确定。
        let mut roots: Vec<(usize, ScalarType)> = self
            .analysis
            .globals
            .iter()
            .filter(|(_, ty)| is_global_heap_root(**ty))
            .map(|(index, ty)| (*index, *ty))
            .collect();
        roots.sort_unstable_by_key(|(index, _)| *index);
        for (index, _) in roots {
            let pointer = self
                .globals
                .get(&index)
                .copied()
                .ok_or_else(|| anyhow!("global slot {index} has no LLVM storage"))?;
            llvm(self.builder.build_call(
                self.runtime.register_global,
                &[pointer.into()],
                "global.root",
            ))?;
        }
        if let Some(entry_function) = entry_function {
            llvm(self.builder.build_call(entry_function, &[], ""))?;
        }
        // main 返回前显式释放模块级堆根；运行时 atexit 钩子仍保留为异常退出
        // 的兜底，release 幂等（槽位已置 NULL）。
        llvm(
            self.builder
                .build_call(self.runtime.release_globals, &[], ""),
        )?;
        llvm(
            self.builder
                .build_return(Some(&self.context.i32_type().const_zero())),
        )?;
        Ok(())
    }

    fn read(
        &mut self,
        locals: &HashMap<usize, Slot<'ctx>>,
        values: &HashMap<u32, Value<'ctx>>,
        operand: &Operand,
        analysis: &FunctionAnalysis,
    ) -> Result<Value<'ctx>> {
        match operand {
            Operand::Const(ConstValue::Void) => Ok(Value::void()),
            Operand::Const(ConstValue::Bool(value)) => Ok(Value {
                ty: ScalarType::Bool,
                repr: Some(
                    self.context
                        .bool_type()
                        .const_int(u64::from(*value), false)
                        .into(),
                ),
            }),
            Operand::Const(ConstValue::Int(value)) => {
                let bits = if *value == (i64::MAX as i128) + 1 {
                    1u64 << 63
                } else {
                    i64::try_from(*value)
                        .map_err(|_| anyhow!("native AOT integer literal {value} is outside i64"))?
                        as u64
                };
                Ok(Value {
                    ty: ScalarType::Int,
                    repr: Some(self.context.i64_type().const_int(bits, true).into()),
                })
            }
            Operand::Const(ConstValue::Float(value)) => Ok(Value {
                ty: ScalarType::Float,
                repr: Some(self.context.f64_type().const_float(*value).into()),
            }),
            Operand::Const(ConstValue::String(value)) => self.string_value(value),
            Operand::Local(slot) | Operand::Arg(slot) => {
                let Some(slot) = locals.get(slot).copied() else {
                    bail!("local slot {slot} has no entry-block alloca")
                };
                // Void 没有 LLVM 形态：Void 槽位的读取按类型物化为 Void，与
                // `Const(ConstValue::Void)` 同一规则。判据由类型驱动，不看指针是否存在；
                // 非 Void 槽位缺指针走 `load_slot` 的硬失败（不变量被破坏）。
                if slot.ty == ScalarType::Void {
                    return Ok(Value::void());
                }
                self.load_slot(slot)
            }
            Operand::Value(id) => values
                .get(&id.0)
                .copied()
                .ok_or_else(|| anyhow!("ValueId({}) has no LLVM definition at read time", id.0)),
            Operand::Global(index) => {
                let ty = self
                    .analysis
                    .globals
                    .get(index)
                    .copied()
                    .ok_or_else(|| anyhow!("global slot {index} has no established type"))?;
                // 同上：Void 全局槽位没有 LLVM 形态，读取按类型物化为 Void。
                if ty == ScalarType::Void {
                    return Ok(Value::void());
                }
                let Some(pointer) = self.globals.get(index).copied() else {
                    // 非 Void 全局槽位缺指针只可能来自未声明的槽位：分析层对
                    // 「只读且未声明」的槽位报 `global slot N is not declared`，先写入
                    // 再读取的槽位在发射该写入时已按同一张表失败。这里显式失败，
                    // 不再静默物化 Void。
                    bail!(
                        "global slot {index} of type {ty:?} has no materialized LLVM pointer; \
                         a non-Void global is only materialized when the module declares it"
                    )
                };
                self.load_slot(Slot {
                    ty,
                    pointer: Some(pointer),
                })
            }
            other => bail!(
                "unsupported operand reached LLVM emission: {other:?}; locals={:?}",
                analysis.locals
            ),
        }
    }

    /// 读取非 Void 槽位。Void 槽位没有 LLVM 形态，由调用方按类型先行返回 Void；
    /// 因此缺指针意味着「非 Void 槽位没有入口块 alloca」——发射层不变量被破坏，
    /// 必须响亮失败，不静默物化 Void。
    fn load_slot(
        &self,
        slot: Slot<'ctx>,
    ) -> Result<Value<'ctx>> {
        let Some(pointer) = slot.pointer else {
            bail!(
                "slot of type {:?} has no entry-block alloca; only Void lacks an LLVM form",
                slot.ty
            )
        };
        let Some(llvm_ty) = llvm_type(self.context, slot.ty) else {
            bail!("slot of type {:?} has no LLVM form", slot.ty)
        };
        let repr = llvm(self.builder.build_load(llvm_ty, pointer, "load"))?;
        Ok(Value {
            ty: slot.ty,
            repr: Some(repr),
        })
    }

    fn write(
        &mut self,
        locals: &mut HashMap<usize, Slot<'ctx>>,
        values: &mut HashMap<u32, Value<'ctx>>,
        operand: &Operand,
        value: Value<'ctx>,
        analysis: &FunctionAnalysis,
    ) -> Result<()> {
        match operand {
            Operand::Value(id) => {
                // 生产端未定义值的物化（`ssa::materialize_undef` 的 `Load Void`）：
                // 显式未知类型的值只允许由 Void 源定义，发射层原样记录 Void。
                if value.ty == ScalarType::Void && analysis.is_explicit_unknown_value(*id)? {
                    values.insert(id.0, value);
                    return Ok(());
                }
                let expected = analysis.value_type(*id)?;
                if expected != value.ty {
                    bail!(
                        "ValueId({}) LLVM type {:?} disagrees with analysis {expected:?}",
                        id.0,
                        value.ty
                    )
                }
                values.insert(id.0, value);
                Ok(())
            }
            Operand::Global(index) => {
                if value.ty == ScalarType::Void {
                    return Ok(());
                }
                let pointer = self.globals[index];
                // 模块级容器/Struct 全局是程序生命周期的根：先 release 被覆盖的
                // 旧根，再写入新句柄。新值的引用由调用方决定（module init 转移、
                // 函数内全局赋值拷贝并在 Store 处 retain）。String 全局是借用
                // 视图，不参与这条路径。
                if is_global_heap_root(value.ty) {
                    let pointer_type = self.context.ptr_type(AddressSpace::default());
                    let old = llvm(self.builder.build_load(pointer_type, pointer, "global.old"))?
                        .into_pointer_value();
                    llvm(self.builder.build_call(
                        self.runtime.release,
                        &[old.into()],
                        "global.release",
                    ))?;
                }
                llvm(self.builder.build_store(pointer, value.repr.unwrap()))?;
                Ok(())
            }
            _ => self.write_local(locals, operand, value, analysis),
        }
    }

    /// 重赋值时是否要释放该局部槽的旧引用（S3.6）：槽属于 L3 的释放事实
    /// （`Drop(Local)`）或 AOT 的隐式出口释放，并且值带对象头。
    fn local_slot_owns_release(
        analysis: &FunctionAnalysis,
        slot: usize,
        ty: ScalarType,
    ) -> bool {
        owns_heap_object(ty)
            && (analysis.local_releases.contains(&slot)
                || analysis.implicit_local_releases.contains(&slot))
    }

    fn write_local(
        &mut self,
        locals: &mut HashMap<usize, Slot<'ctx>>,
        operand: &Operand,
        value: Value<'ctx>,
        analysis: &FunctionAnalysis,
    ) -> Result<()> {
        let Operand::Local(index) = operand else {
            bail!("unsupported destination reached LLVM emission: {operand:?}")
        };
        let Some(mut slot) = locals.get(index).copied() else {
            bail!("local slot {index} has no entry-block alloca; analysis lacks its type")
        };
        if analysis.temp_locals.contains(index) {
            // 无类型临时槽：按写入类型换一份存储（Void 没有 LLVM 形态，存 None）。
            // 该槽只出现在模块 init 的直线段，alloca 落在当前块不影响支配关系。
            if slot.ty != value.ty {
                let pointer = match llvm_type(self.context, value.ty) {
                    Some(llvm_ty) => Some(llvm(
                        self.builder
                            .build_alloca(llvm_ty, &format!("slot.{index}.{:?}", value.ty)),
                    )?),
                    None => None,
                };
                slot = Slot {
                    ty: value.ty,
                    pointer,
                };
                locals.insert(*index, slot);
            }
            if let (Some(pointer), Some(repr)) = (slot.pointer, value.repr) {
                llvm(self.builder.build_store(pointer, repr))?;
            }
            return Ok(());
        }
        // S3.6：重赋值拥有堆资源的局部槽时，先保留新值（调用方已按 R2
        // retain 或 R1/R3 收养），再释放槽里上一份引用，最后写入新值。
        // 入口块零初始化保证首次写入的旧值是 null，release 空转。
        if Self::local_slot_owns_release(analysis, *index, slot.ty) {
            let previous = self.load_slot(slot)?;
            self.release_owned_value(previous)?;
        }
        if let (Some(pointer), Some(repr)) = (slot.pointer, value.repr) {
            llvm(self.builder.build_store(pointer, repr))?;
        }
        let expected = analysis.locals.get(index).copied();
        if expected != Some(value.ty) {
            bail!(
                "LLVM slot {index} type {:?} disagrees with analysis {expected:?}",
                value.ty
            )
        }
        Ok(())
    }

    /// 在前驱块发射完终结指令后，把这条边登记到后继块的 Phi incoming。
    ///
    /// `from` 是该 IR 块的**发射出口**：受检移位的守卫把块切成多段后，真实
    /// 分支指令在出口块而不在块首，Phi incoming 必须登记出口块。
    ///
    /// `incoming` 的键是 IR 块 label，源值在前驱出口已全部可用。显式未知的
    /// incoming（生产端 `Load Void` 物化）没有具体类型证据；分析层只放行没有
    /// 使用点的合并值（live 合并值带位置拒绝），所以这里按 Phi 的 dst 类型物化
    /// 为 `undef`，不猜类型。
    ///
    /// 命中分析层 `phi_transfers` 事实的 `String` incoming 跳过 R2 的边 retain：
    /// 该值在函数内唯一的使用点就是这条边，它持有的那一份引用直接转移给 Phi。
    #[allow(clippy::too_many_arguments)]
    fn emit_phi_incoming(
        &mut self,
        from_ordinal: usize,
        from: LlvmBlock<'ctx>,
        blocks: &[BasicBlock],
        label_to_ordinal: &HashMap<usize, usize>,
        block_phis: &[Vec<PhiSlot<'ctx>>],
        locals: &HashMap<usize, Slot<'ctx>>,
        values: &HashMap<u32, Value<'ctx>>,
        analysis: &FunctionAnalysis,
    ) -> Result<()> {
        let predecessor_label = blocks[from_ordinal].label;
        // 调用点已经发射完本块的终结指令；Phi incoming 的 retain 是前驱出口的
        // 最后一次拷贝，必须排在终结指令**之前**——块内出现「终结指令之后的
        // 指令」是无效 IR（LLVM verifier 会拒绝整个模块）。这里一次性把插入点
        // 移到终结指令之前：边物化发射的每条指令（当前只有 retain）都落在它前面，
        // 不依赖调用点先发终结指令这一实现顺序。
        let terminator = from.get_terminator().ok_or_else(|| {
            anyhow!(
                "basic block {} reached Phi edge materialization without a terminator; \
                 an edge retain emitted after the terminator would be invalid IR",
                predecessor_label
            )
        })?;
        self.builder.position_before(&terminator);
        for successor_label in &blocks[from_ordinal].successors {
            let Some(&to_ordinal) = label_to_ordinal.get(successor_label) else {
                bail!("phi edge target block label {successor_label} does not exist")
            };
            for phi_slot in &block_phis[to_ordinal] {
                let Instruction::Phi { incoming, .. } =
                    &blocks[to_ordinal].instructions[phi_slot.instruction_index]
                else {
                    bail!(
                        "phi bookkeeping disagrees with block {} instruction {}",
                        blocks[to_ordinal].label,
                        phi_slot.instruction_index
                    )
                };
                let Some((_, operand)) = incoming
                    .iter()
                    .find(|(label, _)| *label == predecessor_label)
                else {
                    bail!(
                        "Phi ValueId({}) in block {} has no incoming for predecessor {predecessor_label}",
                        phi_slot.id,
                        blocks[to_ordinal].label
                    )
                };
                let value = self.read(locals, values, operand, analysis)?;
                // S3.5：命中「Phi 单用 incoming」事实的 String 值把唯一一份引用
                // 转移给 Phi——跳过 R2 的边 retain。该值在函数内没有别的使用点
                // （分析层按全函数 use 计数判定），转移后不会再有释放点。
                let transferred =
                    matches!(operand, Operand::Value(id) if analysis.phi_transfers.contains(id));
                let mut retain_incoming = false;
                let repr = match value.repr {
                    Some(repr) if value.ty == phi_slot.ty => {
                        // R2：Phi incoming 是前驱出口的一次拷贝，带对象头的值
                        // 在边上取走一个引用；命中单用转移事实的边例外（见上）。
                        // 显式未知 incoming 按 dst 类型物化的 undef 不参与计数——
                        // 它没有真实的持有者。
                        retain_incoming = owns_heap_object(phi_slot.ty) && !transferred;
                        repr
                    }
                    Some(_) => bail!(
                        "Phi ValueId({}) is {:?} but its incoming value from predecessor {predecessor_label} is {:?}",
                        phi_slot.id,
                        phi_slot.ty,
                        value.ty
                    ),
                    None => self.undef_value(phi_slot.ty).ok_or_else(|| {
                        anyhow!(
                            "Phi ValueId({}) has no LLVM type for undef materialization",
                            phi_slot.id
                        )
                    })?,
                };
                if retain_incoming {
                    // 插入点已在块首移到终结指令之前（见函数头注释）。
                    self.retain_owned_value(Value {
                        ty: phi_slot.ty,
                        repr: Some(repr),
                    })?;
                }
                phi_slot
                    .phi
                    .add_incoming(&[(&repr as &dyn BasicValue<'ctx>, from)]);
            }
        }
        Ok(())
    }

    /// 按标量类型取 `undef`：用于没有类型证据的显式未知 incoming（仅死合流；
    /// live 合并值由分析层拒绝，不会走到这里）。
    fn undef_value(
        &self,
        ty: ScalarType,
    ) -> Option<BasicValueEnum<'ctx>> {
        match ty {
            ScalarType::Void => None,
            ScalarType::Int => Some(self.context.i64_type().get_undef().into()),
            ScalarType::Bool => Some(self.context.bool_type().get_undef().into()),
            ScalarType::Float => Some(self.context.f64_type().get_undef().into()),
            ScalarType::String => Some(string_type(self.context).get_undef().into()),
            ScalarType::Vec(_)
            | ScalarType::Dict { .. }
            | ScalarType::Tuple(_)
            | ScalarType::Struct(_) => Some(
                self.context
                    .ptr_type(AddressSpace::default())
                    .get_undef()
                    .into(),
            ),
            ScalarType::Closure => Some(closure_type(self.context).get_undef().into()),
        }
    }

    fn location_args(
        &mut self,
        span: Span,
    ) -> Result<Vec<BasicMetadataValueEnum<'ctx>>> {
        let file = self.global_string(&self.current_source.clone())?;
        Ok(vec![
            file.into(),
            self.context
                .i64_type()
                .const_int(self.current_source.len() as u64, false)
                .into(),
            self.context
                .i64_type()
                .const_int(span.start.line as u64, false)
                .into(),
            self.context
                .i64_type()
                .const_int(span.start.column as u64, false)
                .into(),
        ])
    }

    fn string_value(
        &mut self,
        value: &str,
    ) -> Result<Value<'ctx>> {
        let pointer = self.global_string(value)?;
        let repr = self.context.const_struct(
            &[
                pointer.into(),
                self.context
                    .i64_type()
                    .const_int(value.len() as u64, false)
                    .into(),
            ],
            false,
        );
        Ok(Value {
            ty: ScalarType::String,
            repr: Some(repr.into()),
        })
    }

    /// 字面量对象头的种类标签（诊断用；immortal 判定只看计数哨兵）。
    const LITERAL_KIND: u64 = 3;
    /// 字面量的引用计数哨兵：运行时 retain/release 见到它就在**任何写之前**返回。
    const LITERAL_REFCOUNT: u64 = u64::MAX;

    /// 物化字符串常量为**带对象头的只读全局**，返回**载荷指针**（字节首地址）。
    ///
    /// 布局与运行时一致：`{ [4 x i64] 头, [N x i8] 载荷 }`，头在载荷之前 32 字节，
    /// 所以对象头始终是 `ptr - 32` 的那块。头里的计数是 immortal 哨兵、种类是
    /// literal——字面量永不释放，运行时对它们空转，绝不写只读段。
    ///
    /// 载荷**不追加 NUL 终止符**、读取一律按显式长度：C 字符串通道会在第一个内嵌
    /// NUL 处截断，导致 `len` 与落盘字节不一致（`"a\0b"` 只剩 `a`），因此这里按
    /// `&[u8]` 直接建常量数组。
    ///
    /// 同一 helper 也服务**诊断位置**（`location_args` 的源文件名），因此返回载荷
    /// 指针而不是 `GlobalValue`：两处必须拿到同一个「跳过 32 字节头」的地址。
    fn global_string(
        &mut self,
        value: &str,
    ) -> Result<PointerValue<'ctx>> {
        self.string_serial += 1;
        let i64_type = self.context.i64_type();
        let header_type = i64_type.array_type(4);
        let header = i64_type.const_array(&[
            i64_type.const_int(Self::LITERAL_REFCOUNT, false),
            i64_type.const_int(Self::LITERAL_KIND, false),
            i64_type.const_int(value.len() as u64, false),
            i64_type.const_int(0, false),
        ]);
        let bytes = self.context.const_string(value.as_bytes(), false);
        let global_type = self
            .context
            .struct_type(&[header_type.into(), bytes.get_type().into()], false);
        let initializer = global_type.const_named_struct(&[header.into(), bytes.into()]);
        let global = self.module.add_global(
            global_type,
            Some(AddressSpace::default()),
            &format!("yx.string.{}", self.string_serial),
        );
        global.set_initializer(&initializer);
        global.set_constant(true);
        // 头占 4 x i64 = 32 字节；显式 16 对齐让载荷与 malloc 出来的对象同对齐。
        global.set_alignment(16);
        // 载荷指针 = 常量 GEP 到结构体第 1 个字段（0 号是头）。
        let payload = unsafe {
            global.as_pointer_value().const_in_bounds_gep(
                global_type,
                &[
                    self.context.i32_type().const_zero(),
                    self.context.i32_type().const_int(1, false),
                ],
            )
        };
        Ok(payload)
    }
}

/// 标量到 LLVM 形态的映射。Void 是唯一没有值表示的标量——发射层「槽位缺指针只可能
/// 是 Void」的不可达证明依赖这条性质，判据为 tests/codegen.rs 的
/// test_only_void_scalar_has_no_llvm_form。
pub(super) fn llvm_type(
    context: &inkwell::context::Context,
    ty: ScalarType,
) -> Option<BasicTypeEnum<'_>> {
    match ty {
        ScalarType::Void => None,
        ScalarType::Int => Some(context.i64_type().into()),
        ScalarType::Bool => Some(context.bool_type().into()),
        ScalarType::Float => Some(context.f64_type().into()),
        ScalarType::String => Some(string_type(context).into()),
        // 容器值是状态块的指针句柄（S4.1 Vec：data/len/cap/elem_size；S4.2
        // Dict：data/len/cap/key_kind/value_kind）：LLVM 形态与 ABI 都是一根
        // `ptr`，元素/条目布局只在分配与运行时入口里按类型逐次取用。
        ScalarType::Vec(_)
        | ScalarType::Dict { .. }
        | ScalarType::Tuple(_)
        | ScalarType::Struct(_) => Some(context.ptr_type(AddressSpace::default()).into()),
        ScalarType::Closure => Some(closure_type(context).into()),
    }
}

/// 函数值（非捕获闭包）的 LLVM 形态：`{ fnptr, envptr }`；非捕获时 `envptr` 为 null。
/// 与 VM 的闭包值一致：调用点取两个字段做间接调用，隐藏 env 参数在闭包函数 ABI
/// 的第一位（非捕获函数体忽略它）。
/// 元组载荷的 LLVM 结构体：字段顺序与 `TupleShape` 一致，字段类型由标量映射
/// 逐位取得。分配大小走目标数据布局的 store size，不手算偏移。
fn tuple_struct_type<'ctx>(
    context: &'ctx inkwell::context::Context,
    shape: TupleShape,
) -> Result<StructType<'ctx>> {
    let fields = shape
        .fields()
        .map(|field| {
            llvm_type(context, field.scalar())
                .ok_or_else(|| anyhow!("tuple field {:?} has no LLVM form", field.scalar()))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(context.struct_type(&fields, false))
}

fn closure_type(context: &inkwell::context::Context) -> StructType<'_> {
    context.struct_type(
        &[
            context.ptr_type(AddressSpace::default()).into(),
            context.ptr_type(AddressSpace::default()).into(),
        ],
        false,
    )
}

/// 闭包环境的堆布局：逐位按 env 标量类型物化的字面结构体。
///
/// 创建点按它写、闭包体按它读（`LoadUpvalue` 与入口铺帧），两侧用的是
/// `MakeClosure.env` 给出的**同一份**布局；字段里有 Void/Closure 时返回 `None`
/// （分析层的 env 边界只开到 Int/Bool/Float/String，这里是兜底不变量）。
fn closure_env_type<'ctx>(
    context: &'ctx inkwell::context::Context,
    env: &[ScalarType],
) -> Option<StructType<'ctx>> {
    let fields = env
        .iter()
        .map(|ty| llvm_type(context, *ty))
        .collect::<Option<Vec<_>>>()?;
    Some(context.struct_type(&fields, false))
}

fn string_type(context: &inkwell::context::Context) -> StructType<'_> {
    context.struct_type(
        &[
            context.ptr_type(AddressSpace::default()).into(),
            context.i64_type().into(),
        ],
        false,
    )
}

/// Dict 键/值槽位的 LLVM **存储**形态（S4.2）：运行时条目区按这个宽度布局。
///
/// `Int`/`Bool` 是 `i64`、`Float` 是 `f64`、`String` 是 `{ i8*, i64 }`（16 字节）。
/// `Bool` 落栈前零扩展成 `i64`（LLVM `i1` 的内存形态不可移植）：条目槽宽恒为
/// 8 的倍数，条目区因此保持 8 字节对齐。条目步长与对齐由运行时的槽宽表给出，
/// 发射层不另算一份。
fn dict_slot_llvm_type<'ctx>(
    context: &'ctx inkwell::context::Context,
    scalar: ContainerScalar,
) -> Result<BasicTypeEnum<'ctx>> {
    match scalar {
        ContainerScalar::Int | ContainerScalar::Bool => Ok(context.i64_type().into()),
        ContainerScalar::Float => Ok(context.f64_type().into()),
        ContainerScalar::String => Ok(string_type(context).into()),
    }
}

fn function_type<'ctx>(
    context: &'ctx inkwell::context::Context,
    signature: &OwnedSignature,
) -> inkwell::types::FunctionType<'ctx> {
    let mut params = signature
        .params
        .iter()
        .filter_map(|ty| llvm_type(context, *ty))
        .map(BasicMetadataTypeEnum::from)
        .collect::<Vec<_>>();
    if signature.closure_env.is_some() {
        // 闭包函数 ABI：第一位是隐藏的 env 指针（非捕获闭包传 null）。
        params.insert(0, context.ptr_type(AddressSpace::default()).into());
    }
    llvm_type(context, signature.return_type).map_or_else(
        || context.void_type().fn_type(&params, false),
        |ty| ty.fn_type(&params, false),
    )
}

fn declare_runtime<'ctx>(
    context: &'ctx inkwell::context::Context,
    module: &Module<'ctx>,
) -> Result<RuntimeFunctions<'ctx>> {
    let i64_ty = context.i64_type();
    let ptr_ty = context.ptr_type(AddressSpace::default());
    let location = [ptr_ty.into(), i64_ty.into(), i64_ty.into(), i64_ty.into()];
    let binary = [
        i64_ty.into(),
        i64_ty.into(),
        location[0],
        location[1],
        location[2],
        location[3],
    ];
    let unary = [
        i64_ty.into(),
        location[0],
        location[1],
        location[2],
        location[3],
    ];
    let assert = module.add_function(
        "__yx_rt_assert",
        context.void_type().fn_type(
            &[
                i64_ty.into(),
                location[0],
                location[1],
                location[2],
                location[3],
                ptr_ty.into(),
                i64_ty.into(),
            ],
            false,
        ),
        None,
    );
    // 受检移位的失败入口：只带位置参数，运行期 noreturn。
    let shift_overflow = module.add_function(
        "__yx_rt_shift_overflow",
        context
            .void_type()
            .fn_type(&[location[0], location[1], location[2], location[3]], false),
        None,
    );
    // 控制台输出（批次 4.6）：Int/Bool/String 三种显示口径 + 换行开关。
    let print_i64 = module.add_function(
        "__yx_rt_print_i64",
        context
            .void_type()
            .fn_type(&[i64_ty.into(), i64_ty.into()], false),
        None,
    );
    let print_bool = module.add_function(
        "__yx_rt_print_bool",
        context
            .void_type()
            .fn_type(&[i64_ty.into(), i64_ty.into()], false),
        None,
    );
    let print_str = module.add_function(
        "__yx_rt_print_str",
        context
            .void_type()
            .fn_type(&[ptr_ty.into(), i64_ty.into(), i64_ty.into()], false),
        None,
    );
    let print_space = module.add_function(
        "__yx_rt_print_space",
        context.void_type().fn_type(&[], false),
        None,
    );
    let read_line = declare_string_returning(context, module, "__yx_rt_read_line", &[])?;
    let fs_read_file = declare_string_returning(
        context,
        module,
        "__yx_rt_fs_read_file",
        &[ptr_ty.into(), i64_ty.into()],
    )?;
    let fs_write_file = module.add_function(
        "__yx_rt_fs_write_file",
        i64_ty.fn_type(
            &[
                ptr_ty.into(),
                i64_ty.into(),
                ptr_ty.into(),
                i64_ty.into(),
                i64_ty.into(),
            ],
            false,
        ),
        None,
    );
    let fs_stat = module.add_function(
        "__yx_rt_fs_stat",
        i64_ty.fn_type(&[ptr_ty.into(), i64_ty.into(), i64_ty.into()], false),
        None,
    );
    let fs_path_join = declare_string_returning(
        context,
        module,
        "__yx_rt_fs_path_join",
        &[ptr_ty.into(), i64_ty.into(), ptr_ty.into(), i64_ty.into()],
    )?;
    let fs_path_basename = declare_string_returning(
        context,
        module,
        "__yx_rt_fs_path_basename",
        &[ptr_ty.into(), i64_ty.into()],
    )?;
    let fs_path_dirname = declare_string_returning(
        context,
        module,
        "__yx_rt_fs_path_dirname",
        &[ptr_ty.into(), i64_ty.into()],
    )?;
    let fs_path_extension = declare_string_returning(
        context,
        module,
        "__yx_rt_fs_path_extension",
        &[ptr_ty.into(), i64_ty.into()],
    )?;
    let fs_mkdir = module.add_function(
        "__yx_rt_fs_mkdir",
        i64_ty.fn_type(&[ptr_ty.into(), i64_ty.into(), i64_ty.into()], false),
        None,
    );
    let fs_rmdir = module.add_function(
        "__yx_rt_fs_rmdir",
        i64_ty.fn_type(&[ptr_ty.into(), i64_ty.into()], false),
        None,
    );
    let fs_remove = module.add_function(
        "__yx_rt_fs_remove",
        i64_ty.fn_type(&[ptr_ty.into(), i64_ty.into()], false),
        None,
    );
    let fs_copy = module.add_function(
        "__yx_rt_fs_copy",
        i64_ty.fn_type(
            &[ptr_ty.into(), i64_ty.into(), ptr_ty.into(), i64_ty.into()],
            false,
        ),
        None,
    );
    let fs_rename = module.add_function(
        "__yx_rt_fs_rename",
        i64_ty.fn_type(
            &[ptr_ty.into(), i64_ty.into(), ptr_ty.into(), i64_ty.into()],
            false,
        ),
        None,
    );
    let fs_read_dir = module.add_function(
        "__yx_rt_fs_read_dir",
        ptr_ty.fn_type(&[ptr_ty.into(), i64_ty.into()], false),
        None,
    );
    let fs_walk = module.add_function(
        "__yx_rt_fs_walk",
        ptr_ty.fn_type(&[ptr_ty.into(), i64_ty.into()], false),
        None,
    );
    let int_to_string =
        declare_string_returning(context, module, "__yx_rt_int_to_string", &[i64_ty.into()])?;
    let bool_to_string =
        declare_string_returning(context, module, "__yx_rt_bool_to_string", &[i64_ty.into()])?;
    let string_copy = declare_string_returning(
        context,
        module,
        "__yx_rt_string_copy",
        &[ptr_ty.into(), i64_ty.into()],
    )?;
    let fs_temp_dir = declare_string_returning(context, module, "__yx_rt_fs_temp_dir", &[])?;
    let fs_mkdtemp = declare_string_returning(
        context,
        module,
        "__yx_rt_fs_mkdtemp",
        &[ptr_ty.into(), i64_ty.into()],
    )?;
    let fs_tmpfile = declare_string_returning(
        context,
        module,
        "__yx_rt_fs_tmpfile",
        &[ptr_ty.into(), i64_ty.into()],
    )?;
    let f64_ty = context.f64_type();
    let math_abs = module.add_function(
        "__yx_rt_math_abs_i64",
        i64_ty.fn_type(&[i64_ty.into()], false),
        None,
    );
    let math_max = module.add_function(
        "__yx_rt_math_max_i64",
        i64_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
        None,
    );
    let math_min = module.add_function(
        "__yx_rt_math_min_i64",
        i64_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
        None,
    );
    let math_clamp = module.add_function(
        "__yx_rt_math_clamp_i64",
        i64_ty.fn_type(
            &[
                i64_ty.into(),
                i64_ty.into(),
                i64_ty.into(),
                ptr_ty.into(),
                i64_ty.into(),
                i64_ty.into(),
                i64_ty.into(),
            ],
            false,
        ),
        None,
    );
    let math_fabs = module.add_function(
        "__yx_rt_math_fabs",
        f64_ty.fn_type(&[f64_ty.into()], false),
        None,
    );
    let math_fmax = module.add_function(
        "__yx_rt_math_fmax",
        f64_ty.fn_type(&[f64_ty.into(), f64_ty.into()], false),
        None,
    );
    let math_fmin = module.add_function(
        "__yx_rt_math_fmin",
        f64_ty.fn_type(&[f64_ty.into(), f64_ty.into()], false),
        None,
    );
    let math_sqrt = module.add_function(
        "__yx_rt_math_sqrt",
        f64_ty.fn_type(&[f64_ty.into()], false),
        None,
    );
    let math_floor = module.add_function(
        "__yx_rt_math_floor",
        f64_ty.fn_type(&[f64_ty.into()], false),
        None,
    );
    let math_ceil = module.add_function(
        "__yx_rt_math_ceil",
        f64_ty.fn_type(&[f64_ty.into()], false),
        None,
    );
    let math_round = module.add_function(
        "__yx_rt_math_round",
        f64_ty.fn_type(&[f64_ty.into()], false),
        None,
    );
    let math_pow = module.add_function(
        "__yx_rt_math_pow",
        f64_ty.fn_type(&[f64_ty.into(), f64_ty.into()], false),
        None,
    );
    let math_sin = module.add_function(
        "__yx_rt_math_sin",
        f64_ty.fn_type(&[f64_ty.into()], false),
        None,
    );
    let math_cos = module.add_function(
        "__yx_rt_math_cos",
        f64_ty.fn_type(&[f64_ty.into()], false),
        None,
    );
    let math_tan = module.add_function(
        "__yx_rt_math_tan",
        f64_ty.fn_type(&[f64_ty.into()], false),
        None,
    );

    // 码点数：`std.string.len` 的口径（不是 UTF-8 字节数）。
    let str_len_codepoints = module.add_function(
        "__yx_rt_str_len_codepoints",
        i64_ty.fn_type(&[ptr_ty.into(), i64_ty.into()], false),
        None,
    );
    // 堆闭包环境：`ptr(i64 bytes, void (*destroy)(void*))` 的带头分配入口
    // （失败即退出，不返回 null）。第二参数是环境析构，无字符串字段时为 null。
    let env_alloc = module.add_function(
        "__yx_rt_env_alloc",
        ptr_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
        None,
    );
    // 对象头引用计数入口：`void(ptr)`，null 空转（非捕获闭包）。
    let retain = module.add_function(
        "__yx_rt_retain",
        context.void_type().fn_type(&[ptr_ty.into()], false),
        None,
    );
    let release = module.add_function(
        "__yx_rt_release",
        context.void_type().fn_type(&[ptr_ty.into()], false),
        None,
    );
    let register_global = module.add_function(
        "__yx_rt_register_global",
        context.void_type().fn_type(&[ptr_ty.into()], false),
        None,
    );
    let release_globals = module.add_function(
        "__yx_rt_release_global_roots",
        context.void_type().fn_type(&[], false),
        None,
    );
    // 浮点 floor 取模：`f64(f64, f64)`，与 VM 的 `floor_mod_f64` 同一实现语义。
    let floor_mod_f64 = module.add_function(
        "__yx_rt_floor_mod_f64",
        f64_ty.fn_type(&[f64_ty.into(), f64_ty.into()], false),
        None,
    );
    // 字符串比较：两个 `{ptr, len}` 按值展开成四个标量参数，返回 i64。
    let string_compare = [ptr_ty.into(), i64_ty.into(), ptr_ty.into(), i64_ty.into()];
    let str_eq = module.add_function(
        "__yx_rt_str_eq",
        i64_ty.fn_type(&string_compare, false),
        None,
    );
    let str_cmp = module.add_function(
        "__yx_rt_str_cmp",
        i64_ty.fn_type(&string_compare, false),
        None,
    );
    let str_contains = module.add_function(
        "__yx_rt_str_contains",
        i64_ty.fn_type(&string_compare, false),
        None,
    );
    let str_starts_with = module.add_function(
        "__yx_rt_str_starts_with",
        i64_ty.fn_type(&string_compare, false),
        None,
    );
    let str_ends_with = module.add_function(
        "__yx_rt_str_ends_with",
        i64_ty.fn_type(&string_compare, false),
        None,
    );
    // Vec 内容判等（S4.4）：两个状态块指针 + 元素种类标签，返回 1/0。
    let vec_eq = module.add_function(
        "__yx_rt_vec_eq",
        i64_ty.fn_type(&[ptr_ty.into(), ptr_ty.into(), i64_ty.into()], false),
        None,
    );
    // 容器（S4.1）：`ptr(elem_size, len, destroy)` 的带头分配入口（失败即退出）。
    let vec_alloc = module.add_function(
        "__yx_rt_vec_alloc",
        ptr_ty.fn_type(&[i64_ty.into(), i64_ty.into(), ptr_ty.into()], false),
        None,
    );
    // 元素数据指针：扩容会搬动数据区，每次索引重新取（单点实现）。
    let vec_data = module.add_function(
        "__yx_rt_vec_data",
        ptr_ty.fn_type(&[ptr_ty.into()], false),
        None,
    );
    // 元素数：状态块的 len（null 句柄返回 0）。
    let vec_len = module.add_function(
        "__yx_rt_vec_len",
        i64_ty.fn_type(&[ptr_ty.into()], false),
        None,
    );
    // 读/写路径检查：读 `0 <= index < len`，写 `0 <= index <= len`（== len 追加，
    // 扩容并 len += 1），越界 E6003 + 源码位置。
    let vec_read_check = module.add_function(
        "__yx_rt_vec_read_check",
        context.void_type().fn_type(
            &[
                ptr_ty.into(),
                i64_ty.into(),
                location[0],
                location[1],
                location[2],
                location[3],
            ],
            false,
        ),
        None,
    );
    let vec_write_check = module.add_function(
        "__yx_rt_vec_write_check",
        context.void_type().fn_type(
            &[
                ptr_ty.into(),
                i64_ty.into(),
                location[0],
                location[1],
                location[2],
                location[3],
            ],
            false,
        ),
        None,
    );
    // 容器析构：标量 free 数据区，`Vec(String)` 逐元素 release 后 free；
    // 作为函数指针登记进对象头。
    let vec_destroy = module.add_function(
        "__yx_rt_vec_destroy",
        context.void_type().fn_type(&[ptr_ty.into()], false),
        None,
    );
    let vec_string_destroy = module.add_function(
        "__yx_rt_vec_string_destroy",
        context.void_type().fn_type(&[ptr_ty.into()], false),
        None,
    );
    // 字典（S4.2）：分配 `ptr(i64 key_kind, i64 value_kind)`；查找/插入按指针
    // 收键/值（发射层在入口块预分配 spill 槽），查找失败写 E6008 + 位置。
    let dict_alloc = module.add_function(
        "__yx_rt_dict_alloc",
        ptr_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
        None,
    );
    let dict_get = module.add_function(
        "__yx_rt_dict_get",
        ptr_ty.fn_type(
            &[
                ptr_ty.into(),
                i64_ty.into(),
                ptr_ty.into(),
                location[0],
                location[1],
                location[2],
                location[3],
            ],
            false,
        ),
        None,
    );
    let dict_insert = module.add_function(
        "__yx_rt_dict_insert",
        context
            .void_type()
            .fn_type(&[ptr_ty.into(), ptr_ty.into(), ptr_ty.into()], false),
        None,
    );
    let dict_contains = module.add_function(
        "__yx_rt_dict_contains",
        i64_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
        None,
    );
    let dict_len = module.add_function(
        "__yx_rt_dict_len",
        i64_ty.fn_type(&[ptr_ty.into()], false),
        None,
    );
    // 元组（S4.3）：`ptr(size, destroy)` 的带头分配入口；字段区零初始化。
    let tuple_alloc = module.add_function(
        "__yx_rt_tuple_alloc",
        ptr_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
        None,
    );
    // Struct 分配（S4.5 / S4.6）：`ptr(size, destroy)`，与元组同形；String
    // 字段的析构由发射层按形状生成。
    let struct_alloc = module.add_function(
        "__yx_rt_struct_alloc",
        ptr_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
        None,
    );
    // owned 字符串拼接（S3.2）：两个 `{ptr, len}` 按值展开，返回新载荷指针。
    let str_concat = module.add_function(
        "__yx_rt_str_concat",
        ptr_ty.fn_type(&string_compare, false),
        None,
    );
    let str_index_of = module.add_function(
        "__yx_rt_str_index_of",
        i64_ty.fn_type(&string_compare, false),
        None,
    );
    let str_char_code = module.add_function(
        "__yx_rt_str_char_code",
        i64_ty.fn_type(&[ptr_ty.into(), i64_ty.into(), i64_ty.into()], false),
        None,
    );
    let str_repeat = module.add_function(
        "__yx_rt_str_repeat",
        ptr_ty.fn_type(&[ptr_ty.into(), i64_ty.into(), i64_ty.into()], false),
        None,
    );
    let str_substring = declare_string_returning(
        context,
        module,
        "__yx_rt_str_substring",
        &[ptr_ty.into(), i64_ty.into(), i64_ty.into(), i64_ty.into()],
    )?;
    let str_split = module.add_function(
        "__yx_rt_str_split",
        ptr_ty.fn_type(&string_compare, false),
        None,
    );
    let str_replace = declare_string_returning(
        context,
        module,
        "__yx_rt_str_replace",
        &[
            ptr_ty.into(),
            i64_ty.into(),
            ptr_ty.into(),
            i64_ty.into(),
            ptr_ty.into(),
            i64_ty.into(),
        ],
    )?;
    let str_trim = declare_string_returning(
        context,
        module,
        "__yx_rt_str_trim",
        &[ptr_ty.into(), i64_ty.into()],
    )?;
    Ok(RuntimeFunctions {
        add: module.add_function("__yx_rt_add_i64", i64_ty.fn_type(&binary, false), None),
        sub: module.add_function("__yx_rt_sub_i64", i64_ty.fn_type(&binary, false), None),
        mul: module.add_function("__yx_rt_mul_i64", i64_ty.fn_type(&binary, false), None),
        div: module.add_function("__yx_rt_div_i64", i64_ty.fn_type(&binary, false), None),
        rem: module.add_function("__yx_rt_mod_i64", i64_ty.fn_type(&binary, false), None),
        neg: module.add_function("__yx_rt_neg_i64", i64_ty.fn_type(&unary, false), None),
        assert,
        str_eq,
        str_cmp,
        str_contains,
        str_starts_with,
        str_ends_with,
        vec_eq,
        shift_overflow,
        floor_mod_f64,
        print_i64,
        print_bool,
        print_str,
        print_space,
        read_line,
        fs_read_file,
        fs_write_file,
        fs_stat,
        fs_path_join,
        fs_path_basename,
        fs_path_dirname,
        fs_path_extension,
        fs_mkdir,
        fs_rmdir,
        fs_remove,
        fs_copy,
        fs_rename,
        fs_read_dir,
        fs_walk,
        int_to_string,
        bool_to_string,
        string_copy,
        fs_temp_dir,
        fs_mkdtemp,
        fs_tmpfile,
        math_abs,
        math_max,
        math_min,
        math_clamp,
        math_fabs,
        math_fmax,
        math_fmin,
        math_sqrt,
        math_floor,
        math_ceil,
        math_round,
        math_pow,
        math_sin,
        math_cos,
        math_tan,
        str_len_codepoints,
        env_alloc,
        retain,
        release,
        register_global,
        release_globals,
        str_concat,
        str_index_of,
        str_char_code,
        str_repeat,
        str_substring,
        str_split,
        str_replace,
        str_trim,
        vec_alloc,
        vec_data,
        vec_len,
        vec_read_check,
        vec_write_check,
        vec_destroy,
        vec_string_destroy,
        dict_alloc,
        dict_get,
        dict_insert,
        dict_contains,
        dict_len,
        tuple_alloc,
        struct_alloc,
    })
}

/// 返回 `YxString`（16 字节结构体）的运行时的声明适配。
///
/// Windows x64 MSVC ABI 对大于 8 字节的结构体返回使用隐藏的 sret 指针；C 前端在
/// LLVM IR 里把它写成 `void(ptr sret, args...)`，而本发射层对 YaoXiang 函数用
/// 直接的结构体返回值自洽调用。Windows 目标在这里声明真实的 C 符号为
/// `void(第一参指针, 原参数...)`，再生成一个同名语义的内部包装 `{ptr,i64}(args...)`
/// 承接原调用点：分配返回槽、调用 C 入口、读回结构体并返回。Linux/macOS 的
/// System V 寄存器返回与现有声明一致，直接使用 C 符号。
#[cfg(target_os = "windows")]
fn declare_string_returning<'ctx>(
    context: &'ctx inkwell::context::Context,
    module: &Module<'ctx>,
    name: &str,
    params: &[BasicMetadataTypeEnum<'ctx>],
) -> Result<FunctionValue<'ctx>> {
    let string_ty = string_type(context);
    let ptr_ty = context.ptr_type(AddressSpace::default());
    let mut c_params: Vec<BasicMetadataTypeEnum<'ctx>> = Vec::with_capacity(params.len() + 1);
    c_params.push(ptr_ty.into());
    c_params.extend_from_slice(params);
    let c_function = module.add_function(name, context.void_type().fn_type(&c_params, false), None);
    let wrapper = module.add_function(
        &format!("{name}__yx_sret_wrapper"),
        string_ty.fn_type(params, false),
        Some(Linkage::Internal),
    );
    let entry = context.append_basic_block(wrapper, "entry");
    let builder = context.create_builder();
    builder.position_at_end(entry);
    let returned = llvm(builder.build_alloca(string_ty, "sret.out"))?;
    let mut arguments: Vec<BasicMetadataValueEnum<'ctx>> = Vec::with_capacity(params.len() + 1);
    arguments.push(returned.into());
    for index in 0..params.len() {
        let argument = wrapper
            .get_nth_param(index as u32)
            .ok_or_else(|| anyhow!("Windows sret wrapper {name:?} is missing parameter {index}"))?;
        arguments.push(argument.into());
    }
    llvm(builder.build_call(c_function, &arguments, ""))?;
    let loaded = llvm(builder.build_load(string_ty, returned, "sret.load"))?;
    llvm(builder.build_return(Some(&loaded)))?;
    Ok(wrapper)
}

#[cfg(not(target_os = "windows"))]
fn declare_string_returning<'ctx>(
    context: &'ctx inkwell::context::Context,
    module: &Module<'ctx>,
    name: &str,
    params: &[BasicMetadataTypeEnum<'ctx>],
) -> Result<FunctionValue<'ctx>> {
    Ok(module.add_function(name, string_type(context).fn_type(params, false), None))
}

/// 模块级堆根的类型集合：String 全局仍是借用视图，不登记退出钩子；只有
/// Vec/Dict/Tuple/Struct 句柄由全局槽拥有并在程序退出时 release。
fn is_global_heap_root(ty: ScalarType) -> bool {
    matches!(
        ty,
        ScalarType::Vec(_) | ScalarType::Dict { .. } | ScalarType::Tuple(_) | ScalarType::Struct(_)
    )
}

fn mangle(name: &str) -> String {
    let mut result = String::from("yx.fn.");
    for byte in name.as_bytes() {
        use std::fmt::Write as _;
        write!(result, "{byte:02x}").expect("writing into String cannot fail");
    }
    result
}

fn llvm<T, E: Display>(result: Result<T, E>) -> Result<T> {
    result.map_err(|e| anyhow!("LLVM emission failed: {e}"))
}
