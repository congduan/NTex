# M5 阶段六第十七刀：marks 族读取指纹闸

## 靶与改动

`ASSEMBLY_READ_CS` 的 24 项里，尾部 5 项已于第十六刀按入口指纹判等；
marks 12 项仍一律拒绝。现将 `MARKS_READ_CS` 单列为纯读子集，
`TailReads` 增加十二份 marks map（文本与 token）的 `MarksSnapshot`，
尾部与 marks 两半独立比较。装配余集由全集实时减去两个子集得到，保守项 7 项。
入口 marks 漂移、尾部漂移、段内页重置各有独立拒绝诊断。

核查 `page.rs`：两处 `rotate_marks` 都在 `feed_one` 返回页面后调用；
`fire_up` 返回页面前调用 `start_new_page`，故真断页会增加 `page_resets`。
页目标收紧也增加该计数，marks 读取在这种重建段保守执行。

走读证伪了原简报的一个前提：`marks_split_*` 并非恒空。
`typeset/sink/boxes.rs` 的 `vsplit` 会清空并写入 split first/bot map，
因此指纹保留全部六对 map，写入段也纳入入口漂移保护。

两页 `\topmark` 回归锁还揭示一处接缝：非读取断页段复用时，
`restore_side_effects` 会用旧段后快照覆盖活 marks，令后续读取段看不到漂移。
现对入口 marks 漂移且该段写入 marks / `vsplit` 或发生页重置的段执行重算；
动态控制序列也按潜在写入处理；其余复用段在恢复副作用后保留注入后活 marks。
这样 `\topmark` 继承值能沿段链传播。

## 回归锁与反事实

- `marks_first_reuse_and_drift`：无关编辑后读取段只复用（`executed=1`），
  改 A→B 后拒绝理由点名 marks 漂移且节点流逐位一致。
- `marks_read_in_page_firing_segment_executes`：真断页段含 mark + 读取，拒绝理由含页重置。
- `topmark_inherits_and_drift_is_rejected`：第二页承接上一页 bot；无关编辑复用，
  改上一页 mark 后读段重算、与全量逐位一致。
- `marks_read_subsets_are_closed`：两个纯读子集都在全集，余集非空。
- `marks_drift_does_not_reject_tail_only_read`：marks 漂移时纯尾部读取段仍复用，
  随后 marks 读取段按漂移重算，页面逐位一致。

测试中同时放直接 `\firstmark` / `\topmark` 与简报要求的 `\the` 形式：
当前引擎下 `\the\firstmark` 渲染 `0`，直接形式才使 A→B 体现在页面字形里。
这令关掉漂移拒绝臂时，节点流一致性断言也会红。

反事实亲跑：临时关 marks 漂移臂，`marks_first_reuse_and_drift` 红（页面 A≠B）；
恢复 marks 全保守，复用锁红（执行 2 段，期望 1）。两处临时改动均已还原。

## 量化

`bench_marks_read_edit_vs_full`：42 段（导言 + Seed + 40 个含 `\mark` 与
`\firstmark` 读取的段），只改 Seed 段追加 `\relax`。同机 dev、5 次中位数，
唯一实现变量为 marks 读取闸；每轮增量结果与全量页面/字体逐位比较。

| 口径 | executed / reused | 全量 | 编辑 | edit-vs-full |
|---|---:|---:|---:|---:|
| marks 全保守 | 41 / 1 | 17,740 µs | 20,798 µs | 0.85x |
| 入口指纹闸 | 1 / 41 | 18,047 µs | 9,398 µs | 1.92x |

全量编译时间差约 2%，属于这组短时探针的噪声；编辑中位数下降约 54%。

## 门禁

core 628 / layout 384 全绿；clippy `-D warnings` 为零、fmt 干净；
TRIP 177 字节/1 页/5 字体，TRIPOS 750 字节/12 页，SHA-256
`574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150`。
宏包回归 13/13 与 footmisc 负例通过。原始输出行见本刀交付回报。
