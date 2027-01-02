# A1 跨页语义对齐 tex.web：longtable 续页与长脚注（compat-probes 3/3）

日期：2027-01-03

## 背景

compat 记分板（`docs/compat-baseline.md`）13/13 之后，跨页语义仍由 `fixtures/compat-probes/` 三个探针单独计量：

- `longtable-multipage`：`longtable` 跨页续页（`\endhead` 表头重复 + 数据行不得丢/重/错序）。此前 ctex-09 的 longtable 数据行静默丢失（旧记分板像素闸给假 PASS）。
- `footnote-multipage`：超长脚注跨页（内容不丢不重，残错 `Output routine didn't use all of \box255`）。
- `hyperlink-cross-page`：跨页链接矩形（2027-01-01 已收口）。

本轮将前两者的页构建器/输出例程语义按 tex.web 原文收口，三探针全绿。

## 改动摘要（`ntex-layout`）

### 1. `page.rs`：`page_contents` 三态（tex.web L19144-19196）

- `has_box: bool` → `PageContents::{Empty, InsertsOnly, BoxThere}`，顺序敏感（tex.web `page_contents<box_there` 比较）。
- `freeze_page_specs(s)` 明示冻结到 `box_there` 或 `inserts_only`：empty 上首盒/首规则走 `box_there`；inserts_only 上首盒**只置 `box_there` 不重冻页**（页目标已被 insert 扣减、修正胶水拉伸/收缩账已记）。
- 新增 `initialize_page_with_topskip`（tex.web L19509-19516）：`\topskip` 胶水按普通 glue 通路插入（`update_heights` 含 depth 补偿），页尾可断（`precedes_break`）时以加 topskip 前的页高做一次 `try_break(0,false)`，可触发 fire_up（此时盒/规则留贡献前端，胶水不回投）。
- Glue/Kern/Penalty 丢弃条件、`Ins` 首插冻结条件相应改为三态判定；inserts_only 页目标保持扣减后的值。

### 2. `page.rs`：fire_up 断点 penalty 改写（tex.web L19737-19741）

- `\outputpenalty` 记最佳断点值，同时把断点节点自身 penalty 改为 `inf_penalty`；归属判据用下标恒等 `best == Some(page.len())`（触发节点尚未入页、仍在 `contrib[0]` 时就地改写），不能按 penalty 值匹配（会在「断点是页内最后节点」时误改紧随其后的强制惩罚）。

### 3. `page.rs` + `sink.rs`：输出例程回投三段序（tex.web `resume_after_output` L19937-19953）

- `PageBuilder` 新增 `new_page_prefix`：fire_up 把 held-over insert 余量暂存为新页前缀（不再直接 splice 进 contrib）。
- `GroupKind::Output` 闭组时按 `prefix（heldover）→ 例程回投材料 → 贡献余料` 合并写回 `lists[0]`（旧实现 `extend` 追加，`\copy\LT@head\nobreak` 续页表头会掉到数据行之后）。
- 无输出例程（默认直通）时：`feed_one` 的 FireUp 分支立即把前缀回投 `contrib` 前端（排在 fire_up 余料之前），`feed_one` 入口保留兜底回投——否则收尾判据（页空 + 贡献无可冲材料）看不见前缀，末次出页后的余量静默丢失。
- dead-cycle 门限触发的默认输出（`sink/page.rs::default_output_routine`，不经过 `GroupKind::Output` 闭组）同样 `take_new_page_prefix()` 并 prepend 到主贡献列表前端。
- `insert_state()` 指纹计入前缀长度；`incremental.rs` `TailReads` 的 `has_box: bool` 改为 `page_contents: u8`（三态）；`take_new_page_prefix()` 供 sink 取走。

### 4. `sink.rs`：box255 恢复消费计数守卫

- `write_box` restore 分支只在旧值非 void（`old.is_some()`）时清 `output_consumed_count`：旧值 void 的恢复只是撤掉组内局部赋值，页已被例程合法消费（LaTeX `\@doclearpage` else 支 `\setbox\@cclv\vbox{\box\@cclv\vfil}`），清计数会把真消费抹掉。

### 5. `typeset/mod.rs`：快页馈送闸

- `NodeBuilder` 快路径（pagination && !defer_page_feed && mode==Vertical && lists.len()==1）加 `pending_pages.is_empty()`：`\unvbox` 逐节点回流时 fire_up 必须停手等输出例程。

### 回归测试（+5）

- `tests_box.rs::unvbox_pauses_page_feed_and_prepends_output_material`：12 行 vbox 跨 2 页、行不丢不重、续页 HEAD 在前。
- `tests_insert.rs::held_over_insert_remainder_precedes_output_returned_material`：三段序（held-over 余量 `C` 排在例程回投 `N` 之前）；去修复实测红（`NN` 排在 `CD` 前）。
- `tests_insert.rs::default_pass_through_reinjects_held_over_insert_remainder`：无 `\output` 直通路径末次出页余量回投（≥2 页）；去修复实测红（仅 1 页，余量丢失）。
- `tests_insert.rs::default_output_routine_reinjects_held_over_insert_remainder`：`\maxdeadcycles=0 \output={\relax}` 走 dead-cycle 默认输出路径同样回投余量（≥2 页）；去修复实测红（仅 1 页）。
- `tests_page.rs::inserts_only_page_keeps_reduced_pagegoal_for_first_box`：inserts_only 页首盒不重冻页目标（`\pagegoal = 89.88556pt = 100−10−7500/65536`，两种到达顺序一致）。
- 既有 `tests_insert.rs` / `tests_box.rs` 全部保持绿。

## 验收结果（主控亲跑）

- `cargo test -q -p ntex-core --lib` → **667 passed / 0 failed / 3 ignored**
- `cargo test -q -p ntex-layout --lib` → **462 passed / 0 failed / 4 ignored**
- `cargo clippy --workspace --exclude ntex-tauri --exclude ntex-studio --all-targets -- -D warnings` → 0
- `cargo fmt --all -- --check` → 干净
- `scripts/compat-scoreboard.py --skip-build --suite probes` → **3/3 PASS**（footnote-multipage 4 页/0 错/pix 7.0/text 1.0；longtable-multipage 2 页/0 错/pix 6.4/text 1.0；hyperlink-cross-page 2 页/0 错）
- `scripts/compat-scoreboard.py --skip-build --suite baseline` → **13/13 PASS**（文本 0.94–1.0，召回/精确 ≥0.932）
- `scripts/pkg-regression.py` → **13/13 PASS**（负例 footmisc PASS）
- TRIP 防回退：`trip.dvi` 177B（sha256 `3c4515d4…d040c`）/ `tripos.dvi` 750B 12 页 0 错（sha256 `574045fb…9c150`）

## Review 记录

- 第一轮 Codex 只读 review（全 WIP，`~/ntex-r36-review.log`）：**需先修** 1 项——回投材料越过 held-over insertions（三段序错位）；非阻塞 2 项（锁未覆盖 heldover / 两处过时注释）已一并处理。
- 第二轮 Codex 只读 review（三段序修复，`~/ntex-r37-review.log`）：**需先修** 1 项——默认直通路径收尾可能遗留 `new_page_prefix`（被本轮修复，附去修复必红回归锁）。
- 第三轮 Codex 只读 review（直通回投修复，`~/ntex-r37-review2.log`）：**需先修** 1 项——`output_defined=true` 且 dead-cycle 门限触发默认输出（`default_output_routine`）的路径不经过 `GroupKind::Output` 闭组，前缀同样可能遗留（已修复 + 回归锁）。
- 第四轮 Codex 只读 review（dead-cycle 默认输出回投修复，`~/ntex-r37-review3.log`）：**可继续**，无阻塞项。

## 登记残留（非阻塞）

- `initialize_page_with_topskip` 在 `w == 0` 时省略 topskip 节点，也不计非零 stretch/shrink（既有偏差，未改）。
- 非阻塞建议未做：非空前缀 + 例程回投**盒子**的组合锁；`docs/pkg-regression-baseline.md` 头部 HEAD 注明「+ 工作区改动」（基线文件由脚本生成，下一次门禁刷新后自然消化）。
