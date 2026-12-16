# M5 阶段六第二十八刀战报 —— 同步态复用边界刷新免整份捕获 + 回滚点 layout 借用

- 日期：2026-12-17；开工 HEAD：`32c2a0a`（main，已推；`git fetch` 后无新提交）。
- 接手形态：上一轮（04:01 轮）遗留工作区 WIP（`incremental.rs` / `incremental_tests.rs` /
  `mod.rs` 三文件，未提交、无战报；上轮 max_iterations 截断）。本轮在其上清理 A/B
  诊断开关、修正阶段名、fmt、全门禁、独立只读 review 后提交。
- 性质：**纯性能刀**——语义与 HEAD 逐位一致（增量 DVI == 全量 DVI）。

## 1. 改动

- `crates/ntex-layout/src/typeset/incremental.rs`：
  - **回滚段借用**：`edit()` 开头原把 `bounds[start].rollback.layout` 整份克隆一次、再传
    `restore_full`（内部又 `clone` 一次）= 两次整份 `NodeBuilder` 深拷贝；改为先取
    `rp.exp`/`rp.vfs` 克隆、`exp.restore_to` 后直接借
    `bounds[start]...layout.restore_full(sink_builder(&mut self.expander))`
    （`bounds` 与 `expander` 互不相干字段，分字段借用；`LayoutBoundary` 本体留在
    `bounds[start]` 供后续 edit 复用）。
  - **同步态复用边界刷新免整份捕获**：新增
    `refresh_boundary_after_synced_reuse(at, exp_hint, marks)`；`verdict == Synced` 路径不再走
    `capture_boundary`（`side_effects()` 整份捕获 + 新建 `DocBoundary` + 释放旧边界/回滚点），
    而是：
    - 保留 `bounds[at].side`——前提：`Synced` 刚用 `restore_side_effects(side, true)` 把活 builder
      精确还原成该 `side`（`SideEffects` 66 字段捕获/恢复逐字段对称，review 独立核对）；
    - `marks` 面回写：`verdict == Synced && !restore_cached_marks` 时把注入后捕获的活 marks
      存入 `live_marks_boundary`，由新增 `MarksSnapshot::write_into_side(self, s)` 写进
      `doc.side`（12 个 marks 字段）；`restore_cached_marks == true` 时 marks 已从 `side` 恢复，
      无需回写；
    - 仍按回滚密度（`at % ROLLBACK_EVERY == 0 || at == segments.len()`）重建 `RollbackPoint`
      （`exp_hint` 同原语义、`LayoutBoundary::capture` + `vfs_snapshot`），覆盖旧回滚点；
      非密度边界断言无残留（防御回落 `capture_boundary`；边界缺失同样回落）。
  - 测试侧剖析插桩（全部 `#[cfg(test)]`）：`INCR_PHASES` 9→20 槽（`contrib clone` /
    `inject block` / `capture boundary` / `append node` / `seed params` / `append loop` /
    `restore side` / `marks capture+restore` / `vfs snapshot` / `finish doc` /
    `rollback restore`）、`APPEND_PROBE` 4 槽（append 内 prologue/feed/record main/bounds assign）；
    `incr_phase_report` 同步扩表；阶段名 `misc`→`append node` 修正。生产构建
    `#[cfg(not(test))] incr_timed!` 直通零开销。
- `crates/ntex-layout/src/typeset/incremental_tests.rs`：`NTEX_INCR_PROFILE` 门控的
  `incr_phase_reset/report` 接线（场景 A/B/Latex bench）。
- `crates/ntex-layout/src/typeset/mod.rs`：`NodeBuilder::append` 三处 `#[cfg(test)]` 计时
  （prologue / record main 后 / feed 前），配 `APPEND_PROBE`。

## 2. 实测收益（dev profile，`NTEX_INCR_PROFILE=1`，A/B 用临时 `NTEX_INCR_BOUNDARY_OLD=1`
   开关对照；开关已在提交前删除）

`bench_edit_paragraph_vs_full` 场景 A（169 段 / 21 页，改正文 1 段，复用 111/169、执行 2）：

| 项 | 旧（整份捕获） | 新（refresh） |
|---|---|---|
| 增量总耗时 | 12.62 ms（14.5x） | 12.34–12.36 ms（15.0–15.8x） |
| `phase side boundary` | 228 µs / 113 calls | 5.6 µs / 2 calls |
| `phase capture boundary` | 1.66 ms / 111 calls | 1.19 ms / 111 calls |
| 合计节省 | — | ~0.70 ms ≈ 改正文增量 **~5.6%** |

`bench_latex_fmt_edit_vs_full`（41 段 / 2 页，latex.fmt）：增量 94.4 ms（新）vs 95.3 ms（旧），
`capture boundary` 595 µs vs 629 µs；场景 B（改宏体，60/121 复用）全量 ~109 ms / 增量 ~53–55 ms
（2.0–2.1x），新旧差在噪声内。收益与注释记载的「~5–6%」一致。

## 3. 门禁原始输出（`/tmp/b28-gates.log`）

- `cargo fmt --all -- --check` → `FMT_EXIT=0`
- `cargo test -q -p ntex-core --lib` → `test result: ok. 639 passed; 0 failed; 3 ignored`
- `cargo test -q -p ntex-layout --lib` → `test result: ok. 430 passed; 0 failed; 4 ignored`
- `cargo clippy -q -p ntex-core -p ntex-layout --all-targets -- -D warnings` → `CLIPPY_EXIT=0`
- `cargo test -q -p ntex-layout --test incr_fuzz`（quick）→ `7 passed; 0 failed; 7 ignored`
- `cargo test -q -p ntex-layout --test incr_fuzz -- --ignored --test-threads=1`（deep）→
  `7 passed; 0 failed; 0 ignored; finished in 160.53s`
- TRIP（重建 `ntex-dvi`，`/tmp/b28run`，`--no-plain`）：
  - `trip.dvi` 177 字节 sha256 `3c4515d40506b71dd2ffab90734d37e13eedd2fe67ed641b879fcd8a790d040c`（同基线）
  - `tripos.dvi` 750 字节 sha256 `574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150`（同基线）
- 宏包回归（cp 覆盖 `target/debug/ntex-dvi`，跑后恢复 `docs/pkg-regression-baseline.md`）：
  `PASS 13/13（判定口径：ntex-dvi 写出 DVI 且 0 错）`；负例 footmisc PASS。

## 4. 独立 review（Codex，只读，结论 **可继续**，P0/P1/P2 无）

逐项核对通过：①`side_effects()`/`restore_side_effects(side, true)` 66 字段逐一对称
（`params`/`insert_regs`（mirror=true 才写）、`boxes` 同 Rc、marks 12 字段等）；②marks 回写
两条分支（`restore_cached_marks` true/false）一致；③refresh 与原 capture 等价性（回滚密度条件、
`exp_hint` 语义、残留回滚点防御分支、`Synced` 与 `OutputSynced` 为不同变体、中途点火回退先
`continue`、`checkpoint.rs:299` 恢复 expander 不触碰 sink）；④回滚段借用顺序保持原恢复顺序、
`restore_full` 仅依赖留在 `bounds[start]` 的快照；⑤MSRV 1.80 / panic 面 / cfg(test) 插桩
卫生通过。

非阻塞建议（本轮未改，登记观察）：
1. `append_probe_record` 与 `mod.rs` 计时在所有测试构建中执行（env 控制的是 reset/report 与
   `incr_timed!`），且 `append prologue` 含 `record main` 不可直接相加——测试口径说明待补；
2. `incremental.rs:824` 注释「每段必捕获」宜改「每段维护」（与 refresh 路径一致）；
3. 后续可补 refresh 专属回归锁（两种 marks 分支 × 稀疏/密集/末尾边界 × 再次编辑回滚）——
   当前由既有 430 项 layout 测试、连续编辑锁与 fuzz quick/deep 7 形状覆盖语义等价。

## 5. 结论与后续

- 同步态复用后段边界刷新免整份 `side_effects()` 捕获/`DocBoundary` 重装，回滚段回滚点 layout
  零额外克隆；改正文增量再省 ~5.6%（dev 15.0–15.8x）。语义零变化（全部既有锁 + fuzz 逐位一致）。
- 下一刀候选（按现剖析）：`contrib.clone()`（111 次 ~2.27 ms，占改正文 ~18%，第四刀曾测无收益
  但彼时形态不同，可按 SegCache 句柄共享重评估）、`misc`（append 内 feed/record 微项）、
  `inject block` 内 `restore_side_effects`（111 次 ~0.44 ms）；以及 review 建议 3 的 refresh
  回归锁。
