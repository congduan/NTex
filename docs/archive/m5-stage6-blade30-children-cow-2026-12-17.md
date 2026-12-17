# M5 阶段六第三十刀：`BoxNode.children` 共享化（`Rc<Vec<Node>>`）——增量复用三处深拷贝根除（2026-12-17）

HEAD `5e419bc` + 本刀。性质：**纯表示层性能刀，语义零变化**（全部 DVI 逐字节一致；
增量 DVI == 全量 DVI，fuzz quick/deep 7 形状逐位一致）。

## 1. 改动摘要（20 文件 +246/-98）

- `crates/ntex-layout/src/node.rs`：
  - `BoxNode.children: Vec<Node>` → `std::rc::Rc<Vec<Node>>`（`Debug/Clone/PartialEq` 仍
    derive；`PartialEq` 按内容比较，`Clone` 共享引用计数）。`new_hbox`/`new_vbox`/`hpack`/
    `vpack` 签名不变，构造处 `Rc::new(...)`。
  - `materialize_leaders` 新增 `has_leaders(&BoxNode)` 只读快查：子树无 `Node::Leaders`
    时直接返回，不重写 `children`。原因：旧实现每次 shipout 重建 `b.children`（`drain` +
    重新收集），children 共享后 `drain` 需 `Rc::make_mut`，在复用注入的行盒上触发整棵树
    CoW 深拷贝（首轮实测每页 2x 开销：inject block 4.4ms → 9.3ms、增量 12.75 → 16.90ms；
    加快路后 inject block 回落到 2.57ms）。递归范围与慢路径一致（只下降 `Node::Box`；遇
    `Leaders` 即命中）。
- 全仓机械适配：
  - 构造点 `children: Rc::new(...)`（ntex-layout 全量 + `ntex-dvi/src/lib.rs` +
    `ntex-backend/{src,tests}` + `examples/dump_page.rs`）。
  - 可变写入一律 `Rc::make_mut(&mut x.children)`：`typeset/math.rs`（3 处 insert/push）、
    `typeset/sink.rs`（`resolve_row_rule_dims`）、`typeset/paging.rs`（extend）、
    `node.rs::materialize_leaders`。
  - 按值取出 owned `Vec` 用 `Rc::unwrap_or_clone(...)`：`page.rs`（adjust splice、package）、
    `paging.rs`、`paragraph.rs`、`typeset/sink/boxes.rs`、`typeset/math.rs`。
  - 只读遍历改 `.iter()`；测试取 `Vec` 改 `.to_vec()` / `*top.children` 内容比较适配。
- `typeset/sink.rs::resolve_row_rule_dims`：先只读检查行内是否有 null 高深 `Rule`
  （`NULL_FLAG`），没有则不做 `make_mut`——普通表格行不再因这一遍扫描付 CoW 分离代价
  （review 非阻塞建议 3）。
- `typeset/incremental.rs`：`refresh_boundary_after_reuse` 的回滚点刷新补 `incr_timed!(6/17)`
  相位计时（test-only，与 `capture_boundary` 同口径；此前第二十九刀刷新路径的
  `LayoutBoundary::capture` / `vfs_snapshot` 未计入 `layout rollback` / `vfs snapshot` 相位）。
- 回归锁 5 把：
  - `node.rs`：`box_children_clone_shares_then_detaches_on_write`（克隆共享 `ptr_eq` +
    写后分离）、`materialize_leaders_keeps_shared_children_when_absent`（无 leaders 不
    触发 CoW / 共享句柄不分离）、`materialize_leaders_cow_detaches_shared_tree`（有
    leaders 时分离并展开 3 份、共享方保留原样）、
    `materialize_leaders_reaches_nested_box_and_preserves_shared_branch`（普通子盒内
    leaders 递归物化 + 外层共享快照不受污染）。
  - `incremental_tests.rs`：`shared_children_survive_two_reuse_injections`（26 段混合
    文档连续编辑第 4、5 段，两轮均复用；每轮输出 == 引擎全量 == 新管线）。

## 2. 语义等价性

唯一设计变化 = `BoxNode::clone()` 由深拷贝变共享 `Rc<Vec<Node>>`。所有 children 内容
写入必经 `Rc::make_mut`（`Rc` 不实现 `DerefMut`，直接写编译拒绝）：refcount>1 时克隆
分离、==1 时原地写；整表替换 `Rc::new`；所有权取出 `Rc::unwrap_or_clone`（唯一引用
移动、共享时克隆）。全仓无 `children` 的 `get_mut`/unsafe/内部可变性/指针身份依赖；
`children` 的 `Rc::ptr_eq` 仅新锁使用。`materialize_leaders` 快路返回时内容逐节点等价
（慢路径对无 leaders 子树是恒等变换）。

## 3. 实测（dev profile，`NTEX_INCR_PROFILE=1`，同机交替 A/B）

场景 A（169 段 / 21 页，改正文 1 段，复用 111/169、执行 2）：

| 项 | 前（HEAD `5e419bc`） | 后（本刀） |
|---|---|---|
| `phase contrib clone`（111 calls） | 2.19–2.43 ms | **0.175 ms** |
| `phase inject block`（111 calls） | 4.19–4.71 ms | **2.57 ms** |
| `phase append node`（1388 calls） | 3.29–3.55 ms | **1.72 ms** |
| `phase layout rollback`（15 calls） | 0.974 ms（12:10 before 采样） | **0.113 ms** |
| `phase rollback restore`（1 call） | 0.74–0.79 ms | **0.091 ms** |
| 场景 A 增量总耗时 | 12.31–13.20 ms（14.2–15.0x） | **6.60 ms（28.7x）** |
| 全量耗时（噪声大，非靶） | 179–188 ms | 179–190 ms |

场景 B（121 段 / 12 页，改宏体，复用 60/121）：增量 55.1–55.4 ms → 48.2–56.0 ms
（同量级，无回退）；复用/执行分布不变（60/61）。

首轮（无 `has_leaders` 快路）曾出现回归：inject block 4.42 → 9.25 ms、增量 12.75 →
16.90 ms（CoW 每页整树复制）；主控定位到 `materialize_leaders` 无条件重建 children 并
加只读快查后消除，上表为最终形态。

## 4. 独立 review（Codex 只读，结论 **可继续**，P0/P1/P2 无）

逐项核对通过：所有权/别名安全（全部写经 `make_mut`/整表替换；`unwrap_or_clone` 消费
已拥有句柄）；leaders 快路正确（与慢路径递归范围一致；Ins/Adjust/Discretionary 原实现
同样不进入，属既有范围）；`paging.rs` `take` 后重装安全；跨线程面未见阻塞（studio 在
UI 线程排版、tauri 不传节点；M6 Send 化需纳入该字段）；既有断言未弱化；`Rc::unwrap_or_clone`
自 Rust 1.76 稳定（MSRV 1.80 ✓）。

非阻塞建议处置：
1. 「补嵌套 leaders 共享锁」→ **已采纳**（新增 `materialize_leaders_reaches_nested_box_and_preserves_shared_branch`）。
2. 「增量锁可加含 leaders 的复用段」→ 登记为后续观察（当前由 node 幂测试 + 现有
   incremental/fuzz 锁覆盖；build_doc 全体依赖无 leaders 文档形状，改动会牵动既有页数断言）。
3. 「`resolve_row_rule_dims` 无 Rule 时也会 CoW」→ **已采纳**（null-rule 只读预检）。
4. 「`has_leaders` 注释不准确 / `page.rs` 注释过时」→ **已采纳**（两处文案修正）。

## 5. 门禁原始输出（当前树）

- `cargo fmt --all -- --check` → `fmt EXIT=0`
- `cargo test -q -p ntex-core --lib` → `test result: ok. 639 passed; 0 failed; 3 ignored`（13.81s）
- `cargo test -q -p ntex-layout --lib` → `test result: ok. 438 passed; 0 failed; 4 ignored`（25.59s，含新增 5 锁）
- `cargo clippy -q -p ntex-core -p ntex-layout --all-targets -- -D warnings` → `clippy EXIT=0`
- `cargo test -q -p ntex-layout --test incr_fuzz -- --test-threads=1`（quick）→
  `test result: ok. 7 passed; 0 failed; 7 ignored`（12.95s）
  （并行默认线程下首轮 3 例 `failed to spawn thread: Os { code: 11, WouldBlock }`——2GB VM
  线程 EAGAIN 环境噪声，串行重跑全绿）
- `cargo test -q -p ntex-layout --test incr_fuzz -- --ignored --test-threads=1`（deep）→
  `test result: ok. 7 passed; 0 failed; 0 ignored; 7 filtered out`（162.35s）
- `cargo check -q -p ntex-layout -p ntex-pdf -p ntex-dvi -p ntex-backend -p ntex-wasm` → 0
- `cargo test -q -p ntex-pdf -p ntex-dvi -p ntex-backend -p ntex-format -p ntex-io -p ntex-font --lib`
  → 6 crate 全绿（39 / 10 / 18 / 13 / 8 / 37 passed，0 failed）
- TRIP（重建 `ntex-dvi`，`/tmp/b29run`，`--no-plain`）：
  - `trip.dvi` 177 字节 sha256 `3c4515d40506b71dd2ffab90734d37e13eedd2fe67ed641b879fcd8a790d040c`
  - `tripos.dvi` 750 字节 sha256 `574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150`
- 宏包回归（cp 覆盖 `target/debug/ntex-dvi`，跑后恢复 `docs/pkg-regression-baseline.md`）：
  `PASS 13/13（判定口径：ntex-dvi 写出 DVI 且 0 错）`；负例 `footmisc PASS`。

## 6. 残留 / 后续候选

- `Node`/`BoxNode` 尺寸未变（`children` 由 24B Vec 变 8B Rc，`BoxNode` 可能缩小；未做
  size_of 断言假设）。下一刀候选（按现剖析 16:18 采样）：`append`/`inject block`
  （2.57 ms / 111 calls 仍占改正文 ~39%）、`boundary refresh` 0.29 ms、`expand run`
  2.85 ms（合法执行 2 段）、装配侧 O(文档) 的 `capture_boundary` 仍存在（OutputSynced / 执行段）。
- M6 Send 化时需把 `BoxNode.children` 的 `Rc` 一并迁 `Arc`。
- `has_leaders` 最坏 O(n·depth)（深层嵌套且 leaders 靠后时重复扫描），当前文档形状影响可忽略；
  后续可加性能样例。
