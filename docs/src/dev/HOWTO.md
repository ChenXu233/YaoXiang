# 实现者手册（HOWTO）

本手册给出一次改动的工作顺序：开工前读什么、自检什么、提交前跑什么。规则本体在两份文档：

- 代码、测试、脚本与生成物的改动规则：[代码编写规则（coding-rules.md）](coding-rules.md)
- 文档的分类、语言风格与结构规则：[文档规则（docs-rules.md）](docs-rules.md)

架构与设计依据从 [编译器架构文档索引](architecture/index.md)
进入；四层模型、阶段契约和 C1–C6 判据分级的总纲见
[RFC-039 编译器架构](../rfc/accepted/039-compiler-architecture.md)。

## 第 0 步：确定改动对象

| 改动对象                               | 开工前读什么                              | 执行步骤         | 提交前验证                     |
| -------------------------------------- | ----------------------------------------- | ---------------- | ------------------------------ |
| 代码（`src/`、`tests/`、脚本、生成物） | 《代码编写规则》全文；相关架构与 RFC 正文 | 第一节「改代码」 | 第一节「提交前验证（改代码）」 |
| 文档（`docs/`）                        | 《文档规则》全文；相关上游 RFC 与设计文档 | 第二节「改文档」 | 第二节「提交前验证（改文档）」 |
| 代码与文档都改                         | 两份规则都读                              | 两节都执行       | 两套命令都跑                   |

代码改动经常需要同步文档：错误码表、CLI 参数和用户可见行为在文档里都有描述。完成代码验证前，先确认本次行为变更涉及哪些文档、是否需要同步修改。

## 一、改代码

### 开工前自检

- [ ] 已读完《代码编写规则》全文，以及本次改动对应的架构文档和相关 RFC 正文。
- [ ] 已打开并阅读将要修改的文件和实际上下文，已 grep 相关引用点；判断依据是代码，不只是任务标题或任务描述。
- [ ] 已按《代码编写规则》第二节「改动判定（D0–D4）」逐项判定，并记下结果：D0 触碰的表与权威源模块；D1 新概念为何不能由既有概念与参数表达；D2 是否与既有概念同语义；D3 是否命中「复制两份行为 / 手工接线 / 三处同义映射」；D4 归入目标模块的哪条既有职责。结果写入 PR 的「职责归属与决策程序」块。
- [ ] 已确定本次改动的等价性判据级别（C1–C6，定义见
      [IR 与等价性判据](architecture/03-ir-and-criteria.md)
      的「等价性判据」表）；按改动实际触及的层选择，跨层时取并集。
- [ ] 若改动会改变已有行为：已按《代码编写规则》的「语义修正的分流（A–F）」确定主错类型与处理方式。A/B/C 类须有修改前已确认失败的红判据，且不改变原先成功程序的对外表现；D/E/F 类须先取得用户裁决并留下记录。
- [ ] 若要新增或修改测试：已读
      [测试编写规范（test-specification.md）](test-specification.md)，并遵守该规范中的命名、AAA 结构、断言消息与文件放置规则。
- [ ] 若改动会改变 IR 或语料运行行为（前端、IR 构造与变换、标准库 `std`、语料 `.yx`
      等）：已计划在同一提交更新 IR 快照与语料差分基线，并人工 review 两份 diff；命令见本章「基线再生」。
- [ ] 若新增「一方登记数据、另一方消费」的机制（如 SemanticDB、`proof_calls`、义务账本）：生产端与消费端已同批交付直驱的端到端测试；消费端测试没有手工构造登记数据。
- [ ] 没有删除失败测试、放宽判据或增加白名单来让检查通过的打算；实现做不到时按规则如实报告。
- [ ] 已确认本次改动涉及哪些现有文档、是否需要同步修改；需要时按第二节执行。

### 卡住时

| 情况                   | 动作                                                                                                                                                                            |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 验证判据不通过         | 如实报告并修实现；怀疑判据本身有错时，回到 [IR 与等价性判据](architecture/03-ir-and-criteria.md) 提案修改判据并取得裁决，不用白名单或豁免绕过。                                 |
| 发现上游设计前提不成立 | 回到 [RFC-039 编译器架构](../rfc/accepted/039-compiler-architecture.md) 或 [IR 与等价性判据](architecture/03-ir-and-criteria.md) 修改设计或判据并说明原因，不绕开决定继续实现。 |
| 任务规模超出预期       | 拆成可独立验证的小步，每步只带一个判据。                                                                                                                                        |
| 文档与代码矛盾         | 对照上游 RFC 或规范判断哪一方违反已写条款：文档写错就改文档；代码违反规范就修代码并按语义修正分流归类。作出判断前不照任一侧继续实现。                                           |
| 需要用户拍板           | 按仓库根目录 `AGENTS.md` 的「请求用户裁决时」给出四项：情况与证据、逐项优缺点、明确推荐及代价、不可逆或破坏性的部分。                                                           |

### 提交前验证（改代码）

必跑：

```bash
cargo fmt
cargo clippy --all --all-features --all-targets -- -D warnings
python scripts/dev/testsuite.py run changed
python scripts/ci/check-test-channel.py
python scripts/dev/test-gate-census.py --check
```

- `python scripts/dev/testsuite.py run changed` 按当前变更文件映射到受影响的 `--lib <module>::`
  或集成测试目标（`integration`、`formatter_integration`、`yx_runner`、`yx_multifile_runner`）；未触及
  Rust/语料测试面时直接跳过，触及构建根文件（`Cargo.toml` / `Cargo.lock` / `build.rs` /
  `.cargo/config.toml` / `src/lib.rs` /
  `src/main.rs`）时回退到全量目标集（按预算装箱）。触及跨层共享模块（`src/ast/`、`src/util/`、`src/middle/ir/`、`tests/common/`）时默认只跑对应区块并提示；需要本地全量可追加
  `--full-on-core` 或直接运行 `python scripts/dev/testsuite.py run fast`。
- pre-commit 运行
  `python scripts/dev/testsuite.py run changed --staged`；全量 5 目标回归、`cargo test --doc`、快照漂移与语料差分由 CI 兜底。`changed`
  / `fast` 在预算不足时逐条列出未运行的测试，不静默跳过。
- `python scripts/ci/check-test-channel.py`
  校验 testsuite、三处文档口径、pre-commit 与 CI 使用同一测试通道口径；`python scripts/dev/test-gate-census.py --check`
  校验测试普查表与当前树一致。

提交前另跑以下检查（与 CI 一致）：

```bash
python scripts/ci/check-docs-truth.py
python scripts/ci/check-boundary.py --strict
python scripts/ci/check-fanout.py --strict
python scripts/ci/check-docs-refs.py
```

改诊断码时，权威定义在 `src/util/diagnostic/codes/` 的码表注册表与
`locales/zh.json`、`locales/en.json` 的文案中；新增码须同时补齐两份 locale 文案。错误码参考页由
`scripts/docs/gen-error-code-docs.py` 在构建期生成，不入库；本地预览生成结果可运行
`node docs/gen-error-docs.js`。

#### 基线再生

改动影响 IR 或语料行为时，在同一提交再生基线并人工 review diff：

```bash
UPDATE_SNAPSHOTS=1 cargo test --lib snapshot -- --ignored
cargo run --quiet --example corpus_probe > tests/baselines/corpus-parity.jsonl
```

## 二、改文档

### 开工前自检

- [ ] 已读完《文档规则》全文，并用《文档规则》第 1 节的分类规则确定目标目录；每篇文档只有一个分类，答案属于 tutorial
      / guide / reference / explanation / dev / rfc 之一。
- [ ] 已 grep 同类内容并查过 `docs/glossary.json`
      与既有文档；同一内容只保留一处，能并入既有文档就在既有文档上修改，不新建重复文档。
- [ ] 新增文档已写 frontmatter 的 `title`；已在 `docs/src/.vitepress/config.js` 与
      `docs/src/.vitepress/i18n/en.json` 挂好侧边栏（自动扫描目录内文件的栏目无需手工登记）。
- [ ] 移动或重命名文档时，已按下方「移动文档六同步」完成全部同步。
- [ ] 规范或设计正文的改动已核对上游 RFC 或设计文档及同层相邻文档：本次结论有上游依据，同一张表或同一组术语没有第二份定义（见《文档规则》第 5 节）。
- [ ] 语言风格已按《文档规则》第 2 节检查：主动语态、确定陈述、现在时、一句一意、术语一致、无营销词；代词都有唯一指代对象，否则改用了具体名称。
- [ ] 每个行为断言都能由代码或测试证实；可执行示例已能运行（`python scripts/ci/check-docs-examples.py`
      会运行这些示例），无法执行的示例按规则标注 `<!-- docs-example: skip -->` 并给出理由。
- [ ] 引用写清目标文档的确切路径与章节标题，不写裸编号（如「见 03」）或行号；确需逐字核对的行号，按《文档规则》第 3 节从对应 revision 上重取。

### 移动文档六同步

移动文件等于修改 URL，以下六项都要完成：

1. 用 `git mv` 移动文件，保留文件历史。
2. 用 grep 找出全站对旧路径的引用并更新为相对路径；构建的死链检查会拦截遗漏。
3. 同步更新 `docs/src/.vitepress/config.js` 与 `docs/src/.vitepress/i18n/en.json`
   中的侧边栏和导航路径。
4. 同步移动 `docs/src/en/` 下英文镜像的对应文件。
5. 更新引用该路径的脚本与配置：`scripts/`、`docs/scripts/`、`.github/`
   工作流、`AGENTS.md`、`README.md`。
6. 更新 `docs/src/.i18n-cache.json` 中包含该路径的缓存键。

### 局部修改还是结构问题

同一内容需要复制到第 2 篇文档、要给某个目录再加一条例外说明，或读者要在两个顶级目录之间来回跳转才能读完一件事时，先按《文档规则》第 0 节第 3 条调整结构（合并重复内容、拆分受众），再修改内容。

### 提交前验证（改文档）

```bash
cd docs
pnpm docs:build
pnpm lint:md
pnpm format:md:check
python ../scripts/ci/check-docs-examples.py
python ../scripts/ci/check-docs-orphan.py
python ../scripts/ci/check-docs-truth.py
python ../scripts/ci/check-docs-refs.py
```

- `pnpm docs:build` 检查死链并渲染全部文档；结构是否正确以该构建产出的 `dist/**/*.html`
  为准（见《文档规则》第 3 节）。
- markdownlint 不编译 Vue 模板。裸尖括号会被 VitePress 当成元素并报
  `Element is missing end tag`，所以占位符一律放在反引号内。
- 改动 `rfc/` 时另跑：

```bash
python ../scripts/rfc/check_tracking.py
```

## 三、验证量测（批次树）

量测在冻结的 revision 上做。cargo 的指纹包含源码路径：换树会触发全量重建，同一棵树切换 revision 才走增量。因此每个批次一棵树，统一使用
`scripts/dev/scratch.py` 的批次树 `target/yx-scratch/<batch>/tree`（整个批次目录树已被 `.gitignore`
覆盖），不另创构建命令。工作区为 linked worktree、cargo
workspace 元数据无法解析时，可以在冻结到同一被测 revision 的独立 clone 中建立批次树。

每批收尾执行 `release` 和 `gc`，并删除本次创建的 clone、探针、日志等临时目录；任务输出贴出
`python scripts/dev/scratch.py status` 的结果，确认没有批次树残留。有残留视为验证未完成。

流程：

1. `python scripts/dev/scratch.py init <batch>`：建立批次树（首次全量构建约 5 分钟、占用约 3 GB）。
2. `python scripts/dev/scratch.py use <batch> --rev <sha> --by <成员> --task <id>`：上锁并切到被测 revision。
3. `python scripts/dev/scratch.py build <batch>`：统一构建，默认执行
   `cargo build --bin yaoxiang-rs`。性能量测使用
   `python scripts/dev/scratch.py build <batch> --release`，产物在批次树的
   `target/release/`；功能验证使用默认的 debug 档。两种档位都只通过 `scripts/dev/scratch.py build`
   构建。
4. 执行量测或探针。
5. `python scripts/dev/scratch.py release <batch> --by <成员>` 解锁，再执行
   `python scripts/dev/scratch.py gc` 收口并贴出 `status`。

约束：

- 同一时刻只允许一个持有者。实现者在本机主工作树写代码，不进入批次树。
- 确需两人并行量测不同 revision 时，才建立第二棵树
  `<batch>-b`，并在批次记录中写明理由（代价是再执行一次全量构建）。
- `python scripts/dev/scratch.py trial <batch> --patch <p> -- <command...>`：变异后运行命令并自动还原（推荐；`--`
  后的 token 原样作为命令，可含 `-` / `--` 参数）。命令不含以 `-` 开头的参数时，也可写成
  `python scripts/dev/scratch.py trial <batch> <command...> --patch <p>`。`--patch` 必须写在 `--`
  之前；命令不能为空；同时在 `--` 前后写命令会被拒绝（exit 2）。
- 每次 `trial` 之后必须重新 `build`
  再量测：trial 的机械还原只覆盖源码文件，变异版本已使批次树二进制重新编译；不重建时后续量测可能继续使用变异产物。
- 探针（`.yx` 文件）放在 `target/yx-scratch/<batch>/` 下。探针属于工作区临时产物，不写入
  `docs/`、测试语料或基线。

## 相关文档

| 文档                                                               | 内容                                                             |
| ------------------------------------------------------------------ | ---------------------------------------------------------------- |
| [代码编写规则（coding-rules.md）](coding-rules.md)                 | 三条禁令、D0–D4 改动判定、红线、审查清单、测试与检查的准入和退役 |
| [文档规则（docs-rules.md）](docs-rules.md)                         | 文档分类、语言风格、结构规则、目录索引页、权威链                 |
| [编译器架构文档索引](architecture/index.md)                        | 01 分层与路由、02 前端与类型、03 IR 与等价性判据                 |
| [RFC-039 编译器架构](../rfc/accepted/039-compiler-architecture.md) | 四层模型、阶段契约、等价性判据分级、术语                         |
| [测试编写规范（test-specification.md）](test-specification.md)     | 测试分层、命名、AAA 结构、断言与资源标记                         |
