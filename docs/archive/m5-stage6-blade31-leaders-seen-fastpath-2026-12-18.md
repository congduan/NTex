# M5 阶段六第三十一刀：页面装配/shipout 快路——`leaders_seen` 血缘单调标志 + 无 insert 页保留共享句柄（2026-12-18）

HEAD `2764052` + 本刀。性质：**纯性能刀，语义零变化**（DVI 逐字节一致；
增量路径 == 全量路径；fuzz quick/deep 7 形状逐位一致；TRIP 177B/750B SHA 不变）。

## 1. 改动摘要（7 文件 +212/-2）

- `crates/ntex-layout/src/typeset/mod.rs`：`NodeBuilder` 新增 `leaders_seen: bool`
  字段（初值 false），`append` 遇 `Node::Leaders` 置位。语义不变量：
  `leaders_seen == false` ⇒ 当前 builder 的 lists / page / shipped / pending_pages /
  box_state.boxes 均无 `Node::Leaders`。
- `crates/ntex-layout/src/typeset/paging.rs`：
  - `push_shipped` 仅当 `leaders_seen` 为真才调 `materialize_leaders`
    （无引导符文档的每页免一次页树扫描；有引导符时行为不变）。
  - `insert_accumulate` 无顶层 `Node::Ins` 时直接 `return p`（恒等变换，保留
    `children` 的 `Rc` 共享句柄，免去 `Rc::unwrap_or_clone` 在共享页树上的整表克隆）；
    `holdinginserts > 0` 提前返回分支保持优先。
- `crates/ntex-layout/src/typeset/incremental.rs`：`restore_full`（整体回滚）与
  `edit` 的 `mid_segment_fire`（段内输出例程点火回退）两处 builder 整体替换
  先保存活标志、覆盖后 OR（只增不减）；`SideEffects` 文档补 `leaders_seen`
  刻意不入快照的原因（由血缘单调性保证缓存材料安全）。
- `crates/ntex-layout/src/typeset/speculate.rs`：`SegSpecResult.leaders_seen` 从
  fork builder 取标志；`adopt_spec_result` 在逐节点注入前 OR 入主 builder
  （保证首次注入触发 shipout 时已知嵌套盒中的引导符）；拒绝的投机结果不合并。
- 回归锁 4 把：
  - `incremental_tests.rs::leaders_seen_stays_true_across_restore_full`
  - `incremental_tests.rs::insert_accumulate_no_insert_keeps_children_shared`
  - `incremental_tests.rs::leaders_materialized_even_after_reuse_injection`
  - `speculate_tests.rs::speculative_adopts_leaders_flag_from_fork`

## 2. 语义等价性

- 不变量来源：两处从 TeX 新增 `Node::Leaders` 的入口（`sink.rs` glue 臂与
  `sink/boxes.rs` fill 胶水臂）都经 `append` 先置位；`hpack`/`vpack`/盒寄存器
  copy/unbox/数学盒/alignment/paragraph/page 装配只搬运或包装已有材料，不从无
  引导符状态凭空生成。
- 单调性：整体回滚到更早边界保留 true（只多扫描、不漏物化）；投机采纳前 OR
  fork 标志；新 compile/install 的 builder 从 false 起步（缓存清空、血缘全新）。
- `insert_accumulate` 快路：无顶层 Ins 时旧循环 `moved` 为空、children 原序原建，
  是值上恒等变换；保留 Rc 只改共享关系，写入仍经 CoW。
- `materialize_leaders` 本体与 `has_leaders` 快查未改；`accept_page` 的
  `has_material` 扫描、`SideEffects` 66 字段镜像锁未改（`leaders_seen` 故意不在
  `side_effects()`/`restore_side_effects` 两处维护，文档已注明）。

## 3. 实测（dev profile，`NTEX_INCR_PROFILE=1`，同机前后对照）

场景 A（169 段 / 21 页，改正文 1 段，复用 111/169、执行 2）：

| 项 | 前（HEAD `2764052`） | 后（本刀） |
|---|---|---|
| `phase inject block`（111 calls） | 2.65 ms | **1.98–2.06 ms** |
| `phase append node`（1388 calls） | 1.74 ms | **1.10–1.18 ms** |
| `phase boundary refresh`（111 calls） | 0.34 ms | 0.29–0.31 ms |
| 场景 A 增量总耗时 | 6.50–6.75 ms（27.4–27.5x） | **5.49–6.22 ms（29.5–35.6x）** |

场景 B（121 段 / 12 页，改宏体，复用 60/121）：增量 46.85–47.04 ms → 44.07–46.90 ms
（同量级，无回退）；复用/执行分布不变（60/61）。

全量耗时噪声大（170–222 ms），比值仅供参考；相位于调用次数不变下的下降更稳。

## 4. 独立 review（Codex 只读，结论 **可继续**，P0/P1/P2 无）

逐项核查通过：不变量完备性（无旁路生成 Leaders）、回滚/投机/刷新各 builder 整体
替换点均正确 OR/清零、无 Ins 快路语义等价、三把测试有效、MSRV 1.80/clippy/无
unsafe/注释一致。

非阻塞建议处置：

1. 「补投机采纳专锁」→ **已采纳并加固**。首版用例多页长段落，反事实实测**仍绿**：
   引导符段因页内 shipout 改变 `ship_seq/page_shipped` 或行数与窗口起点
   `last_par_line` 不符被投机拒绝 → 顺序回退 `append` 提前置位标志，删 OR 不失锁。
   现版改为单页 `\vsize 1200pt` + 单行段落，首段 `warmup` 吸收 `last_par_line`
   过渡（必然被拒、不含 leaders），其后引导符段真走采纳路径；并加
   `spec_rejected ≤ 1` 防退化断言。反事实（删 `b.leaders_seen |= spec_leaders`）
   实测红：`引导符投机 vs 顺序: 第 0 页节点流不一致`（投机页残留 `Leaders`，
   顺序页已是 Rules）。**教训：反事实必须实跑——绿锁不证明锁有效**。
2. 「补 `mid_segment_fire` 专锁」→ 未落（构造段内 `\output` 点火回退分支成本高），
   登记为后续候选；该处改动为「保存/OR」两行，语义与 `restore_full` 同构。
3. 「`SideEffects` 说明补 `leaders_seen` 例外」→ **已采纳**。
   另：reuse 注入含引导符段走复用不重算的断言（`last_rejects[leaders_seg]` 为
   `None` + 缓存贡献仍含引导符）已在 `leaders_materialized_even_after_reuse_injection`
   中并已跑过反事实。

## 5. 门禁原始输出（当前树）

- `cargo fmt --all -- --check` → `fmt EXIT=0`
- `cargo test -q -p ntex-core --lib` → `test result: ok. 639 passed; 0 failed; 3 ignored`（11.90s）
- `cargo test -q -p ntex-layout --lib` → `test result: ok. 442 passed; 0 failed; 4 ignored`（30.86s，含新增 4 锁）
- `cargo clippy -q -p ntex-core -p ntex-layout --all-targets -- -D warnings` → `clippy EXIT=0`
- `cargo test -q -p ntex-layout --test incr_fuzz -- --test-threads=1`（quick）→
  `test result: ok. 7 passed; 0 failed; 7 ignored`（12.55s）
- `cargo test -q -p ntex-layout --test incr_fuzz -- --ignored --test-threads=1`（deep）→
  `test result: ok. 7 passed; 0 failed; 0 ignored; 7 filtered out`（159.83s）
  （并行默认线程下前一轮曾 2 例 `failed to spawn thread: Os { code: 11, WouldBlock }`
  ——2GB VM 线程 EAGAIN 环境噪声，串行全绿）
- `cargo build -q -p ntex-dvi` → 0
- TRIP（`/tmp/b29run`，`--no-plain`）：
  - `trip.dvi` 177 字节 sha256 `3c4515d40506b71dd2ffab90734d37e13eedd2fe67ed641b879fcd8a790d040c`
  - `tripos.dvi` 750 字节 sha256 `574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150`
- 宏包回归（`~/.venvs/pixtools/bin/python scripts/pkg-regression.py`）：
  `PASS 13/13（判定口径：ntex-dvi 写出 DVI 且 0 错）`；负例 `footmisc PASS`；
  跑后已恢复 `docs/pkg-regression-baseline.md`。

## 6. 残留 / 观察

- `mid_segment_fire` 分支（段内输出例程点火回退）无定向回归锁；建议后续与
  `\output` 文档形状的投机锁一并补。
- 观察（非本刀改动）：`SideEffects` 含 `last_par_line` 与 `space_factor`，投机
  neutral 判定要求段后行数与窗口起点一致（段落行数不同即被拒并退顺序执行）。
  这限制了 plain 多段落文档的投机采纳率，是 M6 真并行前的既有行为，值得单独立项
  评估是否应把 `last_par_line` 从副作用判等中剔除（本刀只按此事实设计测试）。
- 下一刀候选（按剖析）：`append`/`inject block` 仍占改正文增量大头
  （2.06 ms / 1.18 ms per 111/1388 calls）；`expand run` 2.85 ms（合法 2 段）。
