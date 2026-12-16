# M5 阶段六第二十五刀战报 —— 寄存器槽级归因 + insert 布局镜像按类归因

- 日期：2026-12-16；开工 HEAD：`610e2e3`（main，已推；`git fetch` 后无新提交）。
- 接手形态：上一轮遗留工作区 WIP（`snapshot.rs` / `engine.rs` / `incremental.rs` / `page.rs` /
  `mod.rs` / `incremental_tests.rs` / `plan.md` + 本战报的止损草稿）。上一轮已验证 VM 侧
  寄存器归因把 33 段文档的拒绝从「31 次值状态」分流为「30 次布局上下文 + 1 次尾段读寄存器」，
  但收益锁仍 `executed=32`（目标 2），按止损条款未提交。
- 本轮完成：补齐「布局侧 insert_regs 镜像按类归因 + 复用播种/还原口径」后收益锁转绿，
  完成全部门禁、反事实与只读 review 后提交。未 commit / push / stash / checkout；
  所有 cargo 串行，统一 `CARGO_TARGET_DIR=/tmp/ntex-cron-target`。

## 1. 根因与目标

### 1.1 VM 侧：寄存器值状态从「全局失效」改为槽级归因

`ChainDelta` 此前把整个 `ValueState`（含 `registers` dirty 影子表）压成一个
`value_differs` 布尔：只要任一寄存器值变化，其后所有段一律拒绝复用。本刀：

1. `ValueState` 的寄存器从 `value_differs` 拆出：`non_register_values_differ`
   穷举字段（新增字段编译期强制决策），`registers: _` 单独走
   `reg_changes: HashSet<(u8, usize)>`；取两份 dirty 表**键并集**逐键比较
   `RegisterValue`，**单侧缺键也算变化**（`import` 装载的 fmt 非零基线不进 dirty，
   缺键 ≠ 零）。
2. `reg_changes` 与段依赖求交（`reads_touch_register_changes` /
   `writes_touch_register_changes`）：沿 `deps.read_cs` 闭包遍历宏体、`\let` 别名与
   `EqSlot::Register(kind, idx)` / 五类原语族（`EqSlot::Primitive(Count/Dimen/Skip/
   Muskip/Toks)` 按 kind 保守命中）；`\csname` 动态构造保守返回真。
3. `ChainDelta::is_empty` 纳入 `reg_changes`，core 与 layout 复用判定把所有
   `value_differs` 引用改为非寄存器口径 + 读/写闭包闸；`snapshot_states_equal`
   与 `state_matches` 保持完整 `ValueState` 比较（`state_neutral` 口径不变）。

### 1.2 布局侧：`insert_regs` 32768 槽镜像按类归因

上一轮实证推翻「`\count10` 无布局镜像」假设：所有 Count/Dimen/Skip 赋值都经
`TokenSink::count_changed/dimen_changed/skip_changed` 无条件写入
`PageBuilder.insert_regs`（三根 32768 槽向量），而 `SideEffects` 判等比较整份
`InsertRegs`（`PartialEq` 逐槽），因此 30 个中性段全被排版上下文闸拒绝。

本刀按「页构建器只在处理某类 `Node::Ins` 时读该类下标的三联向量」做归因：

1. `InsertRegs::equals_on(other, classes)`：先 `Rc::ptr_eq` 三向量快路，再逐类比较
   `counts/dimens/skips.get(i)`（越界两侧均不存在视为相等，`set_*` 对越界为 no-op）。
2. 归因类集合 = 活 builder `used_insert_classes` ∪ 缓存段节点流（`Node::Ins` 及
   `Node::Adjust` 递归体）引用的类（`insert_classes_for_reuse`）。`note_insert_node`
   同步补 Adjust 递归，使 `\vadjust` 体内进页贡献的 Ins 也登记进 `used`。
3. `SideEffects::matches_live` 用 `equals_on` 核验相关类后，比较其余字段时把
   `live.insert_regs` 替换成快照句柄跳过整份向量比较；`adopt_matching_side_handles`
   不再采纳 `insert_regs`（无关类可能已有新编辑值，整份采纳会回写旧值）。
4. 播种/还原开关：`seed_params_for_injection(side, seed_insert_regs)` 与
   `restore_side_effects(side, restore_insert_regs)` 只在 `ReuseVerdict::Synced`
   （`delta` 全空，含无寄存器变化）时写回录制镜像；`DepsCleared`（状态中性、
   槽级归因通过）保留活镜像（当前寄存器真值），避免无关类编辑值被旧快照冲掉。

## 2. 回归锁

新增 7 把测试（layout 6 + core 1；page.rs 追加 5 项断言）：

- `register_edit_reuses_neutral_body`：33 段文档（写 `\count10=3` + 30 中性段 + 尾段
  `\the\count10`），编辑为 4 → `reused=31 executed=2`，30 个中性段无拒绝，尾段拒因 =
  读寄存器，与全新 compile 的 pages/page_counts/fonts 逐项一致。
- `register_edit_reuses_neutral_body_all_kinds`：Count/Dimen/Skip/Muskip/Toks 五类同锁。
- `register_read_via_macro_binding_and_alias_reruns`：宏体间接读、`\countdef` 绑定名、
  `\let` 别名三条间接路径都必须重算。
- `latex_fmt_register_write_zero_against_imported_baseline_is_change`：真 latex.fmt
  基线 `\count10`（导入非零 285）把中性段改为写 0，单侧缺键必须算变化，尾段重算并
  与全量一致。
- `register_edit_reruns_later_segment_that_rewrites_register`：编辑后后续段写回原值
  3 必须重算（读侧原语族命中）；该段执行把状态压回旧值后，尾段回到同步态复用缓存。
- `register_edit_preserves_live_insert_mirror_for_used_classes`：编辑段同时改
  `\count10`/`\count200`（insert class），中性正文复用，含 `\insert200` 的段被排版
  上下文闸拒绝重算，页树与全量一致。
- core `dirty_key_union_preserves_imported_baseline_uncertainty`：空表/单侧写零/
  同键同值/同键异值 × 五类寄存器。
- `page.rs::insert_regs_cow_semantics` ⑥：`equals_on` 空集合恒等、集合外差异忽略、
  集合内三联任一不同即不等、越界类两侧不存在视为相等。

反事实（亲跑，临时改动后已还原 `/tmp/snapshot_good_b25.rs`）：把 `ChainDelta::capture`
改回「整份 ValueState 比较 + `reg_changes` 置空」→ 上述 register_edit 两锁 **FAILED**
（`executed=32`，拒因全为「值状态变化（非寄存器类别：参数/catcode/编码表/流）」），
还原后 4 锁全绿（`executed=2`）。

## 3. 门禁原始输出

- `cargo fmt --all -- --check` → `FMT_EXIT=0`。
- `cargo test -q -p ntex-core --lib` → `test result: ok. 630 passed; 0 failed; 3 ignored; 0 measured; 0 filtered out`
- `cargo test -q -p ntex-layout --lib` → `test result: ok. 425 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out`
- `cargo test -q -p ntex-layout --test incr_fuzz`（quick）→ `7 passed; 0 failed; 7 ignored`
- `cargo test -q -p ntex-layout --test incr_fuzz -- --ignored --test-threads=1`（deep）→
  `test result: ok. 7 passed; 0 failed; 0 ignored; 7 filtered out; finished in 166.41s`
- `cargo clippy -q -p ntex-core -p ntex-layout --all-targets -- -D warnings` → `CLIPPY_EXIT=0`
- TRIP（本刀重建 ntex-dvi，工作目录 `/tmp/b25run` 含 trip.tex/tripos.tex/trip.tfm，均 `--no-plain`）：
  - `trip.dvi` 177 字节 sha256 `3c4515d40506b71dd2ffab90734d37e13eedd2fe67ed641b879fcd8a790d040c`（与基线相同）
  - `tripos.dvi` 750 字节 / 12 页 sha256 `574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150`（同）
- 宏包回归（`cp` 覆盖 `target/debug/ntex-dvi`；跑后 `git checkout -- docs/pkg-regression-baseline.md`）：
  `PASS 13/13（判定口径：ntex-dvi 写出 DVI 且 0 错）`；负例 `footmisc PASS`。

## 4. 独立 review（只读）

沿用第二十三/二十四刀先例使用 CodeBuddy（`GUARD: settings.json model=hy4flash-free ✓`，
禁改文件、禁 cargo）独立 review 当前 diff，结论：**可继续**，无 P0/P1 阻塞项。
（Codex 额度尽、Claude 配置不可用为前两轮登记状态，本轮未重试外部通道。）
逐项静态核对通过：`lex_deps` 对 `\count10=3` 记 read_cs `{"count","count10"}` 且
`intern("count")` 命中 `EqSlot::Primitive(Count)`；`\countdef`/`\let`/宏体/动态 `\csname`
均覆盖；`snapshot_states_equal`/`state_matches` 仍完整比较；页构建器仅在 `Node::Ins`
臂读三联（`page.rs:759-787`），`freeze` 不读；`used ∪ contrib(Adjust 递归)` 完备；
`matches_live` 替换句柄仅用于比较且不写回 builder；`Synced` 写回 / `DepsCleared`
保留活镜像在当前链条上无漂移；无 `is_none_or` / `unsafe` / 调试残留。

非阻塞建议裁决：
1. 热路径新增 `reg_changes`/`visited/queue`/`insert_classes_for_reuse` 若干小分配 →
   **保留**（`changes.is_empty()` 已首行早退；当前 dirty 键规模小，收益为主，后续 perf
   回归再评估 scratch 复用）。
2. `\output` 例程注入期新建此前未出现 insert 类的极低置信边界（OutputSynced 有 builder
   守卫 + 中途点火回退兜底，未构造反例）→ **登记观察**，本轮不扩范围。
3. plan/index/docs 仍写 WIP → **本轮已同步**（见 §5）。

## 5. 结论与后续

- 寄存器槽级归因已落地：33 段寄存器编辑文档从 `reused=1 executed=32` 变为
  `reused=31 executed=2`；五类寄存器、间接读、导入基线写零、写回原值与 insert
  镜像已用类均有回归锁。非寄存器 ValueState（参数/catcode/编码表/流）、输出可见
  控制态与动态 csname 仍保守全局失效；参数槽级归因未做，留待后续刀。
- 100x 目标口径不变；本刀只改复用判定口径与镜像播种/还原，不改外部语义。
- 待办更新：`plan.md` §2 阶段六待办第 4 项改为「寄存器已落、参数/其余值状态待做」。
