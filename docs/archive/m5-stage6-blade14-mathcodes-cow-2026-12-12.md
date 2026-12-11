# M5 阶段六第十四刀：`\mathcode`/`\delcode` 覆盖表迁 ValueState（Rc 写时复制）

- 日期：2026-12-12
- 起点：`a19cda1`（阶段六第十三刀）
- 性质：纯性能/结构刀，无引擎语义变更（零 DVI 影响）
- 形态：cron 前轮遗留 WIP（`SharedCodes` 半成品）→ 主控接管收口 + 独立 review

## 1. 根因与靶

段边界 `StateSnapshot::capture` 每执行段付一次全状态捕获。第十刀已把
`\fontdimen`/凸出量表迁入 `ValueState` 精确比较（Rc + `ptr_eq` 快路径）。剩余
**`\mathcode`/`\delcode` 覆盖表**仍走两条全量路径：

1. `runtime_digest()` 逐项哈希（LaTeX 文档 `fontmath.ltx` 给每个数学符号赋
   `\mathcode`，上百条时实测 ~48µs/段）；
2. `ValueExtras` 里再整表 `HashMap` 克隆一份（还原用真值）。

`\output` 文档每执行段都付这两份成本，且随表规模线性增长。

## 2. 改动

| 位置 | 改动 |
|---|---|
| `expand/mod.rs` | 新增 `SharedCodes`（`Rc<HashMap<u32,u32>>`）：`Clone` = 引用计数、写经 `Rc::make_mut`、`get/insert/remove/iter/len` 与 HashMap 同形；`PartialEq` = `ptr_eq \|\| 内容比较`。`Expander::mathcodes/delcodes` 改用 `SharedCodes`；两表迁入 `ValueState`（段边界捕获 = 引用计数 +1，O(1)）。 |
| `expand/mod.rs` | `runtime_digest()` 摘除两表逐项哈希（注释按新覆盖清单重写）。 |
| `expand/checkpoint.rs` | `ValueExtras` 删两表字段；`capture_checkpoint`/`restore_checkpoint` 改经 `cp.value`（还原 = `Rc::clone`，写侧 `make_mut` 自动分离）。`NTEX_CAP_DIAG` 分相插桩剥离。 |
| `expand/mod.rs` | `FmtState`（`.fmt` 快照）保持 owned `HashMap`：导出 `to_map()`、导入 `from_map()`。**`.fmt` 字节格式与 VERSION 均未动**。 |

## 3. 量化（dev profile，`capture_checkpoint` × 500 取均值）

方法：同一探针测试 `bench_capture_with_large_mathcodes`（新 `#[ignore]` 探针）
分别在 HEAD（`a19cda1` worktree）与本刀工作区跑。

| 场景 | 改动前 | 改动后 |
|---|---|---|
| 空表 | 51.48µs | 6.27µs |
| 3000 条 `\mathcode` | 566.12µs | 6.14µs |

- 捕获成本与表规模**解耦**（O(1)），大表场景 **90×**；空表 **8×**（削掉两次
  整表克隆 + 其余 digest 分相）。
- 41 段真 `latex.fmt` 场景的 edit-vs-full 基准（`bench_latex_fmt_edit_vs_full`）：
  全量 1205.3ms / 增量 110.7ms（10.89x，复用 21/41）；基线 1278.5/111.3（11.48x）
  ——**噪声内无回退**。真实文档 `\mathcode` 表仅百余条，本刀收益主要体现在
  捕获成本不再随表增长（expl3 intarray / 大量 `\DeclareMathSymbol` 场景）。

## 4. 回归锁

`ntex-core::expand::tests::mathcodes_delcodes_compared_exactly_outside_runtime_digest`：

1. `\mathcode`/`\delcode` 写入后 `runtime_digest()` **不变**（防回退到逐项哈希）；
2. 但 `value_state()` **必变**（防字段从比较面漏掉 = 缓存错复用）；
3. 捕获与活引擎 `shares_allocation` = true（O(1) 共享实证）；
4. 捕获后再写 `\mathcode`，快照仍保旧值（`make_mut` 隔离）；
5. 两份独立实例写入同值后内容判等（`ptr_eq` 只是快路径，深比较兜底）。

review 补锁两把（Codex 非阻塞建议，主控采纳）：

- `delcodes_share_and_isolate_on_write_like_mathcodes`：`\delcode` 单独锁共享 +
  写后隔离（此前后三段只覆盖 mathcodes，delcodes 的 `make_mut` 缺失抓不到）。
- `checkpoint_repeated_restore_keeps_mathcode_snapshot`：同一 `EngineCheckpoint`
  连续还原三次、中间穿插活引擎写入（触发 `make_mut` 分离），每次都必须回到
  捕获值——锁「检查点是不被后续写污染的不可变快照」这一前提。

**falsification（去修复必红，主控亲跑）**：把 `value_state()` 的
`mathcodes: self.mathcodes.clone()` 临时改成 `SharedCodes::from_map(...to_map())`
（模拟「捕获退回深拷贝」），两把共享锁**同时红**（`捕获必须共享 … 分配`）；
还原后 628 全绿。

## 5. 门禁（全部亲跑）

| 项 | 结果 |
|---|---|
| `cargo check -p ntex-core -p ntex-layout` | 通过 |
| `cargo test -p ntex-core --lib` | **628 passed** / 0 failed（+1 新锁 +2 review 补锁） |
| `cargo test -p ntex-layout --lib` | **371 passed** / 0 failed |
| `cargo clippy -p ntex-core -p ntex-layout --all-targets -- -D warnings` | 0 告警 |
| `cargo fmt --all -- --check` | 通过（rc=0，无输出） |
| TRIP 构造页 | `trip.tex --no-plain --dump` = **177B / 1 页**（1 bop） |
| tripos | **750B / 12 页**（12 bop），MD5 `92100387e70e2695eb267f28400091c1` 与基线逐字节一致 |
| 宏包回归 | **13/13 PASS**（负例 footmisc PASS） |
| 量化探针复测 | 空表 10.42µs / 3000 条 6.24µs——**成本与表规模解耦**复现（绝对值随机器负载浮动，形态不变） |
| `.fmt` | 格式未动（无 VERSION bump）；`FmtState` 出入仍 owned 拷贝 |

> 注：`/tmp/ntex-cron-target` 曾残留 baseline worktree（`/tmp/base14`）编译的
> `CARGO_MANIFEST_DIR`，致 `tests_wasm_clock` 一处 `src 目录应可读` 假红——
> `touch lib.rs` 强制重编后消失。**陈旧 target 跨 worktree 复用会烘死路径**，
> 见「已知坑」同类条。

## 6. Review

Codex（`gpt-6-sol`，`codex exec --sandbox danger-full-access`，只读纪律）六项定向审查：
CoW 语义（含 save.rs 组回滚 `insert/remove` 也在 `make_mut` 后）、比较面
（`state_matches`/`snapshot_states_equal`/`ChainDelta::capture` 均比完整体值状态，
无仅比 `runtime_digest` 的调用者）、还原语义（Rc 克隆 + `make_mut` 分离 ⇒ 可重复还原）、
`.fmt` 边界、MSRV/clippy/panic 面、测试锁有效性——**结论「可继续，阻塞清单：无」**。
两条非阻塞建议（delcodes 覆盖空隙、重复还原未直测）**已采纳落锁**（见 §4）。

## 7. 遗留与下一靶

- 阶段六待办剩余：`runtime_digest` 其余成分（`hyphenchars`/`skewchars` 小表
  ~ns 级、`parshape`/`penalty_arrays`/流状态）；`record_post` 恒真捕获；
  `\write` 流内容 / `\input` VFS 注入 / marks 语义仍保守闸；`.aux`/`.toc` 增量。
- 本刀不宣称真实文档加速比提升（41 段场景噪声内）——收益是捕获成本与
  `\mathcode` 表规模解耦 + `ValueExtras` 少两次整表克隆。
