//! 类型表：**身份键 + 写名正向映射同存储**（表键归一）。
//!
//! 本模块只放一个数据形状与它的唯一查询口径——它服务两件事：
//! 1. `TypeEnvironment` 的类型表（键 = [`Nominal`] 身份）；
//! 2. δ 展开 / 判定 / 记录分类等**只持有写名**的消费者（持 `&TypeTable`）。
//!
//! 为什么放在 `types/eval` 而不是 sema：这些消费者（`Evaluator`、判等判定、
//! 求值器）属类型层，不依赖 sema 的环境类型（见 `evaluator.rs` 字段注释的
//! 「收窄后归约层不再依赖 sema 的环境类型」）；把表形状放在类型层，sema 反向
//! 依赖它，方向与既有依赖一致。
//!
//! 三件事实、一处存储，**不存在第二份 String 键表**：
//! - `entries`：身份 → 类型（同名不同模块各占一条）；
//! - `identities`：**写名** → 身份（定义名与别名双登记；纯平坦名不登记，
//!   [`TypeTable::resolve_written`] 对它们返回 `Nominal::flat(写名)`）；
//! - `index`：身份 → **首个**本地键（§7.1 派生索引；与 `entries` 同由
//!   [`TypeTable::insert`] / [`TypeTable::extend_from`] 这一条写路径维护，平路径身份不入索引）。
//!
//! 对外只有两个查询面：
//! - [`TypeTable::get`]（写名入口，内部经 [`TypeTable::resolve_written`] 解析一次）；
//! - [`TypeTable::get_by_identity`]（身份入口，直接命中）。

use std::collections::HashMap;

use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::mono::PolyType;
use crate::frontend::core::types::MonoType;

/// 类型表（键 = 类型身份）。
#[derive(Debug, Clone, Default)]
pub struct TypeTable {
    entries: HashMap<Nominal, PolyType>,
    identities: HashMap<String, Nominal>,
    /// 身份 → **首个**本地键（§7.1 派生索引）。
    ///
    /// 与 entries/identities 同在一个对象、由**同一条写路径**
    /// （TypeTable::insert 与 TypeTable::extend_from）维护：不存在「表项进了表、
    /// 索引没跟上」的中间态。首登记为准（别名 + 定义名时索引只留第一个写名）。
    index: HashMap<Nominal, String>,
}

impl TypeTable {
    /// 写名 → 身份：**薄包装**——规则本体是类型层自由函数
    /// [`resolve_written_in`]（该函数的判据与边界条件写在那里，此处不复述第二遍）；
    /// 本方法只把表内正向映射交给它，因此 sema 侧
    /// `TypeEnvironment::resolve_written` 与本层都只经这一条链。
    pub fn resolve_written(
        &self,
        written: &str,
    ) -> Option<Nominal> {
        resolve_written_in(&self.identities, written)
    }

    /// 写名入口：解析一次后按身份命中表项。
    pub fn get(
        &self,
        written: &str,
    ) -> Option<&PolyType> {
        self.resolve_written(written)
            .and_then(|key| self.entries.get(&key))
    }

    /// 写名入口（可变）：解析一次后按身份命中表项。
    pub fn get_mut(
        &mut self,
        written: &str,
    ) -> Option<&mut PolyType> {
        let key = self.resolve_written(written)?;
        self.entries.get_mut(&key)
    }

    /// 写名入口的存在性问答（不暴露表项，只看解析是否命中）。
    pub fn contains_written(
        &self,
        written: &str,
    ) -> bool {
        self.get(written).is_some()
    }

    /// 身份入口：直接命中（键即身份，不需要写名解析）。
    pub fn get_by_identity(
        &self,
        identity: &Nominal,
    ) -> Option<&PolyType> {
        self.entries.get(identity)
    }

    /// 登记一次类型定义（写名 → 身份 → 表项；**唯一调用方**是
    /// `TypeEnvironment::add_type`）。
    ///
    /// 键的口径与身份索引、§7.1 名字集合同笔：模块化名义头用身份本身，平路径用
    /// `Nominal::flat(写名)`。同一身份重复登记以最后一次的表项为准（别名 +
    /// 定义名共享一条表项），写名正向映射首登记为准。
    pub fn insert(
        &mut self,
        written: String,
        poly: PolyType,
    ) {
        let identity = match identity_from_poly(&poly) {
            Some(identity) => identity,
            // 身份为空的定义（**类型别名**：`IntList: Type = List(Int)`）按书写名
            // 取身份——与 `resolve_written_in` 的兜底同一口径。
            None => Nominal::flat(written.as_str()).expect("已声明类型的写名必须是合法裸名"),
        };
        self.insert_with_identity(written, identity, poly);
    }

    /// 带**显式身份**的登记（#623）：别名没有「体形状」可推身份，身份只能由声明点给
    /// （定义侧算出的 `Nominal`）。此前别名只按 `Nominal::flat(写名)` 入 `entries`、
    /// 不进 `identities`/`index`，于是**带模块的引用**（`nominal.module()` 非空，如
    /// 单元键 `p_alias2`）经 `index` 查不到 → 类型别名在限定单元里对所有
    /// 「按身份查」的消费者不可见（函数体检查器、字段/索引分发、δ 展开）。
    ///
    /// 键的口径与 [`Self::insert`] 一致：模块化身份用身份本身，平路径用
    /// `Nominal::flat(写名)`。写名正向映射首登记为准。
    pub fn insert_with_identity(
        &mut self,
        written: String,
        identity: Nominal,
        poly: PolyType,
    ) {
        // 正向映射与派生索引只收**模块化身份**（平路径不入，与既有口径一致：
        // `resolve_written_in` 对无映射的写名兜底 `Nominal::flat(写名)`，
        // `local_type_key` 对平路径直接返回裸名、不查索引）。这条口径对别名同样成立，
        // 不能因为「别名没有体形状」就放宽——放宽会让平路径写名进正向表，
        // 与 flat 回退重复且破坏既有不变量。
        if !identity.module().is_empty() {
            self.identities
                .entry(written.clone())
                .or_insert_with(|| identity.clone());
            self.index.entry(identity.clone()).or_insert(written);
        }
        self.entries.insert(identity, poly);
    }

    /// 把另一张同型表并进本表（外部环境预载用）：身份条目与写名映射一并合并，
    /// **不**按写名重推身份（否则会丢掉模块键）。
    pub fn extend_from(
        &mut self,
        other: &TypeTable,
    ) {
        for (identity, poly) in &other.entries {
            self.entries.insert(identity.clone(), poly.clone());
        }
        for (written, identity) in &other.identities {
            self.identities
                .entry(written.clone())
                .or_insert_with(|| identity.clone());
        }
        for (identity, local) in &other.index {
            self.index
                .entry(identity.clone())
                .or_insert_with(|| local.clone());
        }
    }

    /// 写名正向映射的只读视图（跨阶段运输仍需要它）。
    pub fn identities(&self) -> &HashMap<String, Nominal> {
        &self.identities
    }

    /// §7.1 派生索引的只读视图（身份 → 首个本地键）；与表项同源、同一写路径。
    pub fn index(&self) -> &HashMap<Nominal, String> {
        &self.index
    }

    /// 身份 → 表项的可迭代视图（诊断与测试用；生产查询走上面两个入口）。
    pub fn iter(&self) -> impl Iterator<Item = (&Nominal, &PolyType)> {
        self.entries.iter()
    }

    /// 表项数（身份条数）。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 表是否为空。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// 「正向映射 else 平坦名」——**全仓唯一实现**（表键归一）。
///
/// 两处消费者都只是转调本函数：
/// 1. TypeTable::resolve_written（sema 的类型表，L2）；
/// 2. middle::lower 的 written_identity（L3 边界规则，经类型层这座桥，方向 L3 → L2 合规）。
///
/// 判据：映射里有该写名 ⇒ 用它的身份（别名与定义名两个写名都有条目）；无条目
/// （平坦名 / 内建 / 幻名 / 泛型形参名）⇒ Nominal::flat(写名)；Nominal::flat 只收
/// 非空、不含点的裸名，故含点写名与空名不是类型写名（None）。
pub fn resolve_written_in(
    identities: &HashMap<String, Nominal>,
    written: &str,
) -> Option<Nominal> {
    identities
        .get(written)
        .cloned()
        .or_else(|| Nominal::flat(written))
}

/// 从类型体提取**定义侧身份**（模块化名义头才算身份；平路径返回 None）。
///
/// 唯一实现在这里：`add_type`（身份索引）与 [`TypeTable::insert`]（表键）都读它，
/// 两处不允许各自再写一遍同样的 match。
pub fn identity_from_poly(poly: &PolyType) -> Option<Nominal> {
    match &poly.body {
        MonoType::Struct(s) if !s.identity.module().is_empty() => Some(s.identity.clone()),
        MonoType::Enum(en) if !en.name.module().is_empty() => Some(en.name.clone()),
        _ => None,
    }
}
