# M5 阶段六第十三刀：`\output` 文档的段复用 + fmt 寄存器回滚基线

- 日期：2026-12-11
- 提交：`perf(m5): 阶段六第十三刀——\output 文档中性段复用 + fmt 寄存器回滚基线`
- 前置 HEAD：`2b1773b`（第十二刀）
- 领地：`crates/ntex-core/src/register.rs`、
  `crates/ntex-layout/src/typeset/incremental.rs`、
  `crates/ntex-layout/src/typeset/speculate.rs`、
  `crates/ntex-layout/src/typeset/incremental_tests.rs`

## 问题：真 LaTeX 文档的增量复用率恒为 0

现代 LaTeX（`latex.fmt`）**恒定义 `\output`**（`\@outputpage` 链）。增量器此前对
「观测到 `\output` 例程」的文档一律走保守闸：

```rust
} else if self.output_routine {
    Err("观测到 \\output 例程（注入路径不执行例程，保守重排）")
```

即编辑任何一段都**全量重排**——M5 的增量收益在真实 LaTeX 文档上完全拿不到（只有 plain
子集场景有）。这是 M5 阶段六待办 2「副作用边界：`\output` 例程回放」的主体。

### 根因 A：`restore_dirty` 按零回滚，抹掉 `.fmt` 装载的寄存器初值

`Registers::import`（fmt 装载）**直接写寄存器数组、不经 `set_*`**，因此装载的非零初值
（最典型：`\count10`/`\count11` 分配器计数器 = 276 等、`\dimen150` bibindent 24pt）
**不在 `dirty` 影子表**里——影子表「未写入槽恒为零值」的不变量对 fmt 装载不成立。

旧 `restore_dirty` 的第一步是「把活脏键归零」，于是任何一次段级回滚都会把分配器计数器
归零；重放段从 0 重新 `\newcount` 分配寄存器号，与首次运行错位（276 号家族全部漂移）→
`ValueState` 比较判「值状态变化」→ **所有后续段一律拒绝复用**。这不是保守，是把增量
能力全局关死。

### 根因 B：`\output` 路径没有「可复用」的语义

即便 A 修好，`\output` 文档仍无判定路径：注入缓存节点流后若页面填满，必须按全量语义
执行例程（例程改 `\count0`/页号链/`\box255`），而**不能**把录制时的旧 post 回写——
旧 post 携带旧页号链，会冲掉本轮例程产生的新事实。

## 修法

### A. 回滚基线（register.rs）

- 新增 `baseline: BTreeMap<(u8, usize), RegisterValue>`，`import` 时
  `capture_non_zero()` 建一次（此后 fmt 装载值不再变化）。
- `restore_dirty`：先撤销「活脏但目标快照没有」的键——**回落到 baseline**（无基线即零值）；
  再整体替换影子表并重放快照值。未装载（`Registers::new`）的引擎行为不变（基线空 ⇒ 回零）。
- 抽 `write_slot(key, Option<&RegisterValue>)` 统一五类槽的写入/归零（`toks` 空表），
  消除原「归零臂 + 重放臂」两份重复 match。

### B. `OutputSynced` 复用通道（incremental.rs / speculate.rs）

- `SegmentCache` 加 `side_neutral`（执行前后 `SideEffects` 相等）、`side_pre`
  （**录制时**段前上下文；复用判定与它比而非 `bounds[j].side`——后者在重放中已被
  前段 `capture_boundary` 刷成本轮活状态，比较恒真，Codex review B1）。执行段统一
  捕获一次 `SideEffects`（~1µs/段，相对毫秒级执行可忽略）：`side_pre` 作录制基准，
  与段后值比较得 `side_neutral`；只有 `\output` 文档的复用闸消费这两个字段。
- 新 `ReuseVerdict::OutputSynced`：同步态 + 值/控制状态中性 + **副作用中性** +
  链偏差不触四闸（值状态/控制态/`\csname`/读写依赖）+ 段前排版边界吻合 +
  **段前无待执行页面**（`pending_pages` 空——全量路径在 token 边界先跑例程再产出本段
  节点，注入路径先装配，次序不同则拒绝）+ **读依赖闭包不触装配状态**
  （`ASSEMBLY_READ_CS`：`\pagetotal`/`\pagegoal`/`\lastskip`/marks 单数与复数分类数组。
  `lex_deps` 只扫段文本，宏体/`\let` 别名里的读取必须沿**当前**宏体递归
  （`deps_read_assembly_state`，visited 去环，宏体含 `\csname` 视为未知读取）；
  例：段只用 `\showtotal`、其宏体读 `\the\pagetotal` 也要拒绝。Codex review P1-1/复审 P1-2）+
  **不触外部 I/O**（`EXTERNAL_IO_CS`：`\input`/`\read`/`\openin` 族读文件、
  `\write`/`\openout`/`\closeout` 族写 VFS——`\immediate\write` 直写不产生节点、
  也不进 `ValueState`/`SideEffects`，跳过执行即丢写。同一闭包闸，顺序路径同用；
  Codex review 复审 P1-1/P1-2）。
  `speculate.rs` 的 `SPEC_BLACKLIST` 随之拆为 `ASSEMBLY_READ_CS` + `EXTERNAL_INPUT_CS`，
  投机预过滤（`spec_blacklisted`）取两表并集，复用闸按用途分用。
- 注入后调用 `run_pending_output()` 按全量语义执行例程（循环抽干 pending）；随后
  `ChainDelta::capture(活状态, 旧 post)` 重建链偏差：空 → 下一段 pre 继续共享快照；
  非空 → `prev_post = None`（活状态无对应快照，下一段自行捕获，防陈旧 hint 进缓存）。
  例程出错 → `invalidate_rollback_after(j)` 后上抛。
- 该分支**跳过** `restore_side_effects`（`side_neutral` 已保证段执行前后副作用相等，
  例程新产生的副作用是本轮权威）。
- 投机采纳段（speculate.rs）显式 `side_neutral: true`（投机段本身未在主线程执行 token，
  副作用由注入时页面装配按活状态产生）。

## 实测

`bench_latex_fmt_edit_vs_full`（`#[ignore]`，真 `latex.fmt` + cmr10，41 段 / 2 页）：

- **dev profile**（`cargo test` 默认）：全量 1207.7–1274.8 ms vs 增量 101.0–111.0 ms =
  **11.0–12.3x**（记录 11.96x：初始 1201.9 / 全量 1207.7 / 增量 101.0）。
- **release profile**（M5 前几刀口径）：全量 310.6–326.5 ms vs 增量 36.5–37.5 ms =
  **8.1–8.7x**。

修复前两 profile 同场景恒 `reused=0`（保守闸），即加速比 1.00x；两 profile 的 `复用 21/41`
一致，差别只在全量基准与固定开销比。

### 段中途断页的回退执行

注入是逐节点 `append`，每次 append 都可能让页面构建器 fire_up 产页（页面定义
`\output` 时进 `pending_pages` 队列）。复用段的缓存按「段内无点火」（`side_neutral`）
录制；若编辑把断点推进到该段节点流的**中途**，剩余节点是在例程未执行的状态下产出的
——全量语义会在下一 token 边界先跑例程再产出后续 token。检测点 = append 后
`pending_pages` 非空且仍有剩余节点 → **恢复到注入前的 builder 守卫**
（`guard`，注入只动 builder、不动 expander；守卫是一次 `Clone`，段边界主列表为空、
页面 ≤1 页，深字段 Rc/Arc 共享），该段改走 `execute_segment_with` 执行路径。
**不重放前段**：前段执行的 `\write`/`\message` 已落到 VFS/转录，重放会重复写出
（Codex review P1-2）；expand 状态未被注入触碰，`prev_post` 仍是本段合法的段前快照。
`stats.restarts` 记录回退次数（正常 0）。

## 回归锁

1. `latex_output_routine_reuses_neutral_segments`（layout）：真 `latex.fmt` 34 段跨页文档，
   两轮编辑（早期段加长 → 断页前移；再改中段 → 回滚到更早回滚点重放），每轮与全新实例
   全量编译**节点级逐位一致**（含字体表），且 `reused >= 5`（锁住「确实复用了尾段」，
   旧实现下该断言必红：保守闸 `reused=0`）。
2. `latex_output_routine_mid_segment_break_falls_back`（layout）：48 段段高不齐（1~3 句/段）
   文档，早期段加长把断点推进到某复用段中途 → `restarts >= 1` 且结果与全量逐位一致。
3. `latex_output_routine_assembly_read_not_reused`（layout）：正文里印 `\the\pagetotal`
   的段必须被装配状态闸拒绝（拒绝清单含「装配状态」字样），增量结果与全量逐位一致
   （Codex review 复审 P1-1 回归锁；旧实现复用该段会印出录制时的陈旧页累计量）。
4. `assembly_read_table_covers_page_state_and_marks`（layout）：`ASSEMBLY_READ_CS`
   必须含页累计量族与 marks 单数/复数全部 24 个原语（防新增原语只登记单数形态）。
5. `latex_output_routine_indirect_assembly_read_not_reused`（layout）：段文本只出现
   `\showtotal`、宏体读 `\the\pagetotal` → 闭包闸拒绝该段（复审 P1-2 回归锁）。
6. `registers_restore_dirty_falls_back_to_import_baseline`（core）：fmt 装载
   `\count10=276`/`\dimen150=24pt` → 段执行写脏 → 回滚到空影子表 → 断言装载值回归、
   新分配槽回零、`dirty` 清空；第二段断言 `Registers::new()` 未装载路径仍回零
   （旧实现第一段必红）。
7. `external_io_table_covers_input_and_write_families`（layout）：`EXTERNAL_IO_CS`
   必须覆盖输入族（`\input`/`\include`/`\openin`/`\read`/`\readline`/`\endinput`/
   `\documentclass`/文件查询）与输出族（`\write`/`\openout`/`\closeout`）。
8. `segment_with_external_io_is_not_reused`（layout）：正文段只出现 `\writer`、
   `\immediate\write16` 藏在宏体里 → 闭包闸拒绝该段（拒绝理由含「外部 I/O」），
   增量结果与全量逐位一致（复审 P1-1/P1-2 回归锁；旧实现跳过执行即丢写）。
9. `let_aliased_primitive_is_not_reused`（layout）：`\let\wri=\write` 把原语**复制**
   进新槽（`EqSlot::Primitive`，不是 `Alias`）→ 正文段只用 `\wri16` 也必须被外部
   I/O 闸拒绝（终审 P1 回归锁；修复前该段被判可复用，测试实测 `rejects=None`）。

## 收益边界（不夸大）

- 8.1–8.7x（release）/ 11.0–12.3x（dev）都是 **LaTeX 单段正文编辑**场景（41 段文档）；
  改宏体/导言仍走偏差路径（`~1.2x`），目标 100x 未变。
- 复用率 21/41：计入合并段/导言段（无缓存）与被编辑段及其后续重排段；不是「41 段中 21 段
  全部命中」的乐观口径。
- 本刀只解 `\output` 例程回放。`\write` 流内容 / `\input` VFS 注入 / marks 语义仍是保守闸
  （待办 2 余项）；`SegmentEngine`（engine.rs:437）仍内联旧中性判据（已知残差，独立小刀）。

## 门禁（二进制由本刀源码重建：CARGO_TARGET_DIR=/tmp/ntex-cron-target）

- `cargo test -p ntex-core --lib`：**625 passed**（+1 新锁）/ `-p ntex-layout --lib`：
  **371 passed**（+8 把锁）；0 failed；
- `cargo clippy -p ntex-core -p ntex-layout --all-targets -- -D warnings`：0；
  `cargo fmt --all -- --check`：0；
- TRIP 构造页 177B / 1 页（`--no-plain --dump` 两步）；
- tripos 750B / 12 页（`--fmt trip.fmt --no-plain`）；
- 宏包回归 **13/13 PASS**（`target/debug/ntex-dvi` 已用本刀二进制覆盖后复跑）；
- 工作区仅本刀四个源码/测试文件 + `docs/pkg-regression-baseline.md` 日期/HEAD/mtime
  元数据刷新（复跑产生，无数字变化）。

## Codex review（gpt-6-sol，只读）

三轮只读审查，全部 P1 已在提交前修复并补回归锁（未修改审查者建议以外的代码）：

1. **首轮（B1 + P1-1/P1-2）**：B1 = 复用判定与 `bounds[j].side` 比恒真（该值被前段
   `capture_boundary` 刷成本轮活状态）→ 改存**录制时** `side_pre`；P1-1 = 装配状态读取
   未入闸（`\pagetotal`/marks 读值不进 `ValueState`/`SideEffects`）→ 新增
   `ASSEMBLY_READ_CS`；P1-2 = 词法引用不够（宏体/`\let` 别名间接读）→ `deps_touch_cs`
   沿当前宏体递归（visited 去环，`\csname` 保守命中）。
2. **复审（P1-1/P1-2）**：外部 I/O 未入闸（`\input` 读文件、`\immediate\write` 直写
   VFS 不产生可重放节点）→ 新增 `EXTERNAL_IO_CS`，顺序路径与 `\output` 路径共用；
   `SPEC_BLACKLIST` 拆两表。
3. **终审（P1，本轮新发现并修复）**：`\let\wri=\write` 把原语含义**复制**进新槽
   （`EqSlot::Primitive`，不是 `EqSlot::Alias`）——按 cs 名匹配漏掉别名段，复用即丢写。
   实测复现（新增锁修复前红：`last_rejects` 该段为 `None`，即被判可复用）；修法 =
   `deps_touch_cs` 对 `names` 同时收集**原语值**集合（`Primitive as u16`），遍历中
   `EqSlot::Primitive(p)` 命中即拒绝。同一闸顺带覆盖 `\let\pt=\pagetotal` 类装配读取别名。
   锁：`let_aliased_primitive_is_not_reused`。

其余核对（三轮一致）：寄存器五类槽/空 `toks`/`dirty` 替换顺序与旧语义一致；
`OutputSynced` 中途点火回退不增 `reused`、段末例程后 `ChainDelta` 重建与非空清
`prev_post` 正确，未见重复注入/旧 post 回写路径；`import` 对越界 `muskip`/`toks` 下标
panic 属既有输入边界，本刀未新增。

不阻塞建议（已采纳/登记）：`side_before` 全部执行段捕获（文案已改，不再称「仅
`\output` 付出」）；装配读取拒绝断言原用 `any()` 易被其它段误满足 → 已改为定位段下标
（`last_rejects()[read_idx]`）；`deps_touch_cs` 每次重建集合与遍历宏体——`visited`
保证终止，若后续出现性能回退再按 eqtb 版本缓存。
