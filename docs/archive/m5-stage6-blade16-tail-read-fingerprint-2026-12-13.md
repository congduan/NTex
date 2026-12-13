# M5 阶段六第十六刀：装配尾部读取指纹闸（`\lastskip` 族段可复用）

- 日期：2026-12-13
- 起点：`8f4fb01`（阶段六第十五刀）
- 性质：增量层复用面细化（把「装配读取一律保守」拆成「尾部读取按入口指纹判等」）+ 性能
- 形态：cron 前轮遗留 WIP（review18/19/20 三轮意见已逐条落码）→ 本轮主控收口
  （review21 P2 处置 + 两向 falsification + 全门禁 + 文档归档）

## 1. 靶

第十三刀给增量复用加的第一道闸是 `ASSEMBLY_READ_CS`（24 个装配读取原语）：
段内直接或经宏体间接读到这些原语即保守执行，因为读值不落 `ValueState`/`SideEffects`，
缓存注入会把**录制时**的读值固化。

但这 24 项里有一族的读值**完全由段入口的装配状态决定**：
`\lastskip` / `\lastkern` / `\lastpenalty` / `\lastnodetype` / `\prevdepth`。
它们读的是主列表尾部节点，或（主列表被页构建器抽空后）页构建器记录的
`last_contribution` 镜像——入口状态逐位相同 ⇒ 注入缓存节点流的读值也相同。
一律保守的代价很硬：含 `\the\lastskip` 断言的文档**整篇零复用**
（60 段探针：executed=62 / reused=0，增量比全量还慢 **0.88x**）。

## 2. 改动

| 位置 | 改动 |
|---|---|
| `ntex-layout/src/page.rs` | 新增 `page_resets: u64` 累计计数（**在 `start_new_page` 自增**，`fire_up` 与 `feed_one` 页目标收紧重建两条清页路径都经此点，review20 P2）＋配套只读指纹 getter：`has_box()`、`insert_fingerprint()`（insert 高度表 / `insert_skips_seen` / `split_up_classes` 三表排序后取，review20 P1）、`zero_empty_state()`（零空盒持有裁决三元组）、`vsize_live()`、`break_metrics()`（`goal/stretch[4]/shrink/depth`，review18 P1-1）、`insert_state()`（`insert_seen` + hold-over 数）、`page_resets()`。 |
| `ntex-layout/src/typeset/speculate.rs` | 新增 `TAIL_READ_CS` = `lastskip/lastkern/lastpenalty/lastnodetype/prevdepth`；投机采纳路径同样在注入前后取 `tail_pre` / `resets_before` 写入缓存。 |
| `ntex-layout/src/typeset/incremental.rs` | 新增 `TailReads` 指纹（`TailNode` 尾节点 5 态 + 页最近贡献三项 + `prev_depth`/`page_total` + `break_metrics` 四项 + `has_box`/`last_is_box` + insert 三表 + 零空盒三元组 + `vsize_live` + `insert_state` + `insert_penalties`）与 `SegmentCache { tail_pre, page_resets }`；`deps_read_assembly_state`（一刀切）→ `assembly_read_verdict`（三段判据）。 |
| 同上 | 新增 `readdiag_note`：三类拒绝（保守命中 / 指纹漂移 / 段内页重置）共用 `NTEX_INCR_READDIAG=1` 输出面（review21 P2-2：此前只有保守命中留痕，排查复用率下降看不到另两类）。 |
| `ntex-layout/src/typeset/incremental_tests.rs` | 新增 8 把回归锁（§4）。 |

**判据（`assembly_read_verdict`）按全集封闭推导**：

1. 触到 `ASSEMBLY_READ_CS` 但命中**余集**（19 项：marks 9 项、`\pagetotal`/`\pagegoal`、
   `\lastbox`、`\insertpenalties`、`\unskip`/`\unpenalty`/`\unkern`）= 保守执行。
   余集是「全集减 `TAIL_READ_CS`」现算的——以后扩 `ASSEMBLY_READ_CS` 忘归类只会更保守，不会误放行。
2. 只读尾部：入口 `TailReads` 必须与录制时**逐位相等**，否则判漂移执行。
3. 只读尾部且指纹相同：段内 `page_resets` 差值必须为 0。断页切点按**段外最佳断点历史**
   （`best` 下标/`best_size`，不在指纹内且不宜整份记录），段内断过页则回投余量与页最近贡献
   都可能变，缓存读值不可信（review19 P1）。

## 3. 回归锁（8 把，layout）

| 锁 | 钉住什么 |
|---|---|
| `tail_read_before_later_edit_is_reused` | 编辑段在读取段之前、且编辑只加 `\relax`（不产节点/不改状态）⇒ 尾指纹逐位不变，断言 `executed == 1`（只有被编辑段执行）——证明读取段**经指纹闸放行**，不是「碰巧有别的段复用」 |
| `tail_read_drift_executes_and_matches_full` | 改 `\vskip 3pt→7pt` ⇒ `\lastskip` 读取段必须因「指纹漂移」执行，且增量/全量逐位一致 |
| `page_last_kern_drift_rejects_kern_read_but_keeps_penalty_read` | 主列表被页构建器抽空后的 `\lastkern` 回读：改 `\kern 5pt→7pt` 拒读段；同一编辑下 `\lastpenalty` 读取段仍**复用**（闸不能宽到把无漂移读取也拒掉） |
| `page_last_penalty_drift_rejects_penalty_read` | `\penalty123→456` ⇒ `\lastpenalty` 读取段执行 |
| `page_goal_drift_rejects_tail_read` | 改 `\vsize` 令页目标不同但入口 `page_total`/尾节点相同（review18 P1-1 构造）⇒ 必须拒 |
| `tail_read_has_box_drift_executes` | 零尺寸 rule 令 `has_box` 翻转（空页丢弃 penalty vs 非空页尝试断页，review20 P1 构造）⇒ 必须拒 |
| `page_reset_rebuild_rejects_tail_read` | `\vsize` 收紧触发页目标整表重建（`feed_one` 清页路径，非 `fire_up`）⇒ 必须因「段内发生页重置」拒 |
| `tail_read_in_page_firing_segment_executes` | 段内真断页（`\vsize 18pt` 两行冲页）⇒ 尾部读取段保守执行 |

## 4. falsification（主控亲跑，两向）

- **宽松向**：把「指纹漂移」「段内页重置」两个拒绝臂临时置 `false` →
  `cargo test -p ntex-layout --lib -- tail_read page_last page_goal page_reset`
  **7 红 2 绿**（`page_goal_drift` / `page_last_kern` / `page_last_penalty` /
  `page_reset_rebuild` / `tail_read_drift` / `tail_read_has_box` /
  `tail_read_in_page_firing`；绿的是不依赖拒绝臂的 `tail_read_before_later_edit_is_reused`
  与同名无关用例）。还原后 379 全绿。
- **收紧向**：恢复刀前口径（触 `ASSEMBLY_READ_CS` 一律拒）→ 同一子集 **8 红**，含复用锁
  `tail_read_before_later_edit_is_reused`（`executed == 1` 断言落败）。
  即两向都被锁住：闸宽了漂移锁红、闸紧了复用锁红。

## 5. 量化（dev，同机同会话反事实对照）

同一份代码临时切换口径重编译（唯一变量 = 判据），两向各跑探针：

| 场景 | 编辑段 | 刀前口径（全保守） | 本刀 | 页数/内容 |
|---|---|---|---|---|
| 尾部读取合成文档（60 段，每段 `\the\lastskip`；改首段宏） | macro edit | executed=62 / reused=0，**0.88x**（比全量慢） | executed=4 / reused=58，**2.11x** | 相同 |
| 真实 `latex.fmt` 文档（41 段，节/列表；改正文段） | body edit | executed=13 / reused=12，6.58x | executed=13 / reused=12，**6.14x** | 相同 |

- 合成文档是本刀的直接收益面：复用率 0 → 94%（58/62），编辑耗时 49.9ms → 19.8ms。
- 真实 LaTeX 文档同形（6.14x vs 6.58x 为抖动区间）——它剩余的 6 段拒绝是**非尾部**装配读取
  （marks/`\pagetotal` 族），本刀按设计不动它们，也**无回退**。
- 录制期成本：`TailReads::capture` 每段一次（3 次小 Vec 分配），实测编译 988ms → 976ms（噪声内）。

## 6. 门禁（主控亲跑）

- `cargo test -p ntex-core --lib`：**628 全绿**；
  `cargo test -p ntex-layout --lib`：**379 全绿**（371 + 8 新锁）。
- `cargo clippy -p ntex-core -p ntex-layout --all-targets -- -D warnings`：0。
- `cargo fmt --all --check`：干净（WIP 原文未 fmt，收口统一过）。
- TRIP：`trip.tex --no-plain --dump` → **177B / 1 页 / 5 字体**；
  `tripos.tex --fmt trip.fmt --no-plain` → **750B / 12 页**，SHA-256
  `574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150` 与归档基线逐字节一致。
- 宏包回归：**13/13 PASS**（`scripts/pkg-regression.py`，负例 footmisc 亦符合预期）。

## 7. review 通道

- review18（Codex）：P1-1（页目标/拉伸/收缩/深度不在指纹）、P1-2（复用锁必须编辑读取段**之前**的段
  才能证明读取段经闸放行）、P2（`\lastkern`/`\lastpenalty`/`\vsize` 定向锁）→ 全部落码。
- review19（Codex）：P1（既有最佳断点不在指纹）→ `page_resets` 保守臂；P2（页侧 `prev_depth`
  只作加严，参数域由 `ValueState.params` 覆盖）→ 已在字段文档写明。Claude 通道 429（余额不足）。
- review20（Codex）：P1（`has_box` 与 insert 三表未入指纹）、P2（页目标收紧重建不计数）→ 全部落码。
- review21（CodeBuddy，只读）：结论 **可提交**，0 P0 / 0 P1，2 条 P2：
  P2-1 临时探针不得入库 → 三个 `tests/probe_*.rs` 已删；
  P2-2 诊断面只记保守命中 → 本轮补 `readdiag_note` 覆盖三类拒绝。
  Claude 通道本轮再 429（原始输出 `/tmp/review21-claude.log`），缺席事实在此登记。
- 主控独立复测（§4 两向 falsification + §6 全门禁）为提交依据。

## 8. 余项（下一刀候选）

1. **非尾部装配读取**仍保守（19 项）。真实 LaTeX 文档 6/41 段因此执行，最大一类是
   **marks 轮转**（`\firstmark`/`\botmark`/`\split*mark` 9 项）：marks 状态是「页重置时轮转」
   的派生量，若把页入口 marks 四元组纳入指纹（与 `page_resets` 同风格），可再放开一批。
2. `\lastbox` / `\unskip`/`\unpenalty`/`\unkern` 属**改写**而非纯读——放开需要同时保证主列表尾部
   节点可重建，与当前「注入缓存节点流」模型冲突，暂按保守登记。
3. 投机路径 `SPEC_BLACKLIST` 仍对这族原语全量 taint（M6 待办 4），与本刀增量闸不同步——
   已知不对称，登记在 KNOWN-SIMPLIFICATIONS。
4. `TailReads::capture` 对每段录制无条件调用，可在 `deps` 不触 `TAIL_READ_CS` 时跳过
   （当前实测无可测收益，未做）。
