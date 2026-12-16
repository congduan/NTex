# M5 阶段六第二十四刀战报 —— 复用判定依赖闭包标志预计算 + 共享句柄采纳

- 日期：2026-12-16；开工 HEAD：`3899025`（main，已推；`git fetch` 后无新提交）。
- 接手形态：上一轮遗留工作区 WIP（`incremental.rs` / `incremental_tests.rs` / `speculate.rs`），
  无 `/tmp/blade24-report.md`；WIP 中残留一处反事实临时禁用行
  `if true { return Self::default(); }`（`/tmp/incr-good.rs` 保存了不含该行的同一份文件），
  主控按该副本还原后独立复测收口。未 commit / push / stash / checkout；所有 cargo 串行，
  统一 `CARGO_TARGET_DIR=/tmp/ntex-cron-target`，未跑全 workspace 测试（GUI crate 本机必红）。

## 1. 根因与目标

`IncrementalTypesetter::edit` 重放循环对每个复用段要做 4~5 次读依赖闭包遍历
（`deps_touch_cs`：从 `deps.read_cs` 出发沿当前宏体/`\let` 别名逐层遍历 + 逐名单
intern 查找；每次新建 3 个 `HashSet`）。实测（release，插入计时，基线 HEAD）：

- `reuse verdict` 0.688 ms / 112 calls（场景 A 增量 4.97 ms 的 ~16.5%）
- `restore_cached_marks` 闭包判定 0.147 ms / 111 calls
- LaTeX 基准「复用判定上下文深度比较」：回滚/重放会重建出内容相同但 `Rc` 代际不同的
  盒子寄存器文件，`BoxFile` 退回逐槽深比较整棵盒子树（~370µs/次，21 段判定共 12.8ms）。

本刀纯性能、语义逐段等价：

1. **`DepFlags` 六类标志**：段录制期算一次，存 `SegmentCache::deps_flags`，判定期读布尔。
   类别与判定处名单一一对应且从同名常量**派生**（不手抄名字）：
   `assembly_conservative = ASSEMBLY_READ_CS − TAIL_READ_CS − MARKS_READ_CS`、
   `assembly_tail = TAIL_READ_CS`、`assembly_marks = MARKS_READ_CS`、
   `marks_writer = MARKS_WRITER_CS`、`external_io_conservative = EXTERNAL_IO_CS − SHAREABLE_INPUT_CS`、
   `external_input = SHAREABLE_INPUT_CS`。`DepFlags::from_closure` 由 `DepClosure`
   （一次 BFS 遍历，口径与 `reads_touch_slots` 一致：`EqSlot::Primitive` 按原语**值**匹配、
   `EqSlot::Alias` 跟随、宏体递归、`\csname` → 六类全真）一次性分类。
2. **判定改读标志**：`reuse_verdict` / 重放循环 `restore_cached_marks` 的 marks 条件、
   `assembly_read_verdict` 早退、`external_io_verdict` 早退；命中拒收路径保留原诊断名单与
   理由字符串（`conservative_hits` 只在 `assembly_conservative` 命中分支才 `deps.clone()` 重算）。
   `external_io_verdict` 的 `conservative: Vec<&str>` 每调用分配挪进命中分支。
3. **`matches_live` / `adopt_matching_side_handles`**：`SideEffects` 内容判等后把 builder 的
   `box_state.boxes`（`BoxFile` 的 `Rc`）与 `page_state.insert_regs`（三根 `Rc` 向量）换成
   快照持有的同一份句柄，后续段判定回到 `ptr_eq` 快路；写侧一律 `boxes_mut()` /
   `InsertRegs::set_*` 的 `Rc::make_mut` 写时复制保护（不含任何直接 `&mut` 穿透）。

### 偏离原始简报的地方（理由）

原始简报 §3.3 要求 `deps_flags = pre_flags | post_flags`（pre∪post 取并）以兼容
`Synced` 路径的**非中性段**。实现改为：**只在段状态中性时录制 `Some(flags)`**（pre≈post
语义同一，post 态闭包即精确答案；计算点在 `\input` 文件词法依赖合并进 `deps` 之后），
**非中性段 `None`，判定期 `verdict_flags` 回退为按活 eqtb 现算闭包再分类**。

- 非中性段旧实现本来就是在判定期按活 eqtb 调 `deps_touch_cs`（`assembly_read_verdict` /
  marks 条件），回退路径与之逐段等价，不需要 pre∪post 的额外录制遍历（B 场景 61 个执行段，
  pre∪post 会把录制成本乘倍）。
- 中性段 `snapshot_states_equal` 比较 ValueState + 全部 eqtb 槽（`slots_semantically_equal`）
  + 输出可见控制态 ⇒ 段前/段后闭包（只依赖 eqtb 槽与 intern 映射）相同；`DepsCleared`
  路径下 `reads_touch_slots` 已证明闭包内无变化槽，故活闭包 == 录制闭包。
- 两处 `SegmentCache` 构造点（`execute_segment_with`、`speculate.rs::adopt_spec_result`）
  均满足 `Some ⇔ state_neutral`（守恒锁双向断言）。

## 2. 门禁原始输出

- `cargo fmt --all -- --check` → 无 diff（FMT_EXIT=0）。
- `cargo test -q -p ntex-core --lib` → `test result: ok. 629 passed; 0 failed; 3 ignored`
- `cargo test -q -p ntex-layout --lib` → `test result: ok. 419 passed; 0 failed; 4 ignored`
  （基线 418 + 新增守恒锁 1）。
- `cargo test -q -p ntex-layout --test incr_fuzz`（quick）→ `7 passed; 0 failed; 7 ignored`
- `cargo test -q -p ntex-layout --test incr_fuzz -- --ignored --test-threads=1`（deep）→
  `test result: ok. 7 passed; 0 failed; 0 ignored; 7 filtered out; finished in 158.89s`
  （**环境记录**：默认并行跑 deep 时 4~6 个用例在 17~57s 内 panic
  `failed to spawn thread: Os { code: 11, WouldBlock }` —— 2GB VM 线程创建上限（EAGAIN），
  与代码无关；串行 7/7 全绿，quick 并行亦全绿。非本刀引入，纯环境线程资源。）
- `cargo clippy -q -p ntex-core -p ntex-layout --all-targets -- -D warnings` → 0 告警。
- TRIP（本刀重建 ntex-dvi + `fixtures/trip/{trip.tex,tripos.tex,trip.tfm}`，`--no-plain`）：
  - `trip.dvi` 177 字节 sha256 `3c4515d40506b71dd2ffab90734d37e13eedd2fe67ed641b879fcd8a790d040c`（与基线逐字节相同）
  - `tripos.dvi` 750 字节 sha256 `574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150`（同）
- 宏包回归（先 `cp` 覆盖 `target/debug/ntex-dvi`，脚本跑完 `git checkout -- docs/pkg-regression-baseline.md`）：
  `PASS 13/13（判定口径：ntex-dvi 写出 DVI 且 0 错）`

## 3. 基准（release，同机；表内为多次实测）

| 指标 | 基线（简报实测，HEAD 3899025） | 本刀实测 | 目标 |
|---|---|---|---|
| A 改正文 1 段 增量 | 4.97 ms | 4.25 / 4.40 / 4.33 / 4.70 ms（中位 4.40，**-11.5%**） | ≤4.2 ms（-15%） |
| A 加速比 | 6.5x（6.5–6.8） | 7.7 / 7.3 / 7.4 / 7.0x（中位 7.3x） | ≥7.5x |
| A reused/executed | 111/169，执行 2 | **111/169，执行 2（不变）** | 不变 |
| B 改宏体段 增量 | 16.4 ms | 13.61 / 15.99 / 17.11 / 15.76 ms（中位 15.99，-2.5%） | ≤16.4 ms（不回归 >2%） |
| B reused/executed | 60/121，执行 61 | **60/121，执行 61（不变）** | 不变 |
| LaTeX 基准 增量 | 38.1 ms（7.04x，全量 267.8） | **30.4 ms**（-20%；全量 176.6，比值 5.81x） | ≥7.4x，复用不变 |
| LaTeX reused/executed | 21/41，执行 4 | **21/41，执行 4（不变）** | 不变 |

判读：绝对耗时均改善（A -11.5%、B -2.5%、LaTeX 增量 -20%），复用/执行分布逐项不变；
A 的 -15% / ≥7.5x 目标略差一点（本机负载波动大：同一构建 A 增量 4.25–4.70 ms、
全量 32.2–46.4 ms 波动 ±30%），比值在 6.6–7.7x 之间。LaTeX 比值 5.81x 低于基线 7.04x
是**分母同时变快**（全量 267.8 → 176.6 ms，机器负载差异）而非增量回归——增量绝对耗时
38.1 → 30.4 ms。bench 原始输出示例：

```
── 场景 A 改正文 1 段（169 段 / 21 页）───────────────
全量：    32.53 ms
增量：     4.25 ms  加速    7.7x  复用 111/169（执行 2）
── 场景 B 改宏体段（121 段 / 12 页）─────────────────
全量：    21.89 ms
增量：    13.61 ms  加速    1.6x  复用 60/121（执行 61，其中依赖失效重排 61）
--
初始 compile 280.1 ms；全量 176.6 ms；增量 30.4 ms；加速 5.81x 复用 21/41 执行 4
stats executed=4 reused=21 restarts=0 delta_captures=3
```

## 4. 回归锁与反事实

新增 1 把守恒锁 `deps_flags_match_dynamic_closure_every_category`
（`incremental_tests.rs`）：文档覆盖六类来源（普通正文空闭包 / 宏体间接 / `\let` 原语别名 /
装配读 `\the\pagetotal` / 尾读 `\the\lastskip` / marks 读 `\firstmark` / marks 写 `\mark` +
宏体间接 / 外部 I/O：`\input{gpart}` 与保守 `\write`）；`compile` 后逐段断言
`Some ⇔ state_neutral` 且 `f == DepFlags::from_closure(dep_closure(deps), 活 eqtb)`，
并集必须覆盖六类；再做一次中性正文 `edit`（触发复用 + 执行段重录）后重复断言，
最后与全新 `compile` 的 pages / page_counts / fonts 逐项对拍。
（review 非阻塞建议 #1 已采纳：注释注明「本文档 `\def`/`\let` 全在首段，正文段无宏定义，
故断言时活 eqtb 与中性段录制态语义一致；将来若正文段加 `\def` 需改按录制态取闭包」。）

反事实（亲跑，临时改动用完即还原为 `/tmp/incr-good.rs`）：

1. **关闭标志（`from_closure` 恒返回 `Self::default()`，即判定全部放行）**：
   `cargo test -q -p ntex-layout --lib typeset::incremental_tests` 共 **22 个用例红**——
   `deps_flags_match_dynamic_closure_every_category`、
   `marks_drift_does_not_reject_tail_only_read`、`marks_first_reuse_and_drift`、
   `marks_read_in_page_firing_segment_executes`、`marks_read_rejects_page_geometry_drift`、
   `page_goal_drift_rejects_tail_read`、`page_last_kern_drift_rejects_kern_read_but_keeps_penalty_read`、
   `page_last_penalty_drift_rejects_penalty_read`、`page_reset_rebuild_rejects_tail_read`、
   `tail_read_drift_executes_and_matches_full`、`tail_read_has_box_drift_executes`、
   `tail_read_in_page_firing_segment_executes`、`topmark_inherits_and_drift_is_rejected`、
   `segment_with_external_io_is_not_reused`、`input_contents_write_is_not_reused`、
   `input_file_change_invalidates_cached_segment`、`let_aliased_input_uses_read_fingerprint`、
   `let_aliased_primitive_is_not_reused`、`latex_output_routine_assembly_read_not_reused`、
   `latex_output_routine_indirect_assembly_read_not_reused`、
   `immediate_write_rollback_restores_vfs_bytes`、`write_then_input_rereads_after_write_edit`。
2. **恒走动态路径（`verdict_flags` 忽略缓存、每次现算）**：
   `cargo test -q -p ntex-layout --lib typeset::incremental_tests` →
   `test result: ok. 82 passed; 0 failed; 3 ignored`（应当绿——中性段标志精确、非中性回退等价）。

## 5. 独立 review

Codex CLI 额度尽（`~/.codex/sessions/2026/12/16/` 记录 "Your workspace is out of credits"），
Claude Code 本机配置 `unrecognized_model`（glm-5.3）不可用 → 按第二十三刀先例改用
CodeBuddy（守卫 `GUARD: settings.json model=hy4flash-free ✓`，只读纪律）独立 review，
结论：**可继续**，无阻塞项。逐项确认：分类与旧 `deps_touch_cs` 逐类一致；中性段缓存健全
（`DepsCleared` 下 `reads_touch_slots` 已证明闭包内无变化槽；`deps_flags` 计算在 `\input`
文件依赖合并之后；两构造点 `Some ⇔ neutral`；`verdict_flags` 调用顺序与旧实现一致）；
`matches_live` 句柄采纳的 CoW 安全性（`boxes_mut` / `set_count/dimen/skip` 全部 `Rc::make_mut`，
无直接 `&mut` 写）；MSRV 1.80 / 无 panic / 无调试残留 / 热路径无新增分配；`matches` 仍被
投机预过滤合法使用（非死码）。

非阻塞建议裁决：
1. 守恒锁 `dynf` 取自断言时活 eqtb 的前提 → **已采纳**，补注释说明（见 §4）。
2. `assembly_read_verdict` 拒收路径 `tail_pre.clone()` 略提前 → **保留**（纯冷路径，
   改动会让已 review 的代码再变动；不影响热路径与语义）。

主控独立复测：上述 §2 全部门禁 + §3 基准 + §4 反事实 + §5 review 后的单测复跑均为主控亲跑，
原始输出见 §2/§3；`docs/pkg-regression-baseline.md` 已 `git checkout --` 还原。

## 6. 结论与后续

- 复用判定热路径的闭包遍历开销已消除（判定期 O(1) 读布尔），盒子寄存器文件回滚/重放后
  `ptr_eq` 快路恢复；语义逐段等价由守恒锁 + fuzz（quick/deep 7/7）+ TRIP/宏包防回退锁锁定。
- 100x 目标口径不变（当前 release 改正文 7.0–7.7x / 改宏体 1.2–1.6x / LaTeX 文档 5.8–7.0x，
  视机器负载浮动）。
- 余项（见 plan.md §2 M5 阶段六待办）：`Expand(source, snapshot)` 纯函数化、寄存器/参数槽级
  归因、`.aux`/`.toc` 增量、内存 O(文档)。
