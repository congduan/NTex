# M5 阶段六第十八刀：段内 shipout 可见状态闸 + 增量编辑 fuzz 常驻

## 靶的来源

第十六/十七刀把「装配读取」按入口指纹放开后，复用率上来了，但随机编辑 fuzz
（新增的 `crates/ntex-layout/tests/incr_fuzz.rs`，seed `0x4E5458354D354631`）
立刻抓出两类**增量 ≠ 全量**的接缝，两者都是「复用只重跑页面装配、不重放段内
赋值」造成的：

1. **round 20（页标签漂移）**：段内有 `\count0` 自增，复用后页 4 标签 2 vs
   全量 3。页面盒树逐位相同——只有 `page_counts` 镜像（DVI bop 计数 / `[n]`
   转录 / marks 轮转的入口值）与全量不同。
2. **round 4（marks 页作用域）**：上游编辑把断页点推进 marks 读取段，段入口的
   marks 十二份 map 完全相同（本段尚未写/读），只有页累计几何漂移——旧门只比
   marks 半仍放行，`\firstmark` 把旧读值烘进页面（新页 firstmark 应归空）。

## 改动

- `SideEffects::ship_visible_eq`：只比 **shipout 可见**的三项——页号链镜像
  `page_counts`、`output_defined`、`in_output_group`。
- `SegmentCache::ship_writes`：段内是否改写上述状态（快照实差），外加 marks 的
  **显式写入**按词法依赖（`\mark`/`\marks`/`\vsplit`，含宏体间接）判定。
  `rotate_marks` 是页面装配的产物、注入期会重放，不计入。
- `reuse_verdict` 新增第一道闸：`ship_writes` 即拒绝复用（诊断标签
  `side effects changed in page-firing segment`，理由文案「段内改写 shipout
  可见页面状态」）。**不用整份 `side_neutral` 当闸**——`page_shipped`/`ship_seq`
  每次点火必变，那样会把所有点火段拒之门外，复用率塌掉。
- `assembly_read_verdict`：尾部指纹判等从 `reads_tail` 扩到
  `reads_tail || reads_marks`——marks 的可见性是页作用域的，页几何漂移会让
  段内断页点前移/后移，读取落到别的页；页几何判等 + 节点流相同 ⇒ 断页决策相同
  ⇒ marks 轮转相同。
- `speculate.rs`：投机段无「主线程录制时段前上下文」可比，`ship_writes`
  按 `page_resets > 0` 保守标记（有页重置即走执行路径）。

## 回归锁与反事实

- `ship_state_write_in_segment_rejects_reuse`：`\count0` 自增段 + 尾部编辑，
  增量与全量页面/页号链逐位一致，页号链段拒绝理由含「shipout 可见」。
  **反事实亲跑**：临时把闸短路（`false && cache.ship_writes`），本测试变红
  （页号链 2 vs 3），还原后绿。
- `marks_read_rejects_page_geometry_drift`：fuzz round 4 的 delta-shrunk 文档，
  marks 读取段按「主列表尾部/页累计量指纹漂移」重算，增量与全量逐位一致。
- `incr_fuzz::incr_edit_fuzz_quick`（24 轮，默认跑）与
  `incr_edit_fuzz_deep`（300 轮，`#[ignore]`，CI 显式 `--ignored` 跑）：
  每轮增量页/页号链/字体表 vs 全新 compile 逐位比较，每 8 轮再对拍
  `Typesetter::typeset_dvi` 全量引擎路径。可经 `NTEX_INCR_FUZZ_SEED` /
  `NTEX_INCR_FUZZ_ROUNDS` 换种子/加轮，`NTEX_INCR_FUZZ_DUMP` 落盘失败现场。

## CI 接线

`.github/workflows/ci.yml` 新增「增量编辑 fuzz（增量 vs 全量逐位，300 轮）」，
`timeout 900 cargo test -p ntex-layout --test incr_fuzz -- --ignored`——闭环
plan.md §2 M5 待办第 5 条「随机编辑模糊测试进 CI」。

## 量化

同类合成探针（42 段 marks 读取文档）在同机 dev 下仍为 1.92x 量级（本刀只加
拒绝臂，不放宽任何判据）；`ship_writes` 判据本身是三次快照字段比较 + 词法
闭包查询，仅执行段付一次，不在复用热路径上新增全量扫描。

## 门禁

core **628** / layout **386**（+4 ignored）全绿；clippy `-D warnings` 为零、
fmt 干净；TRIP 构造 177 字节/1 页/5 字体、TRIPOS 750 字节/12 页（SHA-256
`574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150` 与历史基线
逐字节相同）；宏包回归 13/13 PASS。
