# M5 阶段六第十五刀：复用段链偏差按 Rc 身份重锚 + 无点火段免全量扫描

- 日期：2026-12-12
- 起点：`12f5b5e`（阶段六第十四刀）
- 性质：增量层正确性修复（跨代缓存接缝）+ 纯性能（无点火复用段免 `ChainDelta::capture`）
- 形态：cron 前轮遗留 WIP（含两轮 review 修复）→ 主控独立复测 + falsification 收口

## 1. 靶

增量编辑重放循环用 `ChainDelta`（活 expander 状态 vs 某参照快照的偏差集）决定
「缓存段能否复用」。两条缺陷：

1. **性能**：`OutputSynced`（`\output` 文档中性同步段）路径每复用一段都无条件做
   一次 `ChainDelta::capture` 全量状态扫描。注入只动 builder、不动 expander；
   例程未点火时该扫描纯属白付（41 段 LaTeX 文档实测 ~0.94ms/次 × 21 复用段）。
2. **正确性（review P0，两轮）**：偏差的参照必须与段 `record_exp` 同源。跨轮缓存
   刷新会造出「前段已刷新为新宏值、本段缓存仍旧代」的代际接缝——沿用入口偏差会把
   偏差集锚在错误参照上（少报）→ 本段被误判同步态 → 注入旧代节点流 / 整体还原旧
   `record_post` 冲掉重放链上的宏改动；复用段末尾把 `cache[j].record_post` 无条件
   当活状态写进回滚点，同款缺口：下轮 `edit` 从该回滚点回滚即丢宏改动。

## 2. 改动

| 位置 | 改动 |
|---|---|
| `ntex-core/src/expand/mod.rs` | 新增 `Expander::output_housekeeping_state() -> (i64, usize)`：暴露 `\deadcycles`（`params.misc[DEAD_CYCLES_IDX]`）与 `output_prev_count`。文档明示：`run_pending_output()` 无页早退路径只写这两项 + sink 旗标，**不写任何 eqtb 槽**——一对廉价标量即可证明 expander 状态未变。 |
| `ntex-layout/src/typeset/incremental.rs` | 新增 `delta_ref: Option<Rc<StateSnapshot>>` 身份链：循环顶部按 `Rc::ptr_eq` 校验「偏差参照 == 本段 `record_exp`」，不符即按该段 `record_exp` 重算（`stats.delta_realigns` 计数）。同轮相邻段的 `record_exp` 与上一段 `record_post` 共享 `Rc` → 链内零额外扫描，代价只在跨代接缝各一次。 |
| 同上 | 无点火免扫：注入后取 `pending_before` + `output_housekeeping_state()` 前后对拍；「无待执行页且 housekeeping 未改状态」时 `delta` / `prev_post` 保持入口值，跳过 `ChainDelta::capture`；任一变化照旧全量重扫（review P1：housekeeping 也可能改 `\deadcycles`/`output_prev_count`）。 |
| 同上 | 回滚点 expand 半边改 `exp_hint = prev_post.clone()`（`Some` ⇒ 恒等于活状态；`None` 宁可真捕获），删掉 Synced 分支无条件共享 `cache[j].record_post` 的写法。 |
| 同上 | `chain_delta()` 收编全部 `ChainDelta::capture` 调用并计数（`stats.delta_captures`），任何「已知无写入」的路径不该经此付费。`IncrementalStats` 加两个诊断字段。 |

## 3. 回归锁

1. **代际接缝锁（④ 段）**：宏体新值活在重放链上 → 回退正文编辑 → 恢复宏体新值 →
   执行并幂等重编边界段（刷新缓存代）→ 编辑回滚点之后的段（宏体新值须保留）。
   **每一步都与全新实例全量编译逐位对拍**（review P1：只锁终态会在「中间走错、最后
   被冲掉」时假绿）。跨代两步断言 `stats.delta_realigns > 0`（去身份重锚即红）。
2. **无点火免扫锁**：`\output` 文档中性同步复用场景断言 `stats.delta_captures <= 6`
   （去修复时 ≈ 1 + 复用段数）。
3. **测试内 oracle**：`incr_strict_link`（`#[cfg(test)]` thread_local 开关）在每个复用/
   执行判定前对 `record_exp` 全量重算 `ChainDelta` 与携带值逐维对拍——参照漂移立即红。

**falsification（主控亲跑，两向）**：

- ① `exp_hint` 改回 `cache[j].record_post` → ④「执行边界 8 段（刷新缓存代）」立即红
  （增量 != 全量，页面节点树逐位比对落败）；还原后全绿。
- ② `stale_ref` 恒置 `false`（关身份重锚）→ 测试内 oracle 在段 3 红
  （「链偏差参照漂移：段 3 携带偏差与 record_exp 实差不等」）；还原后全绿。

## 4. 量化（dev，`bench_latex_fmt_edit_vs_full`，41 段 LaTeX / 复用 21 / 执行 4）

同机同会话反事实对照（把免扫条件临时改成恒真，即恢复「每复用段一次捕获」）：

| 场景 | 增量编辑 | `delta_captures` | chain delta 合计 |
|---|---|---|---|
| 有免扫（本刀） | 91.4 / 98.4 / 102.1 ms（三次） | 3 | 2.79–2.98 ms |
| 强制每段捕获（反事实） | 115.9 ms | 24 | 22.45 ms |

- 归零的 21 次全量扫描 ≈ 20ms，即每次编辑省 **14–24ms（约 12–21%）**；
  `delta_captures` 3 次分别为：入口一次 + 跨代接缝两次（正是身份重锚的代价，可解释）。
- 全量编译 885–925ms 抖动大，加速比 7.9–9.7x 只作参考；可靠口径是捕获次数与
  分相耗时（chain delta 22.45ms → 2.9ms）。

## 5. 门禁（主控亲跑）

- `cargo test -p ntex-core -p ntex-layout`：**core 628 + layout 371 全绿**。
- `cargo clippy -p ntex-core -p ntex-layout --all-targets -- -D warnings`：0。
- `cargo fmt --all --check`：干净（WIP 原文未 fmt，收口时统一过）。
- TRIP：`trip.tex --no-plain --dump` → **177B / 1 页 / 5 字体**；
  `tripos.tex --fmt trip.fmt --no-plain` → **750B / 12 页**，SHA-256
  `574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150` 与归档基线逐字节一致。
- 宏包回归：**13/13 PASS**（`scripts/pkg-regression.py`，负例 footmisc 亦符合预期）。

## 6. review 通道状态

- review15（Codex）：P0 + 2×P1「需先修」→ 已修（`prev_post` 语义 + housekeeping 判据）；
- review16（Codex）：P0（代际接缝下沿用入口 `delta`）「需先修」→ 本刀身份重锚修复 +
  review P1 要求的「逐步全量对拍 + `delta_realigns` 断言」已落；
- review17（本轮）：**Claude Code 429（余额不足）与 Codex（workspace out of credits）
  两通道均不可用**（原始输出 `/tmp/review15-out.md`、`/tmp/review17-codex.md` 留档）；
  改派 CodeBuddy（只读简报）执行第三轮，结论见 §7。主控独立复测（§3 falsification +
  §5 全门禁）为提交依据。

## 7. 第三轮 review（CodeBuddy，只读）

结论 **「可继续提交」**，0 P0 / 0 P1。逐路径核对：`delta_ref` 六条推进路径均与
`delta` 值语义一致；`state_neutral` 与 `ChainDelta` 同比较面（`output_prev_count`
确在 `output_visible_equal` 清单，`dead_cycles` 在 `ValueState.params.misc`）；
`maybe_inject_output()` 无页早退只写 `misc[DEAD_CYCLES_IDX]` 与 `output_prev_count`，
`discard_pending_pages`/`OUTPUT_PENALTY_IDX` 只在其后点火路径发生；`pending_before`
取值点在注入之后，注入造成的待执行页已被计入。

P2 建议三条，主控裁决**不阻塞、登记下一刀可选项**：

1. `delta_captures <= 6` 绝对阈值改相对断言——保留绝对值：fixture（fmt/字体）在仓库内
   钉死，相对断言会削弱 falsification 区分度；fixture 若变，红本身就是提醒。
2. `incr_strict_link` 用 RAII guard 取代成对裸调用——当前 libtest 每测试独立线程，
   panic 后标志随线程销毁；RAII 是纯风格改进，留待测试基建整理。
3. `:1185-1189` 通用推进块对 OutputSynced 分支重复写同一 `Rc`——冗余但无害，
   保留单一推进点便于阅读路径统一。

全录 `/tmp/review17-codebuddy.md`。
