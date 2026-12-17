# M5 阶段六第二十九刀战报 —— Synced/DepsCleared 复用边界统一原地刷新 + refresh 回归锁

- 日期：2026-12-17；开工 HEAD：`5bed42f`（main，已推；`git fetch` 后无新提交）。
- 接手形态：上一轮（08:00 轮）遗留工作区 WIP（`incremental.rs` / `incremental_tests.rs`
  两文件，未提交、无战报；Codex 实施报告 `/tmp/blade29-report.md` 在核心假设被
  证伪后止损，主控随后修正锁场景并跑完门禁，在 review 前中断）。本轮收口：
  Codex 只读 review（`可继续`）→ 采纳非阻塞建议 1（测试断言文案）→ 复跑
  定向锁/门禁确认 → 归档 + plan.md + 提交推送。
- 性质：**纯性能刀**——语义与 HEAD 逐位一致（增量 DVI == 全量 DVI）。

## 1. 改动

- `crates/ntex-layout/src/typeset/incremental.rs`：
  - `refresh_boundary_after_synced_reuse(at, exp_hint, marks)` 推广为
    `refresh_boundary_after_reuse(at, exp_hint, marks, keep_live_snapshot)`：
    - **Synced**（`keep_live_snapshot=false`）：与第二十八刀行为一致——保留
      `bounds[at].side`（`restore_side_effects(side, true)` 已把 66 字段活值还原
      等于该 side），只回写 `!restore_cached_marks` 分支的活 marks
      （`MarksSnapshot::write_into_side`，12 字段），按 `ROLLBACK_EVERY` 密度重建
      回滚点；防御分支（边界缺失 / 非密度边界残留 rollback）回落 `capture_boundary`。
    - **DepsCleared**（`keep_live_snapshot=true`）：在 `restore_side_effects(side, false)`
      之后（`mirror_snapshot=false` 保留活 `params` / 活 `insert_regs`），先读 builder
      再借 `bounds`，把 `doc.side.params` 与 `doc.side.insert_regs` 原地更新为活值；
      同样回写活 marks 并按密度重建回滚点。`OutputSynced` 仍走 `capture_boundary`
      （输出例程可能点火，活副作用权威）。
  - 调用点：`Synced`/`DepsCleared` 统一走刷新（新剖析相位 20 `boundary refresh`）；
    `OutputSynced` 仍 `incr_timed!(11, capture_boundary)`。
  - `live_marks_boundary` 保存放宽到两条通道（此前只在 `Synced` 保存）。
  - 测试侧 `#[cfg(test)]` 线程隔离 `BOUNDARY_REFRESH_PROBE`（默认 None/关闭）：
    `capture_boundary` 入口计数 + 刷新事件
    `(at, keep_live_snapshot, marks.is_some(), need_rollback)`；探针激活时刷新后
    断言 `doc.side == sink_builder(...).side_effects()`（逐字段完整捕获等值）。
  - 注释措辞：`每段必捕获`→`每段维护`（第二十八刀 review 建议 2）；`INCR_PHASES`
    20→21 槽、`NAMES` 同步加 `boundary refresh`。
- `crates/ntex-layout/src/typeset/incremental_tests.rs`：新增 refresh 回归锁 3 把
  - `blade29_deps_refresh_replaces_capture`（改宏体 → 未引用段 DepsCleared 刷新）；
  - `blade29_refresh_marks_branches_and_rollback`（Synced：两 marks 分支、稀疏/密度/
    末边界、刷新后两次编辑从重建回滚点重放）；
  - `blade29_refresh_keeps_live_params`（`\escapechar` 白名单参数编辑 → DepsCleared
    刷新保留活 params/insert_regs；二次编辑读参数输出；钩子逐字段等值）。

## 2. 等价性论证

复用注入块（`verdict != OutputSynced`）：`seed_params_for_injection(side, verdict==Synced)`
→ 注入缓存节点流 →（`!restore_cached_marks`）`live_marks = MarksSnapshot::capture(b)`
→ `restore_side_effects(side, verdict==Synced)` → `marks.restore_into(b)`。
`restore_side_effects(false)` 从 `side` 还原 66 字段，仅 `params` / `insert_regs`
保留活值（`mirror_snapshot` 只门控这两处）；注入不改这两面。故注入+还原后活状态
== `side` ⊕ `{params := 活, insert_regs := 活}` ⊕（若有）`{marks := live_marks}`；
旧 `capture_boundary` 的整份 `side_effects()` 捕获恰好同值。刷新即按此原地改写。
`OutputSynced` 与 `mid_segment_fire` 回退路径不受影响。

## 3. 简要实施波折（Codex 止损 + 主控改场景）

简报假设场景 A（169 段改正文）的 111 次 `capture boundary` 是 DepsCleared 整份捕获
——Codex 实测证伪：场景 A 全部走 **Synced**（111 refresh、0 DepsCleared），phase 11
的调用数此前混记了 Synced 刷新。Codex 按止损条款停止并留下报告；主控随后把测试
场景改成「宏体编辑 → 未引用段 DepsCleared」与「`\escapechar` 编辑 → DepsCleared」，
并把 `capture boundary` 计数与刷新分相位，3 把锁全绿、反事实（DepsCleared 改回
`capture_boundary`）2 红（deps / params 锁；marks 锁为 Synced 路径按设计不受影响，
review 建议 3 指出的正是这一点）。

## 4. 实测（dev profile，`NTEX_INCR_PROFILE=1`）

场景 A（169 段/21 页，改正文 1 段，复用 111/169、执行 2）：

| 项 | 前（HEAD） | 后 |
|---|---|---|
| `phase capture boundary` | 1.45 ms / 111 calls | 0 ns / 0 calls |
| `phase boundary refresh` | — | 1.33 ms / 111 calls |
| 增量总耗时 | 15.49 ms（12.2x） | 12.79 ms（20.5x） |

场景 B（121 段/12 页，改宏体，复用 60/121）：

| 项 | 前（HEAD） | 后 |
|---|---|---|
| `phase capture boundary` | 3.24 ms / 60 calls | 0 ns / 0 calls |
| `phase boundary refresh` | — | 2.40 ms / 60 calls |
| `phase layout rollback` | 2.16 ms / 16 calls | 0 ms / 0 calls（并入 refresh） |
| 增量总耗时 | 67.86 ms | 60.39 ms |

说明：全量编译耗时两次采样差大（场景 B 177.9 vs 110.0 ms，机器负载噪声，全量路径
不经过 refresh），比值不作为依据；可复现证据是相位调用数（DepsCleared 的完整捕获
从每次复用一次降为 0，回滚点 capture 仍在 refresh 内按密度执行）与锁断言。

## 5. 门禁原始输出（`/tmp/b29-gates.log`，HEAD 5bed42f+本刀 diff）

- `cargo fmt --all -- --check` → `FMT_EXIT=0`（文案修正后复跑仍 0）
- `cargo test -q -p ntex-core --lib` → `test result: ok. 639 passed; 0 failed; 3 ignored`
- `cargo test -q -p ntex-layout --lib` → `test result: ok. 433 passed; 0 failed; 4 ignored`
- `cargo clippy -q -p ntex-core -p ntex-layout --all-targets -- -D warnings` → `CLIPPY_EXIT=0`
- `cargo test -q -p ntex-layout --test incr_fuzz`（quick）→ `7 passed; 0 failed; 7 ignored`
- `cargo test -q -p ntex-layout --test incr_fuzz -- --ignored --test-threads=1`（deep）→
  `7 passed; 0 failed; 0 ignored; finished in 160.04s`
- TRIP（重建 `ntex-dvi`，`/tmp/b29run`，`--no-plain`）：
  - `trip.dvi` 177 字节 sha256 `3c4515d40506b71dd2ffab90734d37e13eedd2fe67ed641b879fcd8a790d040c`
  - `tripos.dvi` 750 字节 sha256 `574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150`
- 宏包回归（cp 覆盖 `target/debug/ntex-dvi`，跑后恢复 `docs/pkg-regression-baseline.md`）：
  `PASS 13/13（判定口径：ntex-dvi 写出 DVI 且 0 错）`；负例 footmisc PASS。
- 反事实（`/tmp/b29-counterfactual.log`）：DepsCleared 分支改回 `capture_boundary` →
  `blade29_deps_refresh_replaces_capture` / `blade29_refresh_keeps_live_params` 2 红；
  还原后 3 绿（`/tmp/b29-locks.log`）。

## 6. 独立 review（Codex，只读，结论 **可继续**，P0/P1/P2 无）

逐项核对通过：①`side_effects()`/`restore_side_effects()` 66 字段对称（仅
`params`/`insert_regs` 受 `mirror_snapshot` 门控，`vsize_live` 无条件恢复）；②
DepsCleared 活值读取时点（restore 之后、借 bounds 之前）正确，与完整捕获等价；
③回滚密度/末边界/残留回滚点防御/`exp_hint` 语义不变，OutputSynced 与
`mid_segment_fire` 不受影响；④marks 捕获时机与两分支一致；⑤探针默认关闭、线程
隔离、panic guard 清理、等值断言在改写前独立取值有效、既有断言未弱化、21 槽相位
名一致、MSRV 1.80 / clippy 卫生。

非阻塞建议处置：
1. `incremental_tests.rs:4504` 断言文案「末边界」实为 32=4×8 密度边界 → **已改文案**
   （`DepsCleared 密度边界（32=4×8）刷新`），并注明末段因读 escapechar 不满足复用、
   末边界由执行段完整捕获建立；
2. `blade29_refresh_keeps_live_params` 只改 escapechar，未制造活 `insert_regs` 与旧
   快照不同的场景 → 登记观察（当前由钩子逐字段等值断言 + 既有 insert 相关锁覆盖）；
3. 反事实红的是第 1、3 把锁（marks 锁为 Synced 路径），与本轮实测一致。

## 7. 结论与后续

`Synced`/`DepsCleared` 两条复用通道的段边界统一为原地刷新，免整份 `side_effects()`
捕获与 `DocBoundary` 重装（DepsCleared 的 60 次完整捕获清零）；补 3 把 refresh 回归锁
（含 marks 两分支、回滚点密度/末边界与二次编辑重放）。语义零变化（全部既有锁 +
fuzz quick/deep 7 形状逐位一致）。下一刀候选（按现剖析）：`contrib.clone()`
（2.36 ms / 111 次，占改正文 ~18%）、`inject block` 内 append/feed（~3–4 ms）、
`boundary refresh` 内 `LayoutBoundary::capture`（回滚点密度捕获）。
