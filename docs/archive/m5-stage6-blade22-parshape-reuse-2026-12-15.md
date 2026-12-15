# M5 阶段六第二十二刀战报 —— parshape 文档段复用恢复

- 日期：2026-12-15
- 开工 HEAD：`9dc3301`（第二十一刀）；仅工作区修改，未 commit / push / stash / checkout / restore。
- 实施：Codex（第一轮实现 + 修复轮）；独立 review：Codex（第一轮 P1 需先修）；
  主控验收、修复落码与独立复测见 §6。

## 1. 根因与修法

移除 `IncrementalTypesetter.parshape_doc` 的字段、初始化、compile 扫描和 edit 整篇拒绝分支。
保留 `SideEffects.parshape/parshape_stack` 捕获还原、runtime_digest 与既有逐段复用闸，
没有弱化任何正确性判据，也没有新增依赖。

**简报假设被实测部分推翻：不能只删闸。** 初次短路后，原 parshape 单测页树与页标签
通过，仅旧 `reused == 0` 期望红（实际 22）；但 E quick/deep 都在默认种子第 0 轮
`op=4 / seg=4` 发生真实页树差异，4 页对 4 页、首差页 0。
临时递归比较节点，首差落在 `p0/46`：增量为零胶水，全量为 `halign` 首行。

定位到 `CoreSink::group_end` 的 `GroupKind::Align`：`align_fin` 产生行盒后，直接
`outer.extend(nodes)`，只登记 insert 类，绕过 `record_main` 贡献录制。同步复用该段
即丢整表；这不是 parshape 摘要漏维。曾临时在同步快路前比较 parshape 两字段，
仍同样红，故撤掉该无效探针。最终把批量入口的 insert 类登记改为逐节点
`record_main_node`：它同时完成原来的 insert 类登记、主列表贡献录制，
嵌套列表不录为主贡献；全量节点拼入方式不变。**后续两轮 review 修复**再补齐了
core `\parshape` 组级保存/恢复、builder 恢复时序与对齐单元静默组栈（详见 §6），
最终实现不限于删除闸与录制修复。

修复录制后 E quick 24 轮、deep 三个种子各 300 轮通过。两个替换种子为
`0x1234_5678_9abc_def0`、`0x0fed_cba9_8765_4321`；现有 env_seed 仅接受十进制，
命令分别使用等值 `1311768467463790320`、`1147797409030816545`，没有改种子解析器。
初始失败、诊断、修后输出分别保留，未把初始红灯描述成全绿。

## 2. 通道证据与步骤 1 原始输出

页树 oracle 为独立新建 `IncrementalTypesetter::with_tfm_paginated().compile(expected)`，
pages 逐位比较与 page_counts 同时检查；E 还比较字体，每 8 轮对拍
`Typesetter::typeset_dvi` 全量入口。TRIP 使用本刀重建二进制和已知 SHA 基线。

### 仅短路文档级闸：cargo test -q -p ntex-layout --lib parshape

```text

running 2 tests
. 1/2
typeset::incremental_tests::parshape_doc_edit_replays_and_matches_fresh --- FAILED

failures:

---- typeset::incremental_tests::parshape_doc_edit_replays_and_matches_fresh stdout ----

thread 'typeset::incremental_tests::parshape_doc_edit_replays_and_matches_fresh' (1990076) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:2935:9:
assertion `left == right` failed: 含 parshape 文档应保守整篇重放
  left: 22
 right: 0
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    typeset::incremental_tests::parshape_doc_edit_replays_and_matches_fresh

test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 407 filtered out; finished in 0.11s

error: test failed, to rerun pass `-p ntex-layout --lib`
```

### 仅短路文档级闸：E quick（--nocapture）

```text

running 2 tests
i
thread 'incr_shape_e_quick' (1990740) panicked at crates/ntex-layout/tests/incr_fuzz.rs:719:9:
E round=0 op=4 seg=4 seed=5644233218953922097: 增量 != 全量（页数 4 vs 4）; first differing page=Some(0); stats=IncrementalStats { executed: 3, reused: 23, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 3, delta_realigns: 0 }; rejects=[None, None, None, None, Some("被编辑段（必算）"), Some("值状态变化（寄存器/参数/catcode/编码表/流，未做槽级归因）"), None, None, None, None, Some("主列表垂直上下文漂移（段首行间胶水按旧深度烘焙）"), None, None, None, None, None, None, None, None, None, None, None, None, None, None, None]; old="Efuzz 3 \\parshape 2 20pt 260pt 40pt 220pt\nFuzz width keeps editing lines breakpoint height checkpoint segment reassembles boxes. the paragraph retypesets glue measure engine boundary affected penalty width. checkpoint segment reassembles boxes depth each only pages baseline the. boundary affected penalty width keeps editing lines breakpoint height checkpoint. \n\n"; new="Efuzz 3 \\parshape 2 24pt 250pt 44pt 210pt\nFuzz width keeps editing lines breakpoint height checkpoint segment reassembles boxes. the paragraph retypesets glue measure engine boundary affected penalty width. checkpoint segment reassembles boxes depth each only pages baseline the. boundary affected penalty width keeps editing lines breakpoint height checkpoint. \n\n"
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
 1/2
incr_shape_e_quick --- FAILED

failures:

failures:
    incr_shape_e_quick

test result: FAILED. 0 passed; 1 failed; 1 ignored; 0 measured; 10 filtered out; finished in 0.10s

error: test failed, to rerun pass `-p ntex-layout --test incr_fuzz`
```

### 仅短路文档级闸：E deep（--ignored --test-threads=1）

```text

running 1 test
incr_shape_e_deep --- FAILED

failures:

---- incr_shape_e_deep stdout ----

thread 'incr_shape_e_deep' (1990803) panicked at crates/ntex-layout/tests/incr_fuzz.rs:719:9:
E round=0 op=4 seg=4 seed=5644233218953922097: 增量 != 全量（页数 4 vs 4）; first differing page=Some(0); stats=IncrementalStats { executed: 3, reused: 23, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 3, delta_realigns: 0 }; rejects=[None, None, None, None, Some("被编辑段（必算）"), Some("值状态变化（寄存器/参数/catcode/编码表/流，未做槽级归因）"), None, None, None, None, Some("主列表垂直上下文漂移（段首行间胶水按旧深度烘焙）"), None, None, None, None, None, None, None, None, None, None, None, None, None, None, None]; old="Efuzz 3 \\parshape 2 20pt 260pt 40pt 220pt\nFuzz width keeps editing lines breakpoint height checkpoint segment reassembles boxes. the paragraph retypesets glue measure engine boundary affected penalty width. checkpoint segment reassembles boxes depth each only pages baseline the. boundary affected penalty width keeps editing lines breakpoint height checkpoint. \n\n"; new="Efuzz 3 \\parshape 2 24pt 250pt 44pt 210pt\nFuzz width keeps editing lines breakpoint height checkpoint segment reassembles boxes. the paragraph retypesets glue measure engine boundary affected penalty width. checkpoint segment reassembles boxes depth each only pages baseline the. boundary affected penalty width keeps editing lines breakpoint height checkpoint. \n\n"
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    incr_shape_e_deep

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 11 filtered out; finished in 0.13s

error: test failed, to rerun pass `-p ntex-layout --test incr_fuzz`
```

### 无效诊断探针：同步快路前额外比较 parshape（已撤除）

```text

running 2 tests
i
thread 'incr_shape_e_quick' (1991579) panicked at crates/ntex-layout/tests/incr_fuzz.rs:719:9:
E round=0 op=4 seg=4 seed=5644233218953922097: 增量 != 全量（页数 4 vs 4）; first differing page=Some(0); stats=IncrementalStats { executed: 3, reused: 23, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 3, delta_realigns: 0 }; rejects=[None, None, None, None, Some("被编辑段（必算）"), Some("段入口 parshape 偏离录制状态"), None, None, None, None, Some("主列表垂直上下文漂移（段首行间胶水按旧深度烘焙）"), None, None, None, None, None, None, None, None, None, None, None, None, None, None, None]; old="Efuzz 3 \\parshape 2 20pt 260pt 40pt 220pt\nFuzz width keeps editing lines breakpoint height checkpoint segment reassembles boxes. the paragraph retypesets glue measure engine boundary affected penalty width. checkpoint segment reassembles boxes depth each only pages baseline the. boundary affected penalty width keeps editing lines breakpoint height checkpoint. \n\n"; new="Efuzz 3 \\parshape 2 24pt 250pt 44pt 210pt\nFuzz width keeps editing lines breakpoint height checkpoint segment reassembles boxes. the paragraph retypesets glue measure engine boundary affected penalty width. checkpoint segment reassembles boxes depth each only pages baseline the. boundary affected penalty width keeps editing lines breakpoint height checkpoint. \n\n"
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
 1/2
incr_shape_e_quick --- FAILED

failures:

failures:
    incr_shape_e_quick

test result: FAILED. 0 passed; 1 failed; 1 ignored; 0 measured; 10 filtered out; finished in 0.11s

error: test failed, to rerun pass `-p ntex-layout --test incr_fuzz`
```

### 临时递归页树诊断（已撤除）

```text

running 1 test
DIFF p0: dims (19660800, 20971520, 0, 0) vs (19660800, 20971520, 0, 0); children 106 vs 101
DIFF p0/46: Glue { name: None, width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 } vs Box(BoxNode { kind: HBox, width: 9386224, height: 455111, depth: 127431, shift: 0, children: [Glue { name: None, width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }, Box(BoxNode { kind: HBox, width: 5180991, height: 455111, depth: 0, shift: 0, children: [Char { font: FontId(1), charcode: 69, width: 446010, height: 447828, depth: 0 }, Char { font: FontId(1), charcode: 102, width: 200250, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 117, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 122, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 122, width: 291271, height: 282168, depth: 0 }, Glue { name: None, width: 218453, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 114, width: 256683, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 119, width: 473316, height: 282168, depth: 0 }, Glue { name: None, width: 218453, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 48, width: 327681, height: 422343, depth: 0 }, Glue { name: None, width: 218453, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 99, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Glue { name: None, width: 218453, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 97, width: 327681, height: 282168, depth: 0 }, Glue { name: None, width: 218453, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Glue { name: None, width: 0, stretch: 65536, shrink: 0, stretch_order: 1, shrink_order: 1 }] }), Glue { name: None, width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }, Box(BoxNode { kind: HBox, width: 4205233, height: 455111, depth: 127431, shift: 0, children: [Glue { name: None, width: 1507332, stretch: 65536, shrink: 0, stretch_order: 1, shrink_order: 1 }, Char { font: FontId(1), charcode: 99, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Glue { name: None, width: 218453, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 107, width: 345886, height: 455111, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 112, width: 364090, height: 282168, depth: 127431 }, Char { font: FontId(1), charcode: 115, width: 258503, height: 282168, depth: 0 }] }), Glue { name: None, width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }] })

thread 'incr_shape_e_quick' (1992247) panicked at crates/ntex-layout/tests/incr_fuzz.rs:732:9:
E round=0 op=4 seg=4 seed=5644233218953922097: 增量 != 全量（页数 4 vs 4）; first differing page=Some(0); stats=IncrementalStats { executed: 3, reused: 23, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 3, delta_realigns: 0 }; rejects=[None, None, None, None, Some("被编辑段（必算）"), Some("段入口 parshape 偏离录制状态"), None, None, None, None, Some("主列表垂直上下文漂移（段首行间胶水按旧深度烘焙）"), None, None, None, None, None, None, None, None, None, None, None, None, None, None, None]; old="Efuzz 3 \\parshape 2 20pt 260pt 40pt 220pt\nFuzz width keeps editing lines breakpoint height checkpoint segment reassembles boxes. the paragraph retypesets glue measure engine boundary affected penalty width. checkpoint segment reassembles boxes depth each only pages baseline the. boundary affected penalty width keeps editing lines breakpoint height checkpoint. \n\n"; new="Efuzz 3 \\parshape 2 24pt 250pt 44pt 210pt\nFuzz width keeps editing lines breakpoint height checkpoint segment reassembles boxes. the paragraph retypesets glue measure engine boundary affected penalty width. checkpoint segment reassembles boxes depth each only pages baseline the. boundary affected penalty width keeps editing lines breakpoint height checkpoint. \n\n"
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
incr_shape_e_quick --- FAILED

failures:

failures:
    incr_shape_e_quick

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 11 filtered out; finished in 0.11s

error: test failed, to rerun pass `-p ntex-layout --test incr_fuzz`
```

### 补齐对齐贡献录制：E quick

```text

running 2 tests
iincr fuzz E: seed=5644233218953922097 rounds=24 deep=false
.
test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 10 filtered out; finished in 1.58s
```

### 补齐录制：E deep 默认种子，300 轮

```text

running 1 test
incr fuzz E: seed=5644233218953922097 rounds=300 deep=true
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 11 filtered out; finished in 18.36s
```

### 补齐录制：E deep 种子 1311768467463790320，300 轮

```text

running 1 test
incr fuzz E: seed=1311768467463790320 rounds=300 deep=true
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 11 filtered out; finished in 18.46s
```

### 补齐录制：E deep 种子 1147797409030816545，300 轮

```text

running 1 test
incr fuzz E: seed=1147797409030816545 rounds=300 deep=true
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 11 filtered out; finished in 19.15s
```

## 3. 回归锁与亲跑反事实

新增 **3** 把 lib 锁、更新 **1** 把既有锁，另增强 E fuzz 的 op 0/1/2 复用断言
（第一轮计数；后续修复轮补至 8 锁 / 更新 1 锁，见下与 §6）。
除原 parshape 锁外，既有测试期望不变。（组作用域锁在 review 修复轮补齐，非第一轮。）

> **修复轮补注（§6）**：第一轮独立 review 报 P1（core `\parshape` 无组级保存/恢复 +
> 同步快路不比 builder 形状）；第二轮 review 报 P1（restore 提前推 sink 破坏开放段折行
> 时序）；主控终审修正两处测试弱化并更新文档。最终新增 **8** 把 lib 锁
> （core 1 + layout 7）/ 更新 **1** 把既有锁，最终门禁 core 629 / layout 412。
> 下列门禁原始输出为第一轮实现（修复前）在盘记录；终审复测原始输出见 §6。
> 下表的反事实仅对应第一轮五把锁（真实亲跑红）；修复轮新增锁以 GT/语义对照为主，
> 其中 `parshape_align_cell_group_scope` 反事实由主控亲跑红（§6），其余不宣称已逐把反事实。

| 锁 | 正式实现实测 | 亲跑反事实 |
|---|---|---|
| `parshape_parameter_edit_matches_fresh`（既有锁更名） | 新全量页树/页标签一致；reused=22；编辑段及其后受影响段拒绝 | 对 `E ` 正文直接返回 Synced，强制跳过逐段闸 → 页树断言红 |
| `parshape_doc_word_edit_reuses_segments_and_matches_fresh`（新增） | executed=1 / reused=17；编辑段明确必算；新全量页树/页标签一致 | 恢复含 parshape 文档全段拒绝 → reused=0，复用断言红 |
| `parshape_parameter_edit_invalidates_changed_region_only`（新增） | executed=4 / reused=14；k=13，其后 14/15/16 段因值状态变化拒绝；后续赋回原形状后同步 | 恢复文档级闸 → reused=0 红；另强制 Synced → 页树断言红 |
| `halign_cached_contribution_matches_fresh`（新增） | 不含 parshape 的纯表格缓存实际复用，与新全量逐位一致 | 仅撤回批量入口录制（保留原 insert 类登记）→ 页树断言红 |
| E fuzz op 0/1/2 | 只编辑 Efuzz 前缀且不含 parshape 的正文段，每轮立即要求 reused>0 | 恢复文档级闸 → 默认种子 round=2 / op=0 / seg=1 红 |

旧锁的 reused=0 改动有步骤 1 的新全量通道证据：原构造每三段显式赋回原 parshape，
故并非所有下游都持续失效。区域锁实际回滚点为段 8，只有 `[start,k)` 的缓存段
可参与“编辑点前复用”断言，排除未访问前缀的 `last_rejects=None` 假阳性。
反事实不靠清空 SideEffects 捕获：该做法会同时影响还原，难以隔离比较面的作用；
采用简报允许的“强制复用下游”和“恢复文档级拒绝”两条可观测路径。

全部反事实均退出 101，随后从保存的当时工作区文本恢复正式实现，未使用 git 恢复命令。
强制复用首次 assert_eq 打印整份页树过长，改为相同页树相等判据加既有 page_diff_hint
后亲跑复现，下面保留复跑完整输出；没有削弱比较范围。


### 恢复文档级拒绝闸

```text
$ cargo test -q -p ntex-layout --lib parshape -- --nocapture

running 4 tests
.
thread 'typeset::incremental_tests::parshape_doc_word_edit_reuses_segments_and_matches_fresh' (2025067) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:2964:9:
stats=IncrementalStats { executed: 18, reused: 0, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 1, delta_realigns: 0 }
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

thread 'typeset::incremental_tests::parshape_parameter_edit_invalidates_changed_region_only' (2025068) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:2994:9:
stats=IncrementalStats { executed: 18, reused: 0, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 3, delta_realigns: 0 }
 1/4
typeset::incremental_tests::parshape_doc_word_edit_reuses_segments_and_matches_fresh --- FAILED
typeset::incremental_tests::parshape_parameter_edit_invalidates_changed_region_only --- FAILED
parameter: stats=IncrementalStats { executed: 26, reused: 0, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 4, delta_realigns: 0 }; rejects=[Some("反事实：含 parshape 文档整篇重放"), Some("被编辑段（必算）"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放"), Some("反事实：含 parshape 文档整篇重放")]
.
failures:

failures:
    typeset::incremental_tests::parshape_doc_word_edit_reuses_segments_and_matches_fresh
    typeset::incremental_tests::parshape_parameter_edit_invalidates_changed_region_only

test result: FAILED. 2 passed; 2 failed; 0 ignored; 0 measured; 408 filtered out; finished in 0.25s

error: test failed, to rerun pass `-p ntex-layout --lib`

EXIT=101
```

### 恢复文档级闸：E fuzz 复用断言

```text
$ cargo test -q -p ntex-layout --test incr_fuzz incr_shape_e_quick -- --nocapture

running 1 test

thread 'incr_shape_e_quick' (2025564) panicked at crates/ntex-layout/tests/incr_fuzz.rs:710:13:
E round=2 op=0 seg=1 seed=5644233218953922097: 正文编辑应复用段，stats=IncrementalStats { executed: 26, reused: 0, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 4, delta_realigns: 0 }
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
incr_shape_e_quick --- FAILED

failures:

failures:
    incr_shape_e_quick

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 11 filtered out; finished in 0.32s

error: test failed, to rerun pass `-p ntex-layout --test incr_fuzz`

EXIT=101
```

### 强制受影响段 Synced：两把参数锁

```text
$ cargo test -q -p ntex-layout --lib parshape_parameter_edit -- --nocapture

running 2 tests

thread 'typeset::incremental_tests::parshape_parameter_edit_matches_fresh' (2026808) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:2938:9:
parshape 编辑后必须逐位一致：首个差异页 p0: got(w=18350080,h=20971520,d=0,children=[Box(BoxNode { kind: HBox, width: 16384000, height: 455111, depth: 127431, shift: 1572864, children: [Char { font: FontId(1), charcode: 69, width: 446010, height: 447828, depth: 0 }, Glue { name: None, width: 226533, stretch: 109117, shrink: 72891, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 48, width: 327681, height: 422343, depth: 0 }, Glue { name: None, width: 226541, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Glue { name: None, width: 226542, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 99, width: 291271, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 99, width: 291271, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 107, width: 345886, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 112, width: 364090, height: 282168, depth: 127431 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Glue { name: None, width: 226541, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 98, width: 364090, height: 455111, depth: 0 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 117, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 100, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 97, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 114, width: 256683, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 121, width: 345886, height: 282168, depth: 127431 }, Glue { name: None, width: 226541, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 121, width: 345886, height: 282168, depth: 127431 }, Glue { name: None, width: 226541, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 115, width: 258503, height: 282168, depth: 0 }, Glue { name: None, width: 226542, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 103, width: 327681, height: 282168, depth: 127431 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 117, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Glue { name: None, width: 226541, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 98, width: 364090, height: 455111, depth: 0 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 120, width: 345886, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 115, width: 258503, height: 282168, depth: 0 }, Glue { name: None, width: 226541, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 119, width: 473316, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 100, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }] }), Penalty { penalty: 150 }]) vs want(w=18350080,h=20971520,d=0,children=[Box(BoxNode { kind: HBox, width: 16384000, height: 455111, depth: 127431, shift: 1572864, children: [Char { font: FontId(1), charcode: 69, width: 446010, height: 447828, depth: 0 }, Glue { name: None, width: 226533, stretch: 109117, shrink: 72891, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 48, width: 327681, height: 422343, depth: 0 }, Glue { name: None, width: 226541, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Glue { name: None, width: 226542, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 99, width: 291271, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 99, width: 291271, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 107, width: 345886, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 112, width: 364090, height: 282168, depth: 127431 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Glue { name: None, width: 226541, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 98, width: 364090, height: 455111, depth: 0 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 117, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 100, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 97, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 114, width: 256683, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 121, width: 345886, height: 282168, depth: 127431 }, Glue { name: None, width: 226541, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 121, width: 345886, height: 282168, depth: 127431 }, Glue { name: None, width: 226541, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 115, width: 258503, height: 282168, depth: 0 }, Glue { name: None, width: 226542, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 103, width: 327681, height: 282168, depth: 127431 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 117, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Glue { name: None, width: 226541, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 98, width: 364090, height: 455111, depth: 0 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 120, width: 345886, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 115, width: 258503, height: 282168, depth: 0 }, Glue { name: None, width: 226541, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 119, width: 473316, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 100, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }] }), Penalty { penalty: 150 }])
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

thread 'typeset::incremental_tests::parshape_parameter_edit_invalidates_changed_region_only' (2026807) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:2987:9:
首个差异页 p0: got(w=18350080,h=20971520,d=0,children=[Box(BoxNode { kind: HBox, width: 17039360, height: 455111, depth: 127431, shift: 1310720, children: [Char { font: FontId(1), charcode: 69, width: 446010, height: 447828, depth: 0 }, Glue { name: None, width: 178364, stretch: 109117, shrink: 72891, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 48, width: 327681, height: 422343, depth: 0 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 99, width: 291271, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 99, width: 291271, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 107, width: 345886, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 112, width: 364090, height: 282168, depth: 127431 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 98, width: 364090, height: 455111, depth: 0 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 117, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 100, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 97, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 114, width: 256683, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 121, width: 345886, height: 282168, depth: 127431 }, Glue { name: None, width: 178403, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 121, width: 345886, height: 282168, depth: 127431 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 115, width: 258503, height: 282168, depth: 0 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 103, width: 327681, height: 282168, depth: 127431 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 117, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 98, width: 364090, height: 455111, depth: 0 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 120, width: 345886, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 115, width: 258503, height: 282168, depth: 0 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 119, width: 473316, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 100, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }] }), Penalty { penalty: 150 }]) vs want(w=18350080,h=20971520,d=0,children=[Box(BoxNode { kind: HBox, width: 17039360, height: 455111, depth: 127431, shift: 1310720, children: [Char { font: FontId(1), charcode: 69, width: 446010, height: 447828, depth: 0 }, Glue { name: None, width: 178364, stretch: 109117, shrink: 72891, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 48, width: 327681, height: 422343, depth: 0 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 99, width: 291271, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 99, width: 291271, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 107, width: 345886, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 112, width: 364090, height: 282168, depth: 127431 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 98, width: 364090, height: 455111, depth: 0 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 117, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 100, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 97, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 114, width: 256683, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 121, width: 345886, height: 282168, depth: 127431 }, Glue { name: None, width: 178403, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 121, width: 345886, height: 282168, depth: 127431 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 115, width: 258503, height: 282168, depth: 0 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 103, width: 327681, height: 282168, depth: 127431 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 117, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 98, width: 364090, height: 455111, depth: 0 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 120, width: 345886, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 115, width: 258503, height: 282168, depth: 0 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 119, width: 473316, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 100, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Glue { name: None, width: 178404, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }] }), Penalty { penalty: 150 }])
typeset::incremental_tests::parshape_parameter_edit_matches_fresh --- FAILED
typeset::incremental_tests::parshape_parameter_edit_invalidates_changed_region_only --- FAILED

failures:

failures:
    typeset::incremental_tests::parshape_parameter_edit_invalidates_changed_region_only
    typeset::incremental_tests::parshape_parameter_edit_matches_fresh

test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 410 filtered out; finished in 0.11s

error: test failed, to rerun pass `-p ntex-layout --lib`

EXIT=101
```

### 撤去对齐批量贡献录制

```text
$ cargo test -q -p ntex-layout --lib halign_cached_contribution_matches_fresh -- --nocapture

running 1 test

thread 'typeset::incremental_tests::halign_cached_contribution_matches_fresh' (2026372) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3014:9:
首个差异页 p0: got(w=19660800,h=20971520,d=0,children=[Box(BoxNode { kind: HBox, width: 19660800, height: 455111, depth: 127431, shift: 0, children: [Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Glue { name: None, width: 237665, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 99, width: 291271, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 99, width: 291271, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 107, width: 345886, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 112, width: 364090, height: 282168, depth: 127431 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Glue { name: None, width: 237664, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 98, width: 364090, height: 455111, depth: 0 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 117, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 100, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 97, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 114, width: 256683, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 121, width: 345886, height: 282168, depth: 127431 }, Glue { name: None, width: 237665, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 121, width: 345886, height: 282168, depth: 127431 }, Glue { name: None, width: 237665, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 115, width: 258503, height: 282168, depth: 0 }, Glue { name: None, width: 237664, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 103, width: 327681, height: 282168, depth: 127431 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 117, width: 364090, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Glue { name: None, width: 237665, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 98, width: 364090, height: 455111, depth: 0 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 120, width: 345886, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 115, width: 258503, height: 282168, depth: 0 }, Glue { name: None, width: 237665, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 119, width: 473316, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 100, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Glue { name: None, width: 237664, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Glue { name: None, width: 237665, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 99, width: 291271, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 99, width: 291271, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 107, width: 345886, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 112, width: 364090, height: 282168, depth: 127431 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 105, width: 182045, height: 437688, depth: 0 }, Char { font: FontId(1), charcode: 110, width: 364090, height: 282168, depth: 0 }, Kern { width: -18205 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }] }), Penalty { penalty: 150 }]) vs want(w=19660800,h=20971520,d=0,children=[Box(BoxNode { kind: HBox, width: 3495263, height: 455111, depth: 127431, shift: 0, children: [Glue { name: None, width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }, Box(BoxNode { kind: HBox, width: 2075313, height: 455111, depth: 127431, shift: 0, children: [Char { font: FontId(1), charcode: 97, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 108, width: 182045, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 112, width: 364090, height: 282168, depth: 127431 }, Char { font: FontId(1), charcode: 104, width: 364090, height: 455111, depth: 0 }, Char { font: FontId(1), charcode: 97, width: 327681, height: 282168, depth: 0 }, Glue { name: None, width: 509726, stretch: 65536, shrink: 0, stretch_order: 1, shrink_order: 1 }] }), Glue { name: None, width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }, Box(BoxNode { kind: HBox, width: 1419950, height: 455111, depth: 0, shift: 0, children: [Glue { name: None, width: 163840, stretch: 65536, shrink: 0, stretch_order: 1, shrink_order: 1 }, Char { font: FontId(1), charcode: 98, width: 364090, height: 455111, depth: 0 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 116, width: 254863, height: 403098, depth: 0 }, Char { font: FontId(1), charcode: 97, width: 327681, height: 282168, depth: 0 }] }), Glue { name: None, width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }] }), Glue { name: Some("lineskip"), width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }])
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
typeset::incremental_tests::halign_cached_contribution_matches_fresh --- FAILED

failures:

failures:
    typeset::incremental_tests::halign_cached_contribution_matches_fresh

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 411 filtered out; finished in 0.06s

error: test failed, to rerun pass `-p ntex-layout --lib`

EXIT=101
```

### 恢复正式实现：parshape 锁

```text

running 4 tests
.word: stats=IncrementalStats { executed: 1, reused: 17, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 1, delta_realigns: 0 }
.region: stats=IncrementalStats { executed: 4, reused: 14, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 3, delta_realigns: 0 }; rejects=[None, None, None, None, None, None, None, None, None, None, None, None, None, Some("被编辑段（必算）"), Some("值状态变化（寄存器/参数/catcode/编码表/流，未做槽级归因）"), Some("值状态变化（寄存器/参数/catcode/编码表/流，未做槽级归因）"), Some("值状态变化（寄存器/参数/catcode/编码表/流，未做槽级归因）"), None, None, None, None, None, None, None, None, None]
.parameter: stats=IncrementalStats { executed: 4, reused: 22, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 3, delta_realigns: 0 }; rejects=[None, Some("被编辑段（必算）"), Some("值状态变化（寄存器/参数/catcode/编码表/流，未做槽级归因）"), Some("值状态变化（寄存器/参数/catcode/编码表/流，未做槽级归因）"), Some("值状态变化（寄存器/参数/catcode/编码表/流，未做槽级归因）"), None, None, None, None, None, None, None, None, None, None, None, None, None, None, None, None, None, None, None, None, None]
.
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 408 filtered out; finished in 0.21s
```

### 恢复正式实现：独立对齐锁

```text

running 1 test
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 411 filtered out; finished in 0.06s
```

## 4. 门禁原始输出

输出逐段保留（仅清理 Markdown 行尾空白）；TRIP 转录中的 NUL 控制字节以 `\x00` 显示，避免 Markdown 变为二进制。
所有 cargo 串行，统一 `CARGO_TARGET_DIR=/tmp/ntex-cron-target`。未跑全 workspace 测试。
磁盘开工 3.7G，执行期间按各批次检查，始终高于 1G 止损线。
lib：core 628 passed / 3 ignored，layout 408 passed / 4 ignored（相对基线 +3）。
六种 quick 与六种 deep 全绿；最终形状 E 复用断言另用两个替换种子各复跑 300 轮。
clippy 按要求排除 GUI 两 crate；TRIP/tripos 使用本刀 `cargo build -p ntex-dvi` 产物，
工作目录包含 trip.tex / tripos.tex / trip.tfm，两条命令均带 `--no-plain`。
宏包脚本前用该产物覆盖 `target/debug/ntex-dvi`；基线文档仅 HEAD/mtime 元数据变化。

### gate-lib

```text
$ cargo test -p ntex-core -p ntex-layout --lib
   Compiling ntex-core v0.1.0 (/home/ubuntu/NTex/crates/ntex-core)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 13.29s
     Running unittests src/lib.rs (/tmp/ntex-cron-target/debug/deps/ntex_core-97ea421e8d0f4efe)

running 631 tests
test bytecode::tests::compile_emits_arg_slots ... ok
test bytecode::tests::encode_decode_round_trip ... ok
test bytecode::tests::instructions_are_fixed_width ... ok
test bytecode::tests::iftrue_not_folded_at_compile_time ... ok
test bytecode::tests::nested_if_not_folded ... ok
test bytecode::tests::nonconst_if_kept_as_token ... ok
test catcode::tests::catcode_round_trip ... ok
test catcode::tests::default_table_letters_and_others ... ok
test catcode::tests::default_table_specials ... ok
test catcode::tests::initex_table_is_tex_web_1273 ... ok
test catcode::tests::set_changes_lookup ... ok
test catcode::tests::unicode_overlay_assign_and_default ... ok
test catcode::tests::unicode_overlay_does_not_leak_into_byte_range ... ok
test catcode::tests::unicode_override_iteration_is_sorted ... ok
test eqtb::tests::alias_redirects ... ok
test eqtb::tests::char_alias_stores_catcode ... ok
test eqtb::tests::define_macro_bumps_version ... ok
test eqtb::tests::define_macro_noop_redefinition_keeps_slot ... ok
test bytecode::tests::unbalanced_if_kept ... ok
test eqtb::tests::ensure_grows_to_csid ... ok
test eqtb::tests::set_font_slot ... ok
test eqtb::tests::undefined_by_default ... ok
test error::tests::invalid_input_and_internal_errors ... ok
test error::tests::io_error_display_includes_op_and_path ... ok
test expand::cow_tests::checkpoint_capture_shares_fontdimens_and_protrusions ... ok
test expand::cow_tests::checkpoint_capture_shares_eqtb_slots ... ok
test expand::cow_tests::fork_isolated_fontdimens_protrusions_cow_isolation ... ok
test expand::fontdimens_tests::clear_and_replace_keep_cache_consistent ... ok
test expand::fontdimens_tests::max_num_tracks_inserts_per_font ... ok
test expand::fontdimens_tests::replace_from_shares_then_writes_diverge ... ok
test expand::pdf_match_tests::anchors_quantifiers_classes ... ok
test expand::pdf_match_tests::bad_patterns_return_minus_one ... ok
test expand::pdf_match_tests::gt_probes_reproduce ... ok
test expand::pdf_match_tests::microtype_patterns ... ok
test expand::protrusions_tests::get_unset_is_zero ... ok
test expand::cow_tests::fork_isolated_eqtb_cow_isolation ... ok
test expand::protrusions_tests::replace_from_shares_then_writes_diverge ... ok
test expand::protrusions_tests::set_overwrites_and_replace_from_swaps_both ... ok
test expand::protrusions_tests::sides_are_independent ... ok
test expand::tests::active_char_can_be_defined ... ok
test expand::tests::advance_register_arithmetic ... ok
test expand::tests::advance_param_page_arithmetic ... ok
test expand::tests::badness_internal_int ... ok
test expand::tests::bare_fontchar_family_no_arg_consumption ... ok
test expand::tests::advance_target_csname_constructed ... ok
test expand::tests::bare_parshape_family_no_arg_consumption ... ok
test expand::tests::bench_capture_with_large_mathcodes ... ignored
test expand::tests::begingroup_endgroup_primitives ... ok
test expand::tests::bytecode_vs_interpreter_throughput ... ignored
test expand::tests::bgroup_egroup_char_aliases_open_groups ... ok
test expand::tests::cat12_space_terminates_names_like_tex_web ... ok
test expand::tests::char_expands_to_character_token ... ok
test expand::tests::chardef_global_group_scope ... ok
test expand::tests::checkpoint_repeated_restore_keeps_mathcode_snapshot ... ok
test expand::tests::count_assignment_and_the ... ok
test expand::tests::chardef_texweb_semantics ... ok
test expand::tests::count_local_and_global_scoping ... ok
test expand::tests::countdef_bad_register_code_recovers ... ok
test expand::tests::cur_font_is_saved_and_restored_by_groups ... ok
test expand::tests::dbg_trip_l26_mathchardef ... ok
test expand::tests::delcodes_share_and_isolate_on_write_like_mathcodes ... ok
test expand::tests::current_if_readonly_ints ... ok
test expand::tests::dimen_em_ex_internal_units ... ok
test expand::tests::dimen_assignment_and_the ... ok
test expand::tests::dimen_unit_keyword_accepts_expanded_other_letter ... ok
test expand::tests::dimen_fraction_rounds_to_nearest_sp ... ok
test expand::tests::dimension_too_large_reports_value_line ... ok
test expand::tests::dimendef_cs_as_dimen_value ... ok
test expand::tests::e_tex_version_and_revision ... ok
test expand::tests::endinput_stops_at_line_end_even_from_macro_frame ... ok
test expand::tests::end_stops_processing ... ok
test expand::tests::error_reports_line_context ... ok
test expand::tests::etrip_version_macro_idiom ... ok
test expand::tests::error_is_undefined_until_a_format_defines_it ... ok
test expand::tests::everyjob_runs_at_job_start_before_user_source ... ok
test expand::tests::expl3_v_variant_macro_value_via_expandafter_ifx ... ok
test expand::tests::fam_assign_and_the ... ok
test expand::tests::expandable_primitives_expand_in_scan_context ... ok
test expand::tests::fmt_import_clears_stale_protrusions ... ok
test expand::tests::fmt_import_keeps_explicit_zero_pdfhorigin ... ok
test expand::tests::font_at_and_scaled_variants ... ok
test expand::tests::fmt_import_seeds_pdfhorigin_only_when_slot_absent ... ok
test expand::tests::font_equals_is_optional ... ok
test expand::tests::font_defines_selector_and_emits_selection ... ok
test expand::tests::font_tables_are_compared_exactly_outside_runtime_digest ... ok
test expand::tests::font_without_loader_recovers ... ok
test expand::tests::fontdimens_and_protrusions_compared_exactly_outside_runtime_digest ... ok
test expand::tests::fontname_result_can_be_reused_as_font_spec ... ok
test expand::tests::global_output_is_retained_after_endgroup ... ok
test expand::tests::fontdimen_assignment_and_the ... ok
test expand::tests::globaldefs_modulates_everypar_scope ... ok
test expand::tests::group_global_everypar_is_retained_after_endgroup ... ok
test expand::tests::group_scoped_everypar_still_restores ... ok
test expand::tests::iffontchar_bad_char_code_recovers_false ... ok
test expand::tests::hsize_and_tolerance_assignment ... ok
test expand::tests::internal_int_params_assign_and_the ... ok
test expand::tests::l3names_primitive_alias_table_header_ok ... ok
test expand::tests::latex_engine_check_aggregate_gate_passes ... ok
test expand::tests::local_after_global_in_group_restores_global_value ... ok
test expand::tests::mark_event_produces_no_output ... ok
test expand::tests::marks_bad_register_code_recovers ... ok
test expand::tests::marks_queries_expand_empty_with_default_sink ... ok
test expand::tests::marks_query_scans_class_number ... ok
test expand::tests::mathchardef_cs_as_dimen_number_factor ... ok
test expand::tests::mathcodes_delcodes_compared_exactly_outside_runtime_digest ... ok
test expand::tests::locate_line_matches_linear_scan ... ok
test expand::tests::message_show_transcribe ... ok
test expand::tests::misc_int_param_expands_macro_in_value ... ok
test expand::tests::multiply_divide_param_arithmetic ... ok
test expand::tests::muskip_order_repro ... ok
test expand::tests::multiply_divide_register_arithmetic ... ok
test expand::tests::muskip_params_assign_and_the ... ok
test expand::tests::mutoglue_bare_use_reports_mode_error_without_swallowing_input ... ok
test expand::tests::muskip_register_and_muskipdef ... ok
test expand::tests::nested_groups ... ok
test expand::tests::non_outer_macro_in_argument_ok ... ok
test expand::tests::optional_space_after_value_consumed_before_following_cs_lex ... ok
test expand::tests::mutoglue_negative_chain_keeps_all_components ... ok
test expand::tests::output_as_toks_rhs_copies_content ... ok
test expand::tests::pdf_date_strings_share_utc_shape ... ok
test expand::tests::pdfcreationdate_uses_pdf_datetime_format ... ok
test expand::tests::pdf_primitives_work_in_numexpr_and_the ... ok
test expand::tests::pdffilemoddate_epoch_anchor_and_missing_file_empty ... ok
test expand::tests::pdffilemoddate_expandafter_and_edef_boundaries ... ok
test expand::tests::pdffilesize_reports_bytes_and_empty_for_missing ... ok
test expand::tests::pdfmdfivesum_file_form_reads_vfs_and_empty_for_missing ... ok
test expand::tests::pdfhorigin_vorigin_internal_dimens_preset_and_writable ... ok
test expand::tests::pdfoutput_defaults_to_dvi_mode_and_is_assignable ... ok
test expand::tests::pdfshellescape_and_elapsedtime_are_safe_defaults ... ok
test expand::tests::pdfmdfivesum_text_form_matches_gt_vectors ... ok
test expand::tests::pdftex_banner_expands_as_string ... ok
test expand::tests::pdftex_probe_primitives_are_defined_and_engine_fence_holds ... ok
test expand::tests::pdfstrcmp_compares_byte_strings ... ok
test expand::tests::pdftex_version_revision_are_number_operands ... ok
test expand::tests::preview_addto_front_idiom_matches_pdftex ... ok
test expand::tests::primitive_builtins_cover_enum ... ok
test expand::tests::primitive_numbering_contiguous ... ok
test expand::tests::pdfuniformdeviate_stays_in_range_and_seed_is_readable ... ok
test expand::tests::repro_fraction_primitives_hang_fraction ... ok
test expand::tests::repro_internal_int_no_value_noop ... ok
test expand::tests::repro_mkern_mskip_mu_context ... ok
test expand::tests::repro_nested_fraction_ambiguous_recovers ... ok
test expand::tests::repro_right_without_left_recovers ... ok
test expand::tests::shellescape_primitive_restricted_mode_value_one ... ok
test expand::tests::showtokens_displays_expanded_list ... ok
test expand::tests::skip_assignment_and_the ... ok
test expand::tests::successful_dimen_scan_does_not_leave_stale_error_anchor ... ok
test expand::tests::tests_align_l::outer_macro_in_def_body_ends_definition_and_rereads ... ok
test expand::tests::tests_align_l::param_text_consecutiveness_and_nine_cap_match_texweb ... ok
test expand::tests::tests_align_l::param_text_double_hash_is_slot_plus_literal ... ok
test expand::tests::tests_align_l::preamble_cond_expands_and_outer_relief_fires ... ok
test expand::tests::tests_align_l::preamble_cond_expansion_consumes_skipped_text_at_scan_time ... ok
test expand::tests::tests_break17::cs_delimited_arg_crosses_frame ... ok
test expand::tests::tests_break17::cs_delimited_arg_same_frame ... ok
test expand::tests::tests_break17::prg_map_break_bomb_three_frames ... ok
test expand::tests::tests_break17::prg_map_break_nested_outer_breakpoint ... ok
test expand::tests::tests_bytecode18::bytecode_delimited_arg_extra_end_group_recovery_terminates ... ok
test expand::tests::pure_tail_macro_recursion_bounded_by_step_cap ... ok
test expand::tests::tests_bytecode18::bytecode_loop_cross_frame_delim_arg ... ok
test expand::tests::tests_bytecode18::bytecode_single_break_bomb ... ok
test expand::tests::tests_cond::character_alias_direct_and_noexpand_boundary ... ok
test expand::tests::tests_cond::character_alias_group_restore_and_global_override ... ok
test expand::tests::tests_cond::conditional_inside_group_must_close ... ok
test expand::tests::tests_cond::conditional_skips_without_expanding ... ok
test expand::tests::tests_cond::edef_text_expand_conditional_token_uses_expandable_if_meaning ... ok
test expand::tests::tests_cond::if_compares_char_tokens ... ok
test expand::tests::tests_cond::if_mode_conditions ... ok
test expand::tests::tests_cond::if_operand_nested_conditional_degenerate_matches_real_tex ... ok
test expand::tests::tests_cond::if_operand_nested_conditional_evaluates ... ok
test expand::tests::tests_cond::if_operand_uses_get_x_token_expansion ... ok
test expand::tests::tests_cond::ifcase_ifeof_fi_def_chain ... ok
test expand::tests::tests_cond::ifcase_selects_branch ... ok
test expand::tests::tests_cond::ifcat_compares_catcodes ... ok
test expand::tests::tests_cond::ifcat_noexpand_active_char_stays_cat13 ... ok
test expand::tests::tests_cond::ifcat_noexpand_undefined_cs_is_silent_relax ... ok
test expand::tests::tests_cond::ifcsname_true_and_false ... ok
test expand::tests::tests_cond::ifdefined_true_and_false ... ok
test expand::tests::tests_cond::ifdim_plus_sign_before_internal_quantity ... ok
test expand::tests::tests_cond::ifdim_quantity_internal_unit_with_space ... ok
test expand::tests::tests_cond::ifdim_with_units ... ok
test expand::tests::tests_cond::ifincsname_false_outside_csname ... ok
test expand::tests::tests_cond::ifincsname_robust_body_idiom ... ok
test expand::tests::tests_cond::ifincsname_true_during_csname_scan ... ok
test expand::tests::tests_cond::ifnum_nested_cond_else_digit_joins_left_operand ... ok
test expand::tests::tests_cond::ifnum_relation_literal_forms_unchanged ... ok
test expand::tests::tests_cond::ifnum_relation_position_evaluates_nested_cond ... ok
test expand::tests::tests_cond::ifnum_relation_position_expands_filler ... ok
test expand::tests::tests_cond::ifnum_with_relations ... ok
test expand::tests::tests_cond::ifodd ... ok
test expand::tests::tests_cond::ifprimitive_tests_primitive_definition ... ok
test expand::tests::tests_cond::iftrue_else_branch ... ok
test expand::tests::tests_cond::ifx_alias_cycle_no_hang ... ok
test expand::tests::tests_cond::ifx_compares_font_meanings ... ok
test expand::tests::tests_cond::ifx_compares_meanings ... ok
test expand::tests::tests_cond::ifx_distinguishes_outer ... ok
test expand::tests::tests_cond::ifx_noexpand_macro_is_unequal ... ok
test expand::tests::tests_cond::ifx_noexpand_survives_macro_argument_in_expansion ... ok
test expand::tests::tests_cond::incomplete_iffalse_at_eof_recovers ... ok
test expand::tests::tests_cond::nested_cond_in_number_scan ... ok
test expand::tests::tests_cond::nested_cond_in_number_scan_with_newline_indent ... ok
test expand::tests::tests_cond::nested_conditionals ... ok
test expand::tests::tests_cond::noexpand_char_alias_keeps_character_in_if_operands ... ok
test expand::tests::tests_cond::unbalanced_fi_reports_and_recovers ... ok
test expand::tests::tests_cond::unless_reverses_condition ... ok
test expand::tests::tests_diag::dump_input_stack_is_safe ... ok
test expand::tests::tests_diag::frame_dump_plan_degenerate_cases ... ok
test expand::tests::tests_diag::frame_dump_plan_invariants ... ok
test expand::tests::tests_diag::frame_dump_plan_top_then_bottom ... ok
test expand::tests::tests_diag::frame_kind_covers_every_variant ... ok
test expand::tests::tests_diag::frame_marker_ignores_progress ... ok
test expand::tests::tests_diag::render_frame_head_shows_live_position ... ok
test expand::tests::tests_diag::render_token_forms ... ok
test expand::tests::tests_errhelp::errhelp_group_scope_and_errorstop_gated_consumption ... ok
test expand::tests::tests_errhelp::errmessage_arg_scan_reports_undefined_cs_before_message ... ok
test expand::tests::tests_expr::dimexpr_basic_arithmetic ... ok
test expand::tests::tests_expr::dimexpr_in_dimen_assignment ... ok
test expand::tests::tests_expr::etrip_full_gluestretchorder_section ... ok
test expand::tests::tests_expr::etrip_precedence_section_repro ... ok
test expand::tests::tests_expr::expr_cross_group_and_glue_preservation ... ok
test expand::tests::tests_expr::expr_factor_consumes_fi_after_evaluated_cond ... ok
test expand::tests::tests_expr::expr_factor_expands_before_paren_dispatch ... ok
test expand::tests::tests_expr::expr_factor_keeps_free_fi_single ... ok
test expand::tests::tests_expr::expr_operator_peek_skips_spaces_and_evals_cond ... ok
test expand::tests::tests_expr::expr_relax_absorbed_once_at_add_level ... ok
test expand::tests::tests_expr::expr_terminator_peek_expands_expandable_token ... ok
test expand::tests::tests_expr::glue_order_parsing_and_queries ... ok
test expand::tests::tests_expr::glue_order_value_semantics ... ok
test expand::tests::tests_expr::glueexpr_basic_and_last_stretch_wins ... ok
test expand::tests::tests_expr::glueexpr_in_skip_assignment ... ok
test expand::tests::tests_expr::glueexpr_muexpr_relax_repro ... ok
test expand::tests::tests_expr::gluestretchorder_delim_macro_repro ... ok
test expand::tests::tests_expr::ifnum_gluestretchorder_repro ... ok
test expand::tests::tests_expr::muexpr_incompatible_help1_and_thinmuskip_display ... ok
test expand::tests::tests_expr::numexpr_basic_arithmetic ... ok
test expand::tests::tests_expr::numexpr_in_ifnum ... ok
test expand::tests::tests_expr::numexpr_with_register ... ok
test expand::tests::tests_expr::tmp_muexpr_repro ... ok
test expand::tests::tests_insert_alloc::allocated_number_reaches_insert_and_void_test ... ok
test expand::tests::tests_insert_alloc::chardef_cs_is_a_parameter_value_not_a_character ... ok
test expand::tests::tests_insert_alloc::int_param_bare_stay_noop_for_non_value_token ... ok
test expand::tests::tests_insert_alloc::int_param_value_may_be_backquote_alphabetic_constant ... ok
test expand::tests::tests_insert_alloc::int_param_value_may_be_count_register_primitive ... ok
test expand::tests::tests_insert_alloc::int_param_value_may_be_countdef_cs_without_clobbering_it ... ok
test expand::tests::tests_insert_alloc::int_param_value_may_be_hex_or_octal_constant ... ok
test expand::tests::tests_insert_alloc::newinsert_allocator_shape_and_triple_roundtrip ... ok
test expand::tests::tests_io_write::braced_file_name_expands_macros ... ok
test expand::tests::tests_io_write::delimited_arg_fi_of_open_cond_is_data_not_cond_close ... ok
test expand::tests::tests_io_write::end_in_macro_body_inside_nested_input_terminates ... ok
test expand::tests::tests_io_write::end_inside_nested_input_terminates_without_stack_overflow ... ok
test expand::tests::tests_io_write::endinput_drops_token_scanned_past_line_end ... ok
test expand::tests::tests_io_write::endinput_in_filename_scan_closes_new_file_after_first_line ... ok
test expand::tests::tests_io_write::endinput_on_last_line_does_not_truncate_parent_file ... ok
test expand::tests::tests_io_write::eof_inside_write_text_is_implicitly_closed ... ok
test expand::tests::tests_io_write::expandafter_input_scans_filename_before_first_token ... ok
test expand::tests::tests_io_write::immediate_write_appends ... ok
test expand::tests::tests_io_write::input_falls_back_to_tex_extension ... ok
test expand::tests::tests_io_write::input_missing_file_errors ... ok
test expand::tests::tests_io_write::input_missing_file_reports_tex_error ... ok
test expand::tests::tests_io_write::input_missing_file_transcript_block ... ok
test expand::tests::tests_io_write::input_nests_and_returns ... ok
test expand::tests::tests_io_write::input_reads_file_from_vfs ... ok
test expand::tests::tests_bytecode18::bytecode_long_loop_map_break_no_stack_growth ... ok
test expand::tests::tests_io_write::input_stack_macro_loop_bare_tail_call_hits_capacity ... ok
test expand::tests::tests_io_write::ior_read_no_trailing_newline_last_line_counts ... ok
test expand::tests::tests_io_write::let_input_die_two_stage_undefined_after_file_opens ... ok
test expand::tests::tests_io_write::negative_write_stream_is_log_only ... ok
test expand::tests::tests_io_write::newread_stream_cs_reads_immediate_write ... ok
test expand::tests::tests_io_write::openin_chardef_stream_cs_expands_to_number ... ok
test expand::tests::tests_io_write::openin_chardef_stream_cs_reads_immediate_write ... ok
test expand::tests::tests_io_write::openout_closeout_creates_empty_file ... ok
test expand::tests::tests_io_write::openout_jobname_uses_host_job_name ... ok
test expand::tests::tests_io_write::openout_relax_terminator_keeps_name_and_token ... ok
test expand::tests::tests_io_write::openout_truncates_stale_file ... ok
test expand::tests::tests_io_write::pdfcatalog_swallows_openaction_clause ... ok
test expand::tests::tests_io_write::pdfliteral_modes_produce_tagged_payloads ... ok
test expand::tests::tests_io_write::quoted_file_name_is_unquoted ... ok
test expand::tests::tests_io_write::read_at_eof_closes_stream_no_error ... ok
test expand::tests::tests_io_write::read_eof_closes_stream_assigns_empty ... ok
test expand::tests::tests_io_write::read_from_unopened_stream_is_emergency_stop_not_invalid_input ... ok
test expand::tests::tests_io_write::read_line_defines_cs ... ok
test expand::tests::tests_io_write::readline_at_eof_assigns_empty_and_closes_stream_no_error ... ok
test expand::tests::tests_io_write::readline_reads_raw_line ... ok
test expand::tests::tests_io_write::readline_unopened_stream_aligns_read_semantics ... ok
test expand::tests::tests_io_write::special_expands_graphicx_fields_and_keeps_spaces ... ok
test expand::tests::tests_io_write::special_stringification_prints_subscript_character ... ok
test expand::tests::tests_io_write::typeout_via_write17_reaches_transcript ... ok
test expand::tests::tests_io_write::write15_after_openout15_lands_in_file ... ok
test expand::tests::tests_io_write::write18_shell_escape_is_nonfatal_transcript_message ... ok
test expand::tests::tests_io_write::write_defers_until_end ... ok
test expand::tests::tests_io_write::write_expands_the_at_write_time ... ok
test expand::tests::tests_io_write::write_stringification_prints_all_character_catcodes ... ok
test expand::tests::tests_io_write::write_to_unopened_stream_goes_to_transcript ... ok
test expand::tests::tests_macro::afterassignment_inserts_token_after_assignment ... ok
test expand::tests::tests_macro::afterassignment_survives_group_scope ... ok
test expand::tests::tests_macro::aftergroup_inserts_token_at_group_end ... ok
test expand::tests::tests_macro::align_extra_tab_ends_row_and_starts_new_row ... ok
test expand::tests::tests_macro::align_midrow_end_brace_inserts_cr ... ok
test expand::tests::tests_macro::align_peek_passes_through_conditionals_to_reach_noalign ... ok
test expand::tests::tests_macro::align_preamble_cs_brace_does_not_open_depth ... ok
test expand::tests::tests_macro::align_preamble_span_after_tabskip_closes_condition ... ok
test expand::tests::tests_macro::arg_cond_terminators_are_data_delimited ... ok
test expand::tests::tests_macro::arg_cond_terminators_are_data_undelimited ... ok
test expand::tests::tests_macro::arg_cond_terminators_build_primitive_alias_expl3 ... ok
test expand::tests::tests_macro::catcodetable_primitives_save_and_restore_current_table ... ok
test expand::tests::tests_macro::csname_terminates_on_endcsname_meaning_not_name ... ok
test expand::tests::tests_macro::csname_undefined_becomes_relax ... ok
test expand::tests::tests_macro::csname_undefined_control_sequence_is_ignored_after_error ... ok
test expand::tests::tests_macro::def_param_text_resolves_let_char_alias ... ok
test expand::tests::tests_macro::delimited_arg_braced_group_is_data ... ok
test expand::tests::tests_macro::delimited_arg_nested_groups_do_not_error ... ok
test expand::tests::tests_macro::delimited_arg_undefined_delimiter_matches_by_token_not_meaning ... ok
test expand::tests::tests_macro::delimited_arg_unknown_cs_in_content_is_data_not_executed ... ok
test expand::tests::tests_macro::detokenize_converts_to_character_tokens ... ok
test expand::tests::tests_macro::dimen_flushes_cond_frame_before_internal_quantity ... ok
test expand::tests::tests_macro::dimen_number_loop_steps_conditional_machine_on_fi ... ok
test expand::tests::tests_macro::edef_expands_at_definition ... ok
test expand::tests::tests_macro::edef_keeps_primitive_tokens ... ok
test expand::tests::tests_macro::edef_keeps_self_quark_marker_as_data ... ok
test expand::tests::tests_macro::edef_stores_group_primitives_and_aliases_verbatim ... ok
test expand::tests::tests_macro::empty_argument ... ok
test expand::tests::tests_macro::everycr_injected_at_preamble_end_and_fin_row ... ok
test expand::tests::tests_macro::exp_after_bytecode_boundary_no_token_loss ... ok
test expand::tests::tests_macro::expandafer_before_conditional_terminator_keeps_first_token ... ok
test expand::tests::tests_macro::expandafter_classic ... ok
test expand::tests::tests_macro::expandafter_executes_scantokens_before_argument_scan ... ok
test expand::tests::tests_macro::expanded_codepoint_helper_materializes_in_outer_edef ... ok
test expand::tests::tests_macro::expanded_primitive_expands_like_edef ... ok
test expand::tests::tests_macro::expanded_returns_result_to_stream_for_outer_reexpansion ... ok
test expand::tests::tests_macro::expanded_takes_literal_hash_without_ipn ... ok
test expand::tests::tests_macro::font_selector_meaning_fallback_matches_l3cctab_probe ... ok
test expand::tests::tests_macro::futurelet_captures_next_token ... ok
test expand::tests::tests_macro::futurelet_missing_control_sequence_recovers ... ok
test expand::tests::tests_macro::gdef_is_global ... ok
test expand::tests::tests_macro::global_def_persists ... ok
test expand::tests::tests_macro::global_def_survives_group_after_local_touch ... ok
test expand::tests::tests_macro::global_let_survives_group_after_csname_relax ... ok
test expand::tests::tests_macro::global_prefix_through_conditional_assign_target ... ok
test expand::tests::tests_macro::global_prefix_through_expandable_chain ... ok
test expand::tests::tests_macro::globaldefs_param_adjusts_assignment_scope ... ok
test expand::tests::tests_macro::hash_brace_keeps_trailing_space_out_of_string ... ok
test expand::tests::tests_macro::hash_brace_makes_last_param_brace_delimited ... ok
test expand::tests::tests_macro::ifx_character_alias_matches_literal_after_futurelet ... ok
test expand::tests::tests_macro::jobname_uses_host_supplied_name ... ok
test expand::tests::tests_macro::latex_hook_make_name_strips_internal_prefix ... ok
test expand::tests::tests_macro::latex_hook_normalize_use_e_keeps_names_inside_arguments ... ok
test expand::tests::tests_macro::let_alias ... ok
test expand::tests::tests_macro::let_equals_absorbs_cat10_token_source_is_next_token ... ok
test expand::tests::tests_macro::let_missing_control_sequence_recovers ... ok
test expand::tests::tests_macro::let_primitive_survives_redefinition ... ok
test expand::tests::tests_macro::let_to_char ... ok
test expand::tests::tests_macro::local_def_restored_at_group_end ... ok
test expand::tests::tests_macro::local_let_inside_math_group_does_not_leak ... ok
test expand::tests::tests_macro::lowercase_converts_active_char_keeping_active ... ok
test expand::tests::tests_macro::macro_definition_balances_non_brace_group_character ... ok
test expand::tests::tests_macro::macro_with_argument ... ok
test expand::tests::tests_macro::macro_with_two_arguments ... ok
test expand::tests::tests_macro::math_close_recovers_groups_before_later_let ... ok
test expand::tests::tests_macro::math_mode_lastbox_and_void_unhbox_recover_without_changing_mode ... ok
test expand::tests::tests_macro::math_recovery_does_not_report_through_align_silent_group ... ok
test expand::tests::tests_macro::math_shift_in_vtop_preserves_enclosing_display_and_box_scopes ... ok
test expand::tests::tests_macro::mathchardef_uses_actual_math_mode_after_nested_shift ... ok
test expand::tests::tests_macro::meaning_expands_to_meaning_text ... ok
test expand::tests::tests_macro::meaning_long_prefix_matches_pdftex_and_preserves_patchability ... ok
test expand::tests::tests_macro::meaning_protected_prefix ... ok
test expand::tests::tests_macro::misplaced_alignment_tab_char_alias_is_recovered ... ok
test expand::tests::tests_macro::misplaced_alignment_tab_in_math_mode_is_recovered_not_typeset ... ok
test expand::tests::tests_macro::nested_braces_in_argument ... ok
test expand::tests::tests_macro::nested_display_closing_condition_sees_restored_vtop_mode ... ok
test expand::tests::tests_macro::nested_param_in_macro_arg_repro ... ok
test expand::tests::tests_macro::newif_csname_string_if_prefix_matches ... ok
test expand::tests::tests_macro::newif_escapechar_minus1_string_no_leading_escape ... ok
test expand::tests::tests_macro::newif_iffoo_defines_true_and_false_conditions ... ok
test expand::tests::tests_macro::newif_ifus_at_zero_errors ... ok
test expand::tests::tests_macro::noalign_paired_brace_at_row_boundary_keeps_table ... ok
test expand::tests::tests_macro::noalign_param_brace_does_not_finish_halign ... ok
test expand::tests::tests_macro::noexpand_defers_expansion ... ok
test expand::tests::tests_macro::noexpand_leaves_macro_parameter_token_unprotected ... ok
test expand::tests::tests_macro::noexpand_survives_argument_handoff_inside_edef ... ok
test expand::tests::tests_macro::noexpand_triple_protects_endinput_inside_nested_edef ... ok
test expand::tests::tests_macro::noexpanded_the_survives_write_argument_handoff ... ok
test expand::tests::tests_macro::number_primitive_expands ... ok
test expand::tests::tests_macro::number_scan_skips_char_space_slot_in_sign_loop ... ok
test expand::tests::tests_macro::outer_forbidden_in_edef ... ok
test expand::tests::tests_macro::outer_forbidden_in_macro_argument ... ok
test expand::tests::tests_macro::outer_macro_normal_use_ok ... ok
test expand::tests::tests_macro::outer_prefix_parses ... ok
test expand::tests::tests_macro::par_error_recovers_math_groups_before_later_let ... ok
test expand::tests::tests_macro::param_afterassignment_fires ... ok
test expand::tests::tests_macro::param_assignment_and_the ... ok
test expand::tests::tests_macro::param_defaults ... ok
test expand::tests::tests_macro::param_global_scoped ... ok
test expand::tests::tests_macro::param_local_scoped_at_group_end ... ok
test expand::tests::tests_macro::protected_macro_not_expanded_in_edef ... ok
test expand::tests::tests_macro::protected_macro_not_expanded_in_write ... ok
test expand::tests::tests_macro::protected_macro_still_expands_normally ... ok
test expand::tests::tests_macro::romannumeral_expands_to_roman_digits ... ok
test expand::tests::tests_macro::runaway_at_eof_recovers_and_continues_parent_input ... ok
test expand::tests::tests_macro::show_and_tracingassigns_print_all_macro_prefixes ... ok
test expand::tests::tests_macro::simple_def_and_use ... ok
test expand::tests::tests_macro::stale_sink_math_without_vm_math_scope_does_not_localize_let ... ok
test expand::tests::tests_macro::string_active_char_yields_bare_char_not_slot_prefix ... ok
test expand::tests::tests_macro::string_of_csname_internal_space_keeps_space_catcode ... ok
test expand::tests::tests_macro::the_expands_value_macro_to_counter_register ... ok
test expand::tests::tests_macro::the_in_edef_expands ... ok
test expand::tests::tests_macro::the_jobname_expands_without_recursion ... ok
test expand::tests::tests_macro::the_meaning_expands_without_recursion ... ok
test expand::tests::tests_macro::the_reads_uc_sf_code_tables ... ok
test expand::tests::tests_macro::the_toks_frozen_group_chars_preserved ... ok
test expand::tests::tests_macro::the_toks_frozen_in_edef_deferred_execution ... ok
test expand::tests::tests_macro::the_toks_frozen_in_message_context ... ok
test expand::tests::tests_macro::the_toks_gaddto_macro_body_stays_frozen ... ok
test expand::tests::tests_macro::the_toks_still_executes_in_main_loop ... ok
test expand::tests::tests_macro::unexpanded_in_edef_keeps_tokens ... ok
test expand::tests::tests_macro::unprotected_macro_expands_in_edef ... ok
test expand::tests::tests_macro::xdef_expands_body_at_definition ... ok
test expand::tests::tests_macro::zero_param_macro_delimiter_mismatch_ignores_call ... ok
test expand::tests::tests_macro::zero_param_macro_delimiter_text_consumed_in_expansion_contexts ... ok
test expand::tests::tests_macro::zero_param_macro_delimiter_text_is_matched ... ok
test expand::tests::tests_message_scan::message_body_xpand_resolves_conditionals_and_the ... ok
test expand::tests::tests_message_scan::message_left_brace_scan_evaluates_conditionals ... ok
test expand::tests::tests_pdf_image::eps_size_reads_bbox_hires_first ... ok
test expand::tests::tests_pdf_image::hyperref_minimal_pdf_primitives_error_free ... ok
test expand::tests::tests_pdf_image::pdf_colorstack_push_pop_consumes_group ... ok
test expand::tests::tests_pdf_image::pdf_dest_and_startlink_consume_common_actions ... ok
test expand::tests::tests_pdf_image::pdf_minorversion_and_linkmargin_roundtrip ... ok
test expand::tests::tests_pdf_image::pdf_size_reads_mediabox ... ok
test expand::tests::tests_pdf_image::pdfliteral_direct_consumes_group_and_preserves_body_text ... ok
test expand::tests::tests_pdf_image::pdfobj_reserve_and_stream_consume_exact_arguments ... ok
test expand::tests::tests_pdf_image::pdfoutline_consumes_flexible_keyword_order_and_emits_stub ... ok
test expand::tests::tests_pdf_image::pdfoutline_emits_one_stub_special_per_call ... ok
test expand::tests::tests_pdf_image::pdfpageattr_roundtrips_as_toks_parameter ... ok
test expand::tests::tests_pdf_image::pdfrefximage_invalid_id_errors ... ok
test expand::tests::tests_pdf_image::pdfximage_depth_lifts_placeholder_box ... ok
test expand::tests::tests_pdf_image::pdfximage_hard_bounds_scan_and_scale ... ok
test expand::tests::tests_pdf_image::pdfximage_ids_increment_and_refximage_runs ... ok
test expand::tests::tests_pdf_image::pdfximage_missing_file_errors ... ok
test expand::tests::tests_pdf_image::pdfximage_registers_and_sets_last_id ... ok
test expand::tests::tests_pdf_image::pdfximage_skips_attr_page_and_pagebox_keywords ... ok
test expand::tests::tests_pdf_image::png_size_uses_phys_density ... ok
test expand::tests::tests_pdf_image::png_size_without_phys_is_72dpi ... ok
test expand::tests::tests_pdf_image::unknown_image_format_is_none ... ok
test expand::tests::tests_protrusion::fontcharwd_readable_in_integer_context ... ok
test expand::tests::tests_protrusion::microtype_protrusion_heir_chain_error_free ... ok
test expand::tests::tests_protrusion::pdf_protrudechars_adjustspacing_assign_read ... ok
test expand::tests::tests_protrusion::pdf_protrudechars_let_alias_chain ... ok
test expand::tests::tests_protrusion::pdf_spacing_params_registered_not_undefined ... ok
test expand::tests::tests_protrusion::pdffontexpand_swallow_args_and_optional_keywords ... ok
test expand::tests::tests_protrusion::pdfmatch_boolean_and_bad_pattern ... ok
test expand::tests::tests_protrusion::pdfmatch_microtype_patterns ... ok
test expand::tests::tests_protrusion::protrude_assignment_is_global_across_group ... ok
test expand::tests::tests_protrusion::rpcode_is_not_expandable_in_edef ... ok
test expand::tests::tests_protrusion::rpcode_readable_in_ifnum_operand ... ok
test expand::tests::tests_protrusion::scan_font_ident_expands_macro_before_font_slot ... ok
test expand::tests::tests_scan::advance_skip_repeated_count_factor_multirow_shape ... ok
test expand::tests::tests_scan::advance_skip_with_count_times_dimen_internal ... ok
test expand::tests::tests_scan::arg_scan_does_not_expand::braced_arg_lets_char_read_its_number ... ok
test expand::tests::tests_scan::arg_scan_does_not_expand::other_expandables_also_not_expanded_in_arg ... ok
test expand::tests::tests_scan::arg_scan_does_not_expand::undelimited_arg_takes_only_the_primitive_token ... ok
test expand::tests::tests_scan::backquote_probe_at_expansion_boundary_eof_is_recoverable ... ok
test expand::tests::tests_scan::case_convert_semantics::lowercase_maps_char_token ... ok
test expand::tests::tests_scan::case_convert_semantics::uppercase_keeps_multiletter_cs ... ok
test expand::tests::tests_scan::case_convert_semantics::uppercase_maps_char_token ... ok
test expand::tests::tests_scan::case_convert_semantics::uppercase_maps_digits_per_uccode_in_definition_body ... ok
test expand::tests::tests_scan::catcode_backquote_circumflex_control_symbol ... ok
test expand::tests::tests_scan::catcode_backquote_control_word ... ok
test expand::tests::tests_scan::catcode_backquote_syntax ... ok
test expand::tests::tests_scan::catcode_change_affects_later_input ... ok
test expand::tests::tests_scan::catcode_internal_int_reads_catcode ... ok
test expand::tests::tests_scan::dangling_backquote_at_eof_is_missing_number_zero ... ok
test expand::tests::tests_scan::delcode_assign_and_the ... ok
test expand::tests::tests_scan::dimen_scan_multiplies_internal_glue_param_width ... ok
test expand::tests::tests_scan::endline_space_ignored_when_char32_ignored ... ok
test expand::tests::tests_scan::glue_scan_accepts_internal_dimen ... ok
test expand::tests::tests_scan::glue_scan_accepts_internal_glue_params ... ok
test expand::tests::tests_scan::group_delimiter_alias_is_data_in_token_list_scan ... ok
test expand::tests::tests_scan::kern_plus_muskip_param_is_internal_dimen_with_incompatible_note ... ok
test expand::tests::tests_scan::latex_ltx_l301_sniff::l301_sniff_runs_without_undefined_cs ... ok
test expand::tests::tests_scan::latex_ltx_l301_sniff::line_ends_stay_silent_after_active_newline ... ok
test expand::tests::tests_scan::latex_thinspace_text_mode_no_missing_number ... ok
test expand::tests::tests_scan::lccode_assign_and_read ... ok
test expand::tests::tests_scan::lowercase_converts_all_char_catcodes ... ok
test expand::tests::tests_scan::lowercase_group_contains_relax_meaning_cs_as_data ... ok
test expand::tests::tests_scan::mathchardef_binds_cs ... ok
test expand::tests::tests_scan::mkern_muskip_param_keeps_mu_units ... ok
test expand::tests::tests_scan::muskip_scan_internal_dimen_incompatible_units ... ok
test expand::tests::tests_scan::number_scan_derefs_alias_to_target_meaning ... ok
test expand::tests::tests_scan::number_scan_hyphenchar_skewchar_font_integer ... ok
test expand::tests::tests_scan::number_scan_reads_internal_glue_param_width ... ok
test expand::tests::tests_scan::number_scan_sign_loop_keeps_free_fi_for_outer_machine ... ok
test expand::tests::tests_scan::number_scan_sign_loop_steps_fi_of_completed_frame ... ok
test expand::tests::tests_scan::number_scan_skips_false_branch_of_nested_romannumeral ... ok
test expand::tests::tests_scan::patterns_multi_and_unclosed_group_errors ... ok
test expand::tests::tests_scan::patterns_reads_group_and_forwards_text ... ok
test expand::tests::tests_scan::preamble_rshift_no_paragraph_leak ... ok
test expand::tests::tests_scan::scan_dimen_quantity_internal_rounding ... ok
test expand::tests::tests_scan::scan_left_brace_expandable_filler ... ok
test expand::tests::tests_scan::scantokens_rescans_text_with_current_catcodes ... ok
test expand::tests::tests_scan::setlength_skip_with_negative_count_factor ... ok
test expand::tests::tests_scan::string_active_char::string_of_active_char_has_no_escape_prefix ... ok
test expand::tests::tests_scan::string_active_char::string_of_char_token_is_bare ... ok
test expand::tests::tests_scan::string_active_char::string_of_control_seq_keeps_escape_prefix ... ok
test expand::tests::tests_scan::toks_body_group_alias_does_not_close_scan ... ok
test expand::tests::tests_scan::uppercase_param_text::mixed_delimiter_and_params_rendered ... ok
test expand::tests::tests_scan::uppercase_param_text::normal_params_still_rendered ... ok
test expand::tests::tests_scan::uppercase_param_text::uppercase_gdef_param_text_is_converted ... ok
test expand::tests::tests_scan::xcolor_rshift_delimited_fixedpoint ... ok
test expand::tests::tests_scan::xspaceskip_is_full_glue_internal_for_advance_and_readback ... ok
test expand::tests::the_bad_operand_recovers_to_zero ... ok
test expand::tests::the_parshape_internals_read_arm ... ok
test expand::tests::toks_assignment_and_the ... ok
test expand::tests::toks_assignment_emits_tracingassigns_line ... ok
test expand::tests::toks_register_copy_via_toksdef_cs ... ok
test expand::tests::too_many_end_groups_recovers ... ok
test expand::tests::toplevel_everypar_assignment_does_not_leak_save_stack ... ok
test expand::tests::tests_io_write::input_stack_macro_loop_expandafter_form_completes_35k_lines ... ok
test expand::tests::trip_lines_1_to_19_parse ... ok
test expand::tests::trip_opening_line_parses ... ok
test expand::tests::trip_full_standard_primitives_22 ... ok
test expand::tests::undefined_control_sequence_reports_and_recovers ... ok
test expand::tests::undefined_cs_in_macro_reports_caller_line ... ok
test expand::tests::undefined_cs_reports_line_context ... ok
test expand::tests_mdfive::multi_block_input ... ok
test expand::tests_mdfive::rfc1321_vectors ... ok
test font::tests::no_loader_errors ... ok
test incremental::tests::bench_edit_one_segment_vs_full ... ignored, 基准（M5 阶段二）：cargo test -p ntex-core --lib incremental -- --ignored --nocapture
test incremental::tests::checkpoint_roundtrip_restores_value_state ... ok
test incremental::tests::control_only_edit_does_not_reuse_cached_segment ... ok
test incremental::tests::csname_dependent_segment_is_conservatively_invalidated ... ok
test incremental::tests::deps_lexing_flags_csname_as_dynamic ... ok
test incremental::tests::deps_lexing_separates_reads_and_writes ... ok
test incremental::tests::edit_catcode_rollback_matches_full ... ok
test incremental::tests::edit_inside_unclosed_group_rolls_back_control_state ... ok
test incremental::tests::edit_keeps_injected_vfs ... ok
test incremental::tests::edit_later_segment_keeps_earlier_cache ... ok
test incremental::tests::edit_macro_definition_invalidates_dependent_segment ... ok
test incremental::tests::edit_out_of_range_is_error_not_panic ... ok
test incremental::tests::edit_related_definition_does_recompute ... ok
test incremental::tests::edit_rollback_then_earlier_edit_matches_full ... ok
test incremental::tests::edit_segments_never_run_before_is_error_free ... ok
test incremental::tests::edit_stateful_segment_rollback_matches_full ... ok
test incremental::tests::edit_sweep_all_segments_matches_full ... ok
test incremental::tests::edit_unrelated_definition_keeps_independent_segment ... ok
test incremental::tests::edits_never_restart_engine ... ok
test incremental::tests::end_segment_control_state_rejected_on_chain_delta ... ok
test incremental::tests::incremental_matches_full_across_many_documents ... ok
test incremental::tests::incremental_matches_full_two_segments ... ok
test incremental::tests::long_document_edit_reuses_most_segments ... ok
test incremental::tests::malformed_input_across_segments_no_panic ... ok
test expand::tests::unbounded_macro_recursion_hits_input_stack_limit ... ok
test incremental::tests::non_letter_macro_name_invalidation ... ok
test incremental::tests::register_write_invalidates_following_segments ... ok
test incremental::tests::segmentize_comment_only_line_is_boundary ... ok
test incremental::tests::segmentize_concatenation_is_identity ... ok
test incremental::tests::malformed_input_no_panic_and_matches_full ... ok
test incremental::tests::segmentize_explicit_par_line_is_boundary ... ok
test incremental::tests::segmentize_leading_blank_lines_merge_forward ... ok
test incremental::tests::segmentize_empty_input ... ok
test incremental::tests::segmentize_multiple_paragraphs ... ok
test incremental::tests::segmentize_no_split_inside_group ... ok
test incremental::tests::segmentize_single_paragraph_without_par ... ok
test incremental::tests::sync_reuse_of_stateful_segment_restores_its_effect ... ok
test incremental::tests::unclean_boundary_disables_cache_reuse ... ok
test incremental::tests::stale_error_anchor_does_not_leak_across_segments ... ok
test input::tests::active_char_becomes_control_seq ... ok
test input::tests::active_endlinechar_survives_line_start_and_skip_blanks ... ok
test input::tests::active_newline_keeps_line_ends_as_line_ends ... ok
test input::tests::blank_line_at_eof ... ok
test input::tests::blank_line_becomes_par ... ok
test input::tests::blank_line_with_leading_spaces_becomes_par ... ok
test input::tests::bytes_mode_keeps_single_byte_semantics ... ok
test input::tests::circumflex_escape_after_escape_char ... ok
test input::tests::circumflex_escape_decodes_char ... ok
test input::tests::circumflex_product_redispatches_no_token_cats ... ok
test input::tests::comment_line_produces_no_par ... ok
test input::tests::comment_line_then_blank_line_produces_par ... ok
test input::tests::comment_resets_to_line_start_ignoring_next_indent ... ok
test input::tests::comment_stops_at_physical_line_end_when_newline_recoded ... ok
test input::tests::comment_swallows_whole_line ... ok
test input::tests::consecutive_spaces_folded ... ok
test input::tests::control_symbol_single_char ... ok
test input::tests::control_word_swallows_following_spaces ... ok
test incremental::tests::unclosed_input_scan_divergence_is_documented_not_asserted ... ok
test input::tests::control_word_trailing_newline_yields_no_token_when_recoded ... ok
test input::tests::end_of_input_returns_none ... ok
test input::tests::decoded_circumflex_newline_is_active_data ... ok
test input::tests::escape_at_physical_eol_uses_endlinechar_and_skips_next_indent ... ok
test input::tests::invalid_byte_errors ... ok
test input::tests::leading_spaces_ignored ... ok
test input::tests::midline_eol_emits_canonical_space_regardless_of_space_catcode ... ok
test input::tests::newline_becomes_space ... ok
test input::tests::scans_control_word_and_group ... ok
test input::tests::space_then_newline_yields_one_space ... ok
test input::tests::trailing_comment_swallows_newline ... ok
test input::tests::utf8_mode_cjk_control_word ... ok
test input::tests::utf8_mode_circumflex_still_works ... ok
test input::tests::utf8_mode_comment_and_newline_unchanged ... ok
test input::tests::utf8_mode_merges_multibyte_into_single_token ... ok
test input::tests::utf8_mode_mixed_ascii_and_cjk ... ok
test input::tests::utf8_mode_orphan_continuation_falls_back_to_byte ... ok
test intern::tests::empty_table ... ok
test intern::tests::intern_assigns_sequential_ids ... ok
test intern::tests::intern_deduplicates ... ok
test intern::tests::lookup_and_name_round_trip ... ok
test macrodef::tests::macro_def_equality_ignores_code ... ok
test param::tests::initex_parameter_tables_keep_only_tex_web_engine_initializers ... ok
test macrodef::tests::macro_def_holds_params_and_body ... ok
test register::tests::dimen_formatting_matches_tex ... ok
test register::tests::glue_formatting_matches_tex ... ok
test register::tests::registers_default_zeroed ... ok
test register::tests::registers_restore_dirty_matches_fresh_replay ... ok
test register::tests::registers_restore_dirty_falls_back_to_import_baseline ... ok
test register::tests::registers_restore_dirty_preserves_all_glue_fields ... ok
test register::tests::registers_restore_dirty_replaces_shadow_table ... ok
test register::tests::unit_conversions_match_tex ... ok
test span::tests::bytepos_advance ... ok
test register::tests::registers_set_get ... ok
test span::tests::span_construction_and_len ... ok
test span::tests::span_merge_requires_same_source ... ok
test span::tests::span_rejects_reversed_bounds ... ok
test token::tests::char_layout_is_compact ... ok
test token::tests::char_round_trip ... ok
test token::tests::control_seq_round_trip ... ok
test token::tests::end_group_kind ... ok
test token::tests::from_raw_preserves_bits ... ok
test token::tests::macro_param_round_trip ... ok
test token::tests::max_charcode_fits ... ok
test token::tests::meaning_basic ... ok
test version::tests::version_counter_is_unique_and_never_zero ... ok
test version::tests::version_monotonic ... ok
test version::tests::versioned_bump_increments ... ok
test tests_wasm_clock::production_code_gates_wasm_unavailable_std_calls ... ok

test result: ok. 628 passed; 0 failed; 3 ignored; 0 measured; 0 filtered out; finished in 11.62s

     Running unittests src/lib.rs (/tmp/ntex-cron-target/debug/deps/ntex_layout-8a690eb1634425eb)

running 412 tests
test hyphen::tests::classic_hyphenation_matches_tex ... ok
test hyphen::tests::clone_shares_and_eq_covers_orphan_branch ... ok
test hyphen::tests::digit_before_letter_gap_position ... ok
test hyphen::tests::multiple_patterns_overlap_take_max ... ok
test hyphen::tests::no_matches_no_breaks ... ok
test hyphen::tests::odd_gaps_only ... ok
test hyphen::tests::parse_digit_after_letter_gap ... ok
test hyphen::tests::short_words_never_break ... ok
test hyphen::tests::trailing_digit_is_word_end_gap ... ok
test hyphen::tests::word_boundary_dot_patterns ... ok
test linebreak::tests::artificial_demerits_needs_sole_surviving_active ... ok
test linebreak::tests::badness_calibration ... ok
test linebreak::tests::cjk_adjacent_source_space_swallowed_only_between_cjk ... ok
test linebreak::tests::cjk_block_ranges ... ok
test linebreak::tests::cjk_breakable_truth_table ... ok
test linebreak::tests::cjk_glue_yields_breakpoints ... ok
test linebreak::tests::discretionary_ignored_when_word_fits ... ok
test linebreak::tests::discretionary_break_chosen_when_word_too_long ... ok
test linebreak::tests::em_dash_and_ellipsis_are_not_squeezed ... ok
test linebreak::tests::fil_glue_makes_line_acceptable ... ok
test linebreak::tests::fil_glue_single_line_when_fits ... ok
test linebreak::tests::knuth_plass_artificial_overfull_chain ... ok
test linebreak::tests::insert_cjk_glue_places_zero_width_glue_between_han ... ok
test linebreak::tests::knuth_plass_breaks_at_spaces ... ok
test linebreak::tests::knuth_plass_forced_break_splits ... ok
test linebreak::tests::knuth_plass_empty_input ... ok
test linebreak::tests::knuth_plass_keeps_trailing_glue ... ok
test linebreak::tests::knuth_plass_matches_brute_force ... ok
test linebreak::tests::knuth_plass_no_breaks_single_word ... ok
test linebreak::tests::knuth_plass_single_line_when_fits ... ok
test linebreak::tests::line_end_squeeze_discount_truth_table ... ok
test linebreak::tests::line_skips_make_initial_penalty_break_feasible ... ok
test linebreak::tests::parshape_width_and_indent_by_line ... ok
test linebreak::tests::squeeze_kern_between_consecutive_cjk_puncts ... ok
test linebreak::tests::squeeze_lets_line_end_punct_pack_one_more_char ... ok
test node::tests::discardable_classification ... ok
test node::tests::box_node_constructors_fix_dimensions ... ok
test node::tests::hbox_empty_is_zero ... ok
test node::tests::hbox_height_depth_are_max ... ok
test node::tests::hbox_width_is_sum ... ok
test node::tests::insertion_vert_break_keeps_taken_unscaled_after_vfil ... ok
test node::tests::sp_units_match_register ... ok
test node::tests::leaders_dimensions_come_from_inner_box ... ok
test node::tests::vbox_empty_is_zero ... ok
test node::tests::vbox_glue_kern_advance_natural_height ... ok
test node::tests::vbox_glue_between_boxes_flushes_pending_depth ... ok
test node::tests::vbox_total_is_sum_height_first_depth_remainder ... ok
test node::tests::vbox_width_is_max_of_box_rule_leader ... ok
test node::tests::vlist_width_ignores_glue_kern_and_counts_shift_and_leaders ... ok
test node::tests::vsplit_prune_passes_marks_and_inserts_before_first_rule ... ok
test node::tests::vsplit_to_maxdimen_voids_remainder_despite_interior_penalty ... ok
test node::tests::vsplit_top_keeps_discardables_adjacent_to_breakpoint ... ok
test node::tests::vsplit_uses_vert_break_and_prunes_break_material ... ok
test page::named_glue_tests::named_interline_glue_counts_toward_page_goal ... ok
test page::insert_regs_tests::insert_regs_cow_semantics ... ok
test typeset::incremental_tests::align_bulk_insert_class_registered ... ok
test typeset::incremental_tests::assembly_read_table_covers_page_state_and_marks ... ok
test typeset::incremental_tests::bench_edit_paragraph_vs_full ... ignored
test typeset::incremental_tests::bench_latex_fmt_edit_vs_full ... ignored
test typeset::incremental_tests::bench_marks_read_edit_vs_full ... ignored
test typeset::incremental_tests::adjacent_executed_segments_share_pre_post_snapshot ... ok
test typeset::incremental_tests::consecutive_macro_edits_match_full ... ok
test typeset::incremental_tests::consecutive_edits_match_full ... ok
test typeset::incremental_tests::dbg_first_diff ... ok
test typeset::incremental_tests::control_only_edit_rejects_cached_transcript ... ok
test typeset::incremental_tests::edit_first_macro_section_matches_full ... ok
test typeset::incremental_tests::edit_first_body_paragraph_matches_full ... ok
test typeset::incremental_tests::edit_macro_body_retypesets_only_referencing_segments ... ok
test typeset::incremental_tests::edit_last_paragraph_matches_full ... ok
test typeset::incremental_tests::edit_middle_paragraph_matches_full ... ok
test typeset::incremental_tests::edit_nested_macro_invalidates_only_closure_dependents ... ok
test typeset::incremental_tests::errors_do_not_panic_and_pipeline_stays_usable ... ok
test typeset::incremental_tests::external_io_table_covers_input_and_write_families ... ok
test typeset::incremental_tests::group_scoped_insert_regs_restore_after_material_rejects_reuse ... ok
test typeset::incremental_tests::group_scoped_topskip_restore_after_material_rejects_reuse ... ok
test typeset::incremental_tests::halign_cached_contribution_matches_fresh ... ok
test typeset::incremental_tests::holdinginserts_change_after_material_rejects_reuse ... ok
test typeset::incremental_tests::immediate_write_rollback_restores_vfs_bytes ... ok
test typeset::incremental_tests::incremental_fuzz::fuzz_oracle_detects_deliberate_divergence ... ok
test typeset::incremental_tests::edit_math_and_list_paragraphs_match_full ... ok
test typeset::incremental_tests::incremental_fuzz::incremental_fuzz_same_seed_is_deterministic ... ok
test typeset::incremental_tests::insert_regs_late_change_after_material_rejects_reuse ... ok
test typeset::incremental_tests::insert_regs_same_value_write_after_material_not_late ... ok
test typeset::incremental_tests::insert_regs_seeded_for_injected_segment ... ok
test typeset::incremental_tests::insert_regs_written_before_material_segment_reused_and_matches ... ok
test typeset::incremental_tests::io_state_diagnostic_fields_stay_lazy_scalars ... ok
test typeset::incremental_tests::late_insert_regs_rechecked_after_prefix_edit ... ok
test typeset::incremental_tests::late_layout_param_change_after_material_identity_edit_matches_base ... ok
test typeset::incremental_tests::incremental_fuzz::incremental_fuzz_random_edits_match_full ... ok
test typeset::incremental_tests::latex_fmt_compile_produces_pages ... ok
test typeset::incremental_tests::latex_fmt_hyphen_preload_breaks_long_word ... ok
test typeset::incremental_tests::latex_fmt_import_and_incremental_edit ... ok
test typeset::incremental_tests::latex_output_routine_assembly_read_not_reused ... ok
test typeset::incremental_tests::latex_output_routine_indirect_assembly_read_not_reused ... ok
test typeset::incremental_tests::latex_output_routine_mid_segment_break_falls_back ... ok
test typeset::incremental_tests::latex_tabular_and_multicolumn_render_pages ... ok
test typeset::incremental_tests::let_aliased_primitive_is_not_reused ... ok
test typeset::incremental_tests::macro_edit_then_edit_reused_segment_matches_full ... ok
test typeset::incremental_tests::marks_drift_does_not_reject_tail_only_read ... ok
test typeset::incremental_tests::marks_first_reuse_and_drift ... ok
test typeset::incremental_tests::marks_read_in_page_firing_segment_executes ... ok
test typeset::incremental_tests::marks_read_rejects_page_geometry_drift ... ok
test typeset::incremental_tests::marks_read_subsets_are_closed ... ok
test typeset::incremental_tests::mid_document_vsize_change_after_earlier_edit_matches_fresh ... ok
test typeset::incremental_tests::mixed_header_first_segment_identity_edit_matches_base ... ok
test typeset::incremental_tests::output_bulk_insert_class_registered ... ok
test typeset::incremental_tests::page_goal_drift_rejects_tail_read ... ok
test typeset::incremental_tests::page_last_kern_drift_rejects_kern_read_but_keeps_penalty_read ... ok
test typeset::incremental_tests::page_last_penalty_drift_rejects_penalty_read ... ok
test typeset::incremental_tests::page_reset_rebuild_rejects_tail_read ... ok
test typeset::incremental_tests::parshape_doc_word_edit_reuses_segments_and_matches_fresh ... ok
test typeset::incremental_tests::parshape_parameter_edit_invalidates_changed_region_only ... ok
test typeset::incremental_tests::parshape_parameter_edit_matches_fresh ... ok
test typeset::incremental_tests::pipeline_compile_matches_full_path ... ok
test typeset::incremental_tests::recompile_on_same_engine_after_end_is_not_empty ... ok
test typeset::incremental_tests::repeated_same_edit_is_stable ... ok
test typeset::incremental_tests::latex_output_routine_reuses_neutral_segments ... ok
test typeset::incremental_tests::ship_state_write_in_segment_rejects_reuse ... ok
test typeset::incremental_tests::segment_with_external_io_is_not_reused ... ok
test typeset::incremental_tests::side_effects_roundtrip_restores_every_field ... ok
test typeset::incremental_tests::tail_read_before_later_edit_is_reused ... ok
test typeset::incremental_tests::tail_read_drift_executes_and_matches_full ... ok
test typeset::incremental_tests::tail_read_has_box_drift_executes ... ok
test typeset::incremental_tests::tail_read_in_page_firing_segment_executes ... ok
test typeset::incremental_tests::topmark_inherits_and_drift_is_rejected ... ok
test typeset::incremental_tests::trace_control_state_rollback_matches_full_transcript ... ok
test typeset::incremental_tests::vsize_event_face_seeded_for_injected_segment ... ok
test typeset::incremental_tests::vsize_same_mirror_assignment_after_event_face_drift_rejects_reuse ... ok
test typeset::latex_detect_tests::commented_features_do_not_trigger ... ok
test typeset::latex_detect_tests::detects_latex_features ... ok
test typeset::latex_detect_tests::detects_latex_fragments ... ok
test typeset::latex_detect_tests::does_not_wrap_complete_documents_or_plain ... ok
test typeset::latex_detect_tests::math_fragments_load_amsmath_without_shifting_lines ... ok
test typeset::latex_detect_tests::plain_source_is_not_latex ... ok
test typeset::latex_detect_tests::wraps_fragment_and_keeps_line_numbers ... ok
test typeset::plain_format::tests::embedded_format_vfs_forwards_file_mtime ... ok
test typeset::incremental_tests::shipped_pages_shared_not_deep_copied ... ok
test typeset::spec_tests::speculative_caches_support_incremental_edit ... ok
test typeset::spec_tests::speculative_late_insert_regs_use_live_classes ... ok
test typeset::spec_tests::speculative_compile_matches_sequential ... ok
test typeset::spec_tests::speculative_matches_with_merged_segments ... ok
test typeset::spec_tests::speculative_matches_with_non_neutral_segments ... ok
test typeset::spec_tests::speculative_matches_with_output_routine ... ok
test typeset::spec_tests::speculative_matches_with_taint_segments ... ok
test typeset::spec_tests::speculative_rejects_group_topskip_after_material ... ok
test typeset::tests::automatic_parindent_on_paragraph_start ... ok
test typeset::tests::box_spec_to_sets_width ... ok
test typeset::tests::cjk_break_mode_controls_han_breakpoints ... ok
test typeset::tests::clearpage_tail_does_not_ship_blank_page ... ok
test typeset::tests::consecutive_spaces_collapse ... ok
test typeset::tests::control_space_after_digit_and_adjacent_spaces ... ok
test typeset::tests::control_space_ignores_spacefactor ... ok
test typeset::tests::control_space_in_math_mode_appends_glue ... ok
test typeset::tests::control_space_in_vertical_mode_starts_indented_paragraph ... ok
test typeset::tests::control_space_uses_spaceskip_param ... ok
test typeset::tests::dbg_trip_lines ... ignored
test typeset::tests::dimen_scan_swallows_trailing_space ... ok
test typeset::tests::empty_hbox ... ok
test typeset::tests::empty_input_gives_empty_main_list ... ok
test typeset::tests::expansion_inside_hbox ... ok
test typeset::tests::explicit_discretionary_hyphen_inserts_breakpoints ... ok
test typeset::tests::explicit_hyphen_gives_line_break ... ok
test typeset::tests::fmt_snapshot_preserves_typeset_behavior ... ok
test typeset::tests::fmt_snapshot_reenables_output_routine_in_layout ... ok
test typeset::tests::halign_row_null_vrule_resolves_to_row_height ... ok
test typeset::tests::hbox_of_chars ... ok
test typeset::tests::hbox_raise_uses_shift_for_height_and_depth ... ok
test typeset::tests::horizontal_fill_in_vmode_keeps_following_penalty_in_paragraph ... ok
test typeset::tests::host_cjk_break_default_reaches_layout_mirror ... ok
test typeset::tests::hrule_in_paragraph_ends_it_and_keeps_null_width ... ok
test typeset::tests::hyphenchar_override_gates_and_replaces_hyphen_glyph ... ok
test typeset::tests::hyphenmin_filters_breaks_by_fragment_size ... ok
test typeset::tests::hyphenmin_filters_exception_dictionary_breaks ... ok
test typeset::tests::indent_forces_paragraph_with_box ... ok
test typeset::tests::indent_inside_hbox ... ok
test typeset::tests::insert_accumulator_width_recomputed_from_appended_body ... ok
test typeset::tests::interline_uses_custom_baselineskip ... ok
test typeset::tests::interline_uses_lineskip_when_below_limit ... ok
test typeset::tests::kern_penalty_rule_in_hbox ... ok
test typeset::tests::last_items_after_page_builder_drains_outer_vlist ... ok
test typeset::tests::last_items_in_hbox_read_live_tail_for_the_and_scanners ... ok
test typeset::tests::lastskip_reads_only_tail_node ... ok
test typeset::tests::mark_aliases_class_zero ... ok
test typeset::tests::mark_query_keeps_control_sequence_tokens_out_of_text ... ok
test typeset::tests::marks_query_empty_without_state ... ok
test typeset::tests::marks_record_first_and_bot ... ok
test typeset::tests::mathchar_produces_char_node ... ok
test typeset::tests::moveleft_in_restricted_horizontal_mode_reports_tex_error ... ok
test typeset::tests::negative_parindent_becomes_kern ... ok
test typeset::tests::nested_hbox ... ok
test typeset::tests::noindent_suppresses_indent ... ok
test typeset::tests::overfull_only_when_shrink_insufficient ... ok
test typeset::tests::overfull_reported_when_shrink_insufficient ... ok
test typeset::tests::page_box_width_ignores_vertical_glue ... ok
test typeset::tests::par_after_vertical_inline_math_keeps_main_list ... ok
test typeset::tests::par_in_hbox_is_rejected ... ok
test typeset::tests::paragraph_closed_at_eof ... ok
test typeset::tests::paragraph_closure_by_par ... ok
test typeset::tests::paragraph_lines_include_left_right_skip ... ok
test typeset::tests::paragraph_single_line_when_fits ... ok
test typeset::tests::paragraph_wraps_at_hsize ... ok
test typeset::tests::param_scoped_affects_indent ... ok
test typeset::tests::patterns_event_builds_hyphenation_trie ... ok
test typeset::tests::patterns_hyphenates_word_across_lines ... ok
test typeset::tests::rotate_marks_inherits_bot_as_top ... ok
test typeset::tests::scoping_group_does_not_create_box ... ok
test typeset::tests::showbox_interline_glue_keeps_parameter_name ... ok
test typeset::tests::space_after_glue_or_penalty_ignored ... ok
test typeset::tests::space_at_hbox_start_appends_glue ... ok
test typeset::tests::space_becomes_glue ... ok
test typeset::tests::spacefactor_zero_rejected_without_panic ... ok
test typeset::tests::tests_align::align_mode_route_math_mode_halign_is_illegal ... ok
test typeset::tests::tests_align::align_mode_route_restricted_hmode_off_save ... ok
test typeset::tests::tests_align::halign_bgroup_egroup_alias_matches_char_form ... ok
test typeset::tests::tests_align::halign_cs_mac_param_splits_template ... ok
test typeset::tests::tests_align::halign_multispan_keeps_group_balance ... ok
test typeset::tests::tests_align::halign_natural_keeps_own_width ... ok
test typeset::tests::tests_align::halign_spread_extends_natural_width ... ok
test typeset::tests::tests_align::halign_to_locks_row_width_tabskip_absorbs ... ok
test typeset::tests::tests_align::periodic_halign_matches_explicit_columns ... ok
test typeset::tests::tests_align::valign_packs_columns_with_row_extents_and_tabskip ... ok
test typeset::tests::tests_box::alignment_cell_restores_local_box_but_keeps_global_assignment ... ok
test typeset::tests::tests_box::box255_copy_reads_page_queue ... ok
test typeset::tests::tests_box::box255_page_reads_dims_kind_and_vsplit ... ok
test typeset::tests::tests_box::box255_setbox_stores_back_into_page_queue ... ok
test typeset::tests::tests_box::box255_unvbox_preserves_page_children ... ok
test typeset::tests::tests_box::box255_void_reads_void_and_vsplit_is_silent ... ok
test typeset::tests::tests_box::box_register_dimensions_expand_inside_message ... ok
test typeset::tests::tests_box::box_register_void_errors ... ok
test typeset::tests::tests_box::end_inside_unclosed_group_and_cond_completes ... ok
test typeset::tests::tests_box::eof_inside_unclosed_group_and_cond_completes ... ok
test typeset::tests::tests_box::global_setbox_cancels_prior_group_restore ... ok
test typeset::tests::tests_box::internal_vtop_with_alignment_cell_list_omits_first_parskip ... ok
test typeset::tests::tests_box::math_unbox_checks_void_before_mode_and_preserves_incompatible_box ... ok
test typeset::tests::tests_box::unclosed_box_group_is_rejected ... ok
test typeset::tests::tests_box::vsplit_all_leaves_source_void ... ok
test typeset::tests::tests_box::vsplit_first_cut_extracts_first_and_last_marks_per_class ... ok
test typeset::tests::tests_box::vsplit_remainder_gets_splittopskip_on_both_cuts ... ok
test typeset::tests::tests_box::vsplit_second_cut_resets_marks_to_final_top ... ok
test typeset::tests::tests_box::vtop_first_paragraph_has_no_leading_parskip ... ok
test typeset::tests::tests_insert::glue_param_in_dimen_context_takes_width ... ok
test typeset::tests::tests_insert::held_over_insert_fires_at_prior_break_and_records_float_cost ... ok
test typeset::tests::tests_insert::held_over_insert_retry_does_not_replay_paragraph_penalty ... ok
test typeset::tests::tests_insert::insert255_redirects_to_zero_with_error ... ok
test typeset::tests::tests_insert::insert_body_typeset_and_split_params_preserved ... ok
test typeset::tests::tests_insert::insert_count_scaling_uses_count_over_thousand ... ok
test typeset::tests::tests_insert::insert_footnote_reaches_page_bottom_and_reserves_space ... ok
test typeset::tests::tests_insert::insert_inside_paragraph_reaches_register ... ok
test typeset::tests::tests_insert::insert_register_nonvoid_after_page_break ... ok
test typeset::tests::tests_insert::insert_unvbox_roundtrip_empties_register ... ok
test typeset::tests::tests_insert::let_to_char_cs_is_a_character_in_if_operands ... ok
test typeset::tests::tests_insert::page_break_moves_insert_out_of_page_box ... ok
test typeset::tests::tests_insert::paragraph_vadjust_precedes_following_held_over_insert ... ok
test typeset::tests::tests_insert::paragraph_vadjust_precedes_pending_natural_insert_retry ... ok
test typeset::tests::tests_insert::vfootnote_dispatch_closes_insert_group_and_ships_page ... ok
test typeset::tests::tests_math::bare_delimiter_builds_math_open_and_close_chars ... ok
test typeset::tests::tests_math::box_register_in_math_is_box_atom_for_aftergroup_array_body ... ok
test typeset::tests::tests_math::classed_operator_accepts_limit_controls_and_keeps_their_subtype ... ok
test typeset::tests::tests_math::consecutive_unbraced_math_accents_do_not_leave_pending_field ... ok
test typeset::tests::tests_math::display_big_op_width_includes_italic_correction ... ok
test typeset::tests::tests_math::display_math_runs_everydisplay_before_equation_body ... ok
test typeset::tests::tests_math::displaywidth_reads_hsize_inside_display ... ok
test typeset::tests::tests_math::displaywidth_stays_live_after_grouped_equation ... ok
test typeset::tests::tests_math::explicit_par_after_display_restarts_everypar ... ok
test typeset::tests::tests_math::math_accent_scans_nucleus_field ... ok
test typeset::tests::tests_math::math_accent_skew_shift_matches_pdftex ... ok
test typeset::tests::tests_math::math_accents_emit_centered_glyphs_and_nested_nuclei ... ok
test typeset::tests::tests_math::math_atop_has_no_rule ... ok
test typeset::tests::tests_math::math_bin_class_inserts_medskip ... ok
test typeset::tests::tests_math::math_caret_outside_math_rejected ... ok
test typeset::tests::tests_math::math_display_end_message ... ok
test typeset::tests::tests_math::math_display_formula ... ok
test typeset::tests::tests_math::math_display_inside_hbox_falls_back_to_inline_math ... ok
test typeset::tests::tests_math::math_display_long_skip_after_full_line ... ok
test typeset::tests::tests_math::math_display_paginated_smoke ... ok
test typeset::tests::tests_math::math_display_paragraph_continues_after_formula ... ok
test typeset::tests::tests_math::math_display_requires_double_dollar_end ... ok
test typeset::tests::tests_math::math_display_short_skip_after_short_line ... ok
test typeset::tests::tests_math::math_display_skips_configurable ... ok
test typeset::tests::tests_math::math_double_superscript_message ... ok
test typeset::tests::tests_math::math_double_superscript_rejected ... ok
test typeset::tests::tests_math::math_empty_inline_is_fine ... ok
test typeset::tests::tests_math::math_eqno_number_right_flushed_at_displaywidth ... ok
test typeset::tests::tests_math::math_fam_substitution_replaces_var_class_family ... ok
test typeset::tests::tests_math::math_field_requires_left_brace_message ... ok
test typeset::tests::tests_math::math_fraction_in_group ... ok
test typeset::tests::tests_math::math_fraction_over_builds_vbox ... ok
test typeset::tests::tests_math::math_fraction_with_scripts_in_sup ... ok
test typeset::tests::tests_math::math_group_script_field ... ok
test typeset::tests::tests_math::math_group_splices_into_list ... ok
test typeset::tests::tests_math::math_hfilneg_cancels_template_hfil ... ok
test typeset::tests::tests_math::math_ignores_spaces ... ok
test typeset::tests::tests_math::math_inline_formula_in_paragraph ... ok
test typeset::tests::tests_math::math_italic_correction_kern_after_ord_char ... ok
test typeset::tests::tests_math::math_italic_kern_sup_only_but_not_sub_only ... ok
test typeset::tests::tests_math::math_left_delimiter_uses_extensible_recipe_for_tall_body ... ok
test typeset::tests::tests_math::math_left_right_delimited ... ok
test typeset::tests::tests_math::math_left_right_dot_empty_delims ... ok
test typeset::tests::tests_math::math_left_right_message ... ok
test typeset::tests::tests_math::math_left_without_right_rejected ... ok
test typeset::tests::tests_math::math_missing_base_message ... ok
test typeset::tests::tests_math::math_nested_scripts_use_scriptscript_scale ... ok
test typeset::tests::tests_math::math_over_ambiguous_message ... ok
test typeset::tests::tests_math::math_over_ambiguous_rejected ... ok
test typeset::tests::tests_math::math_over_empty_denominator_is_fine ... ok
test typeset::tests::tests_math::math_over_outside_math_rejected ... ok
test typeset::tests::tests_math::math_overline_keeps_content ... ok
test typeset::tests::tests_math::math_penalty_inline_between_chars ... ok
test typeset::tests::tests_math::math_penalty_kept_in_formula ... ok
test typeset::tests::tests_math::math_primitive_outside_math_message ... ok
test typeset::tests::tests_math::math_radical_delimiter_glyph ... ok
test typeset::tests::tests_math::math_radical_large_variant_from_delcode ... ok
test typeset::tests::tests_math::math_radical_null_delimiter_null_box ... ok
test typeset::tests::tests_math::math_rel_class_inserts_thickmuskip ... ok
test typeset::tests::tests_math::math_right_without_left_rejected ... ok
test typeset::tests::tests_math::math_script_box_width_includes_scriptspace ... ok
test typeset::tests::tests_math::math_script_without_base_rejected ... ok
test typeset::tests::tests_math::math_single_char_field_is_legal ... ok
test typeset::tests::tests_math::math_sqrt_radical_box ... ok
test typeset::tests::tests_math::math_sqrt_single_atom ... ok
test typeset::tests::tests_math::math_style_affects_scale ... ok
test typeset::tests::tests_math::math_sub_and_superscript_both ... ok
test typeset::tests::tests_math::math_sub_then_sup_attach_to_same_base ... ok
test typeset::tests::tests_math::math_sup_rise_uses_fontdimen_sup1 ... ok
test typeset::tests::tests_math::math_sup_shift_uses_mathsy_sup2 ... ok
test typeset::tests::tests_math::math_superscript_builds_script_box ... ok
test typeset::tests::tests_math::math_textfont_family_uses_family_font ... ok
test typeset::tests::tests_math::math_thickmuskip_inserted_around_rel_with_texweb_mu_mult ... ok
test typeset::tests::tests_math::math_thinmuskip_em_scaled_in_layout ... ok
test typeset::tests::tests_math::math_unclosed_formula_relief ... ok
test typeset::tests::tests_math::math_unclosed_message ... ok
test typeset::tests::tests_math::math_underline_keeps_content ... ok
test typeset::tests::tests_math::math_vrule_dimensions ... ok
test typeset::tests::tests_math::math_vrule_kept_in_formula ... ok
test typeset::tests::tests_math::math_wide_accent_follows_tfm_larger_chain ... ok
test typeset::tests::tests_math::mathchoice_executes_four_lists_and_selects_current_style ... ok
test typeset::tests::tests_math::op_limit_switch_controls_script_placement ... ok
test typeset::tests::tests_page::adjusted_hbox_moves_vadjust_to_vertical_list ... ok
test typeset::tests::tests_page::count0_advances_between_pages ... ok
test typeset::tests::tests_page::count0_feeds_shipout_page_label ... ok
test typeset::tests::tests_page::count0_group_rollback_restores_mirror ... ok
test typeset::tests::tests_page::deadcycles_assignment_is_global_but_maxdeadcycles_is_scoped ... ok
test typeset::tests::tests_page::deadcycles_counts_and_resets_per_page ... ok
test typeset::tests::tests_page::deadcycles_gate_blocks_routine_and_ships_default ... ok
test typeset::tests::tests_page::deadcycles_is_assignable_internal_int ... ok
test typeset::tests::tests_page::empty_output_uses_default_routine ... ok
test typeset::tests::tests_page::end_inside_output_routine_is_recoverable ... ok
test typeset::tests::tests_page::first_insert_correction_glue_reduces_pagegoal ... ok
test typeset::tests::tests_page::global_assignment_inside_nested_group_marks_outer_entry_for_retaining ... ok
test typeset::tests::tests_page::global_vsize_retains_value_after_local_zero_assignment ... ok
test typeset::tests::tests_page::grouped_nonshipping_output_can_trip_deadcycles_gate ... ok
test typeset::tests::tests_page::holdinginserts_keeps_insert_out_of_box_register ... ok
test typeset::tests::tests_page::holdinginserts_preserves_full_insert_in_page_box ... ok
test typeset::tests::tests_page::local_assignment_after_global_restores_new_entry_then_retains_old ... ok
test typeset::tests::tests_page::nonshipping_output_reports_box255_and_retries_end_until_dead_cycle_gate ... ok
test typeset::tests::tests_page::output_local_restores_after_group ... ok
test typeset::tests::tests_page::output_routine_custom_header ... ok
test typeset::tests::tests_page::output_routine_shipout_box255_equals_default ... ok
test typeset::tests::tests_page::outputpenalty_glue_break_is_inf_penalty ... ok
test typeset::tests::tests_page::outputpenalty_persists_until_next_fire_up ... ok
test typeset::tests::tests_page::outputpenalty_six_tier_protocol ... ok
test typeset::tests::tests_page::page_label_defaults_to_zero ... ok
test typeset::tests::tests_page::page_label_truncates_at_first_zero_tail ... ok
test typeset::tests::tests_page::pagegoal_reads_empty_and_frozen_page_state ... ok
test typeset::tests::tests_page::resumed_contribution_reenters_output_before_outer_input ... ok
test typeset::tests::tests_page::setbox255_outside_output_does_not_reinject_outputpenalty ... ok
test typeset::tests::tests_page::shipout_of_constructed_box_resets_deadcycles ... ok
test typeset::tests::tests_page::shipout_transcribes_multi_count_page_without_tracing ... ok
test typeset::tests::tests_page::shipout_transcribes_zero_count_page_without_tracing ... ok
test typeset::tests::tests_page::source_eof_does_not_eject_residual_page ... ok
test typeset::tests::tests_page::tracingoutput_shipout_embeds_label_in_title_without_duplicate_line ... ok
test typeset::tests::tests_page::tracingoutput_transcribes_shipped_box_tree ... ok
test typeset::tests::tests_page::unvbox_without_shipout_reaches_deadcycles_gate ... ok
test typeset::tests::tests_page::zero_page_dimensions_are_assignments ... ok
test typeset::tests::tests_plain_format::embedded_hyphen_patterns_reach_builder_via_event ... ok
test typeset::tests::tests_plain_format::embedded_hyphen_tex_parses_into_pattern_trie ... ok
test typeset::tests::tests_plain_format::input_plain_resolves_via_embedded_vfs_without_local_files ... ok
test typeset::tests::tests_plain_format::local_plain_tex_wins_over_embedded ... ok
test typeset::tests::tests_plain_format::plain_format_builder_form ... ok
test typeset::tests::tests_plain_format::preload_hyphen_loads_patterns_without_plain ... ok
test typeset::tests::tests_plain_format::preload_off_by_default ... ok
test typeset::tests::tests_plain_format::preload_plain_newif_region_zero_definition_mismatch ... ok
test typeset::tests::tests_plain_format::preload_plain_reestablishes_plain_page_dimensions_from_initex_zeroes ... ok
test typeset::tests::tests_plain_format::preload_runs_before_user_source_and_allocates ... ok
test typeset::tests::tfm_at_scales_metrics ... ok
test typeset::tests::tfm_char_metrics_from_cmr10 ... ok
test typeset::tests::tfm_fonts_persist_across_typeset_calls ... ok
test typeset::tests::tfm_lig_kern_and_sfcode_applied ... ok
test typeset::tests::tfm_missing_font_errors ... ok
test typeset::tests::tfm_scaled_1200_matches ... ok
test typeset::tests::tfm_space_glue_from_font_params ... ok
test typeset::tests::tilde_and_citea_space_survive_penalty ... ok
test typeset::tests::unkern_preserves_discretionary_replacement_kern ... ok
test typeset::tests::unskip_unpenalty_unkern_remove_only_one_tail_node ... ok
test typeset::tests::vadjust_penalty_reaches_page_builder ... ok
test typeset::tests::vbox_builds_vertical_list ... ok
test typeset::tests::vbox_lines_get_interline_glue ... ok
test typeset::tests::vbox_move_shifts_affect_width_as_tex_vpackage ... ok
test typeset::tests::vcenter_axis_fallback_splits_at_center ... ok
test typeset::tests::vcenter_splits_height_depth_on_math_axis ... ok
test typeset::tests::vfil_in_paragraph_ends_it_implicitly ... ok
test typeset::tests::vfs_input_splits_document ... ok
test typeset::tests::vfs_read_then_write_roundtrip ... ok
test typeset::tests::vfs_write_flushed_on_shipout_boundary ... ok
test typeset::tests::vskip_appends_to_vertical_list ... ok
test typeset::tests::vskip_in_paragraph_ends_it_implicitly ... ok
test typeset::tests::vsplit_width_uses_vlist_width_with_child_shift ... ok
test typeset::tests::vtop_readjusts_height_depth ... ok
test typeset::tests::without_patterns_word_stays_whole ... ok
test typeset::tests::zero_empty_box_on_empty_page_is_discarded ... ok
test typeset::wasm_fonts_tests::registry_roundtrip ... ok
test typeset::spec_tests::speculative_matches_on_real_latex_document ... ok

test result: ok. 408 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out; finished in 26.12s


EXIT=0
```

### gate-quick

```text
$ cargo test -p ntex-layout --test incr_fuzz
   Compiling ntex-layout v0.1.0 (/home/ubuntu/NTex/crates/ntex-layout)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 4.67s
     Running tests/incr_fuzz.rs (/tmp/ntex-cron-target/debug/deps/incr_fuzz-5089c5a61cb90049)

running 12 tests
test incr_edit_fuzz_deep ... ignored
test incr_shape_b_deep ... ignored
test incr_edit_fuzz_quick ... ok
test incr_shape_c_deep ... ignored
test incr_shape_b_quick ... ok
test incr_shape_d_deep ... ignored
test incr_shape_c_quick ... ok
test incr_shape_e_deep ... ignored
test incr_shape_d_quick ... ok
test incr_shape_f_deep ... ignored
test incr_shape_e_quick ... ok
test incr_shape_f_quick ... ok

test result: ok. 6 passed; 0 failed; 6 ignored; 0 measured; 0 filtered out; finished in 8.34s


EXIT=0
```

### gate-deep

```text
$ cargo test -p ntex-layout --test incr_fuzz -- --ignored --test-threads=1
    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.19s
     Running tests/incr_fuzz.rs (/tmp/ntex-cron-target/debug/deps/incr_fuzz-5089c5a61cb90049)

running 6 tests
test incr_edit_fuzz_deep ... ok
test incr_shape_b_deep ... ok
test incr_shape_c_deep ... ok
test incr_shape_d_deep ... ok
test incr_shape_e_deep ... ok
test incr_shape_f_deep ... ok

test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 6 filtered out; finished in 147.65s


EXIT=0
```

### gate-clippy

```text
$ cargo clippy --workspace --exclude ntex-tauri --exclude ntex-studio --all-targets -- -D warnings
    Checking cfg-if v1.0.4
    Checking ntex-io v0.1.0 (/home/ubuntu/NTex/crates/ntex-io)
   Compiling unicode-ident v1.0.24
   Compiling proc-macro2 v1.0.107
   Compiling quote v1.0.47
    Checking ntex-core v0.1.0 (/home/ubuntu/NTex/crates/ntex-core)
    Checking ttf-parser v0.24.1
   Compiling version_check v0.9.5
   Compiling generic-array v0.14.7
    Checking typenum v1.20.1
    Checking ntex-font v0.1.0 (/home/ubuntu/NTex/crates/ntex-font)
    Checking ntex-format v0.1.0 (/home/ubuntu/NTex/crates/ntex-format)
    Checking ntex-layout v0.1.0 (/home/ubuntu/NTex/crates/ntex-layout)
   Compiling syn v3.0.3
    Checking block-buffer v0.10.4
    Checking crypto-common v0.1.7
    Checking digest v0.10.7
    Checking cpufeatures v0.2.17
    Checking sha2 v0.10.9
    Checking ntex-pkg v0.1.0 (/home/ubuntu/NTex/crates/ntex-pkg)
    Checking once_cell v1.21.4
    Checking bitflags v2.13.1
   Compiling libc v0.2.189
    Checking ntex-dvi v0.1.0 (/home/ubuntu/NTex/crates/ntex-dvi)
   Compiling libm v0.2.16
   Compiling autocfg v1.5.1
   Compiling cfg_aliases v0.2.2
   Compiling syn v2.0.119
   Compiling num-traits v0.2.19
   Compiling zerocopy v0.8.56
    Checking simd-adler32 v0.3.10
   Compiling thiserror v2.0.20
   Compiling thiserror-impl v2.0.20
    Checking adler2 v2.0.1
   Compiling crc32fast v1.5.1
   Compiling bytemuck_derive v1.12.0
   Compiling zerocopy-derive v0.8.56
    Checking bytemuck v1.25.2
    Checking miniz_oxide v0.9.1
    Checking smallvec v1.16.0
    Checking fastrand v2.5.0
    Checking arrayvec v0.7.8
    Checking flate2 v1.1.10
    Checking libloading v0.8.9
    Checking log v0.4.34
    Checking equivalent v1.0.2
   Compiling parking_lot_core v0.9.12
    Checking foldhash v0.2.0
    Checking allocator-api2 v0.2.21
    Checking hashbrown v0.16.1
   Compiling naga v29.0.4
   Compiling pkg-config v0.3.34
    Checking bit-vec v0.9.1
   Compiling ash v0.38.0+1.3.281
    Checking hashbrown v0.17.1
    Checking scopeguard v1.2.0
    Checking unicode-width v0.2.2
    Checking codespan-reporting v0.13.1
    Checking lock_api v0.4.14
    Checking indexmap v2.14.1
    Checking bit-set v0.9.1
   Compiling wayland-sys v0.31.11
    Checking half v2.7.1
    Checking spirv v0.4.0+sdk-1.4.341.0
   Compiling rustix v1.1.4
    Checking foldhash v0.1.5
    Checking raw-window-handle v0.6.2
   Compiling khronos-egl v6.0.0
    Checking rustc-hash v1.1.0
    Checking memchr v2.8.3
   Compiling getrandom v0.4.3
    Checking hexf-parse v0.2.1
    Checking aho-corasick v1.1.5
    Checking wgpu-types v29.0.4
    Checking hashbrown v0.15.5
    Checking parking_lot v0.12.5
    Checking dlib v0.5.3
   Compiling wgpu-hal v29.0.4
    Checking gpu-descriptor-types v0.2.0
    Checking linux-raw-sys v0.12.1
    Checking regex-syntax v0.8.11
    Checking presser v0.3.1
   Compiling anyhow v1.0.104
    Checking gpu-allocator v0.28.0
    Checking regex-automata v0.4.18
    Checking gpu-descriptor v0.3.2
    Checking wgpu-naga-bridge v29.0.4
    Checking ntex-pdf v0.1.0 (/home/ubuntu/NTex/crates/ntex-pdf)
    Checking polycool v0.4.0
    Checking font-types v0.12.4
    Checking ordered-float v5.5.0
    Checking glow v0.17.0
    Checking renderdoc-sys v1.1.0
    Checking profiling v1.0.18
    Checking read-fonts v0.41.0
    Checking kurbo v0.13.1
    Checking tempfile v3.27.0
    Checking regex v1.13.1
    Checking euclid v0.22.14
   Compiling wgpu-core v29.0.4
    Checking color v0.3.3
    Checking svg_fmt v0.4.5
    Checking utf8parse v0.2.2
    Checking similar v2.7.0
   Compiling litrs v1.0.0
    Checking linebender_resource_handle v0.1.1
    Checking peniko v0.6.1
   Compiling document-features v0.2.12
    Checking anstyle-parse v1.0.0
    Checking guillotiere v0.7.0
   Compiling vello_shaders v0.10.0
    Checking skrifa v0.44.0
    Checking wgpu-core-deps-windows-linux-android v29.0.4
   Compiling wgpu v29.0.4
    Checking anstyle v1.0.14
    Checking is_terminal_polyfill v1.70.2
    Checking anstyle-query v1.1.5
    Checking colorchoice v1.0.5
    Checking anstream v1.0.0
    Checking vello_encoding v0.10.0
    Checking ntex-test-support v0.1.0 (/home/ubuntu/NTex/crates/ntex-test-support)
    Checking miniz_oxide v0.8.9
    Checking fdeflate v0.3.7
    Checking static_assertions v1.1.0
    Checking strsim v0.11.1
    Checking futures-core v0.3.34
    Checking clap_lex v1.1.0
   Compiling heck v0.5.0
   Compiling clap_derive v4.6.4
    Checking clap_builder v4.6.6
    Checking futures-intrusive v0.5.0
    Checking png v0.18.1
   Compiling wasm-bindgen-shared v0.2.127
    Checking clap v4.6.6
    Checking pollster v1.0.1
    Checking vello v0.10.0
   Compiling rustversion v1.0.23
    Checking ntex-backend v0.1.0 (/home/ubuntu/NTex/crates/ntex-backend)
   Compiling bumpalo v3.20.3
   Compiling wasm-bindgen-macro-support v0.2.127
   Compiling wasm-bindgen v0.2.127
    Checking ntex-mcp v0.1.0 (/home/ubuntu/NTex/crates/ntex-mcp)
    Checking ntex-diff v0.1.0 (/home/ubuntu/NTex/crates/ntex-diff)
    Checking ntex-trip v0.1.0 (/home/ubuntu/NTex/crates/ntex-trip)
    Checking ntex-bench v0.1.0 (/home/ubuntu/NTex/crates/ntex-bench)
   Compiling wasm-bindgen-macro v0.2.127
    Checking ntex-wasm v0.1.0 (/home/ubuntu/NTex/crates/ntex-wasm)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 1m 33s

EXIT=0
```

### gate-build

```text
$ cargo build -p ntex-dvi
   Compiling typenum v1.20.1
   Compiling cpufeatures v0.2.17
   Compiling cfg-if v1.0.4
   Compiling generic-array v0.14.7
   Compiling crypto-common v0.1.7
   Compiling block-buffer v0.10.4
   Compiling digest v0.10.7
   Compiling sha2 v0.10.9
   Compiling ntex-pkg v0.1.0 (/home/ubuntu/NTex/crates/ntex-pkg)
   Compiling ntex-dvi v0.1.0 (/home/ubuntu/NTex/crates/ntex-dvi)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 6.93s

EXIT=0
```

### final-deep-seed1

```text
$ cargo test -q -p ntex-layout --test incr_fuzz incr_shape_e_deep -- --ignored --test-threads=1 --nocapture

running 1 test
incr fuzz E: seed=1311768467463790320 rounds=300 deep=true
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 11 filtered out; finished in 17.53s


EXIT=0
```

### final-deep-seed2

```text
$ cargo test -q -p ntex-layout --test incr_fuzz incr_shape_e_deep -- --ignored --test-threads=1 --nocapture

running 1 test
incr fuzz E: seed=1147797409030816545 rounds=300 deep=true
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 11 filtered out; finished in 17.87s


EXIT=0
```

### trip

```text
$ /tmp/ntex-cron-target/debug/ntex-dvi --no-plain --dump trip.fmt trip.tex
! Font \nullfont has only 7 fontdimen parameters.

l.21   \fontdimen12\nullfont=13pt % give the null font more parameters

! Improper \lccode.
l.26   \nonstopmode\lccode256-0\mathchardef\a="8000\def\a{ SCALED 3~2769}

! Bad mathchar code (32768).
! Missing number, treated as zero.
<to be read again>
                   \def
l.29   \def
           \on{1} \toksdef\tokens=256 \show\error...

A number should have been here; I inserted `0'.
(If you can't figure out why I needed to see a number,
look up `weird error' in the index to The TeXbook.)

> \errorstopmode=\errorstopmode.
> \font=.
> \pageshrink=0.0pt.
> \pagegoal=16383.99998pt.
\one \csname on line 60### begin list
### list 0 (mode Some(Vertical), 0 nodes)
### list 1 (mode Some(Horizontal), 26 nodes)
.\trip l
.\trip l
.\trip l
.\trip m
.\trip i
.\trip n
.\trip u
.\trip s
.\glue 4.0 plus 2.0 minus 1.0
.\trip 0
.\glue 4.0 plus 2.0 minus 1.0
.\trip f
.\trip i
.\trip l
.\trip l
.\glue 4.0 plus 2.0 minus 1.0
.\glue 4.0 plus 2.0 minus 1.0
.\glue 4.0 plus 1.998 minus 1.001
.\glue 4.0 plus 1.998 minus 1.001
.\glue 4.0 plus 1.998 minus 1.001
.\glue 4.0 plus 1.998 minus 1.001
.\glue 4.0 plus 1.998 minus 1.001
.\glue 4.0 plus 1.998 minus 1.001
.\glue 4.0 plus 1.998 minus 1.001
.\glue 4.0 plus 1.998 minus 1.001
.\glue 4.0 plus 1.998 minus 1.001
### list 2 (mode Some(RestrictedHorizontal), 0 nodes)
### list 3 (mode Some(Vertical), 0 nodes)
### list 4 (mode Some(Vertical), 0 nodes)
### list 5 (mode Some(Horizontal), 23 nodes)
.\glue -9.0
.\trip A (ligature 7A)
.\trip 1
.\trip 2 (ligature 11)
.\trip 1
.\glue 4.0 plus 1.998 minus 1.001
.\trip 1
.\trip 2 (ligature 11)
.\trip 1
.\glue 4.0 plus 2.0 minus 1.0
.\trip 1
.\trip 7 (ligature 1Z)
.\trip Z
.\trip 1
.\trip t (ligature pt)
.\kern3.0
.\trip s
.\glue 4.0 plus 2.0 minus 1.0
.\trip - (ligature )
.\trip p (ligature )
.\trip r (ligature -\x00qq)
.\trip q
.\glue 4.0 plus 2.0 minus 1.0
### end list
Overfull \hbox (3.0 too wide) in paragraph at lines 0--0

> \box0=
\hbox(37.0+0.0)x0.0
.\vbox(37.0+0.0)x0.0
..\glue 0.0
..\vbox(37.0+0.0)x0.0
...\hbox(7.0+1.0)x0.0
....\glue -9.0
....\trip A (ligature 7A)
....\trip 1
....\trip 2 (ligature 11)
....\trip 1
....\glue 7.0 plus 1.998 minus 1.001
....\trip 1
....\trip 2 (ligature 11)
....\trip 1
...\penalty 0
...\glue(\baselineskip) 9.0 plus 41.0
...\hbox(0.0+0.0)x0.0
....\trip 1
....\trip 7 (ligature 1Z)
....\trip Z
....\trip 1
....\trip t (ligature pt)
....\kern3.0
....\trip s
...\penalty -125
...\glue(\baselineskip) 10.0 plus 41.0
...\hbox(0.0+0.0)x0.0
....\trip - (ligature )
....\trip p (ligature )
....\trip r (ligature -\x00qq)
....\trip q
...\penalty 0
...\glue(\baselineskip) 10.0 plus 41.0
...\hbox(0.0+0.0)x0.0
....\trip 1
....\trip 2 (ligature 11)
....\trip 1
....\trip 2 (ligature 11)
....\trip 1
..\glue 0.0
! OK.
! Illegal unit of measure (pt inserted).

l.82   \scriptspace\if00-0.\fi\ifnum'\ifnum10=10 12="\fi

[0.0.0.0.11]
已写出 trip.fmt（2247214 字节，格式快照）
已写出 trip.dvi（177 字节，1 页，5 字体）

EXIT=0
```

### tripos

```text
$ /tmp/ntex-cron-target/debug/ntex-dvi --no-plain --fmt trip.fmt tripos.tex
#> \pagetotal=0.0pt.
> \pagegoal=16383.99998pt.
Overfull \hbox (2.0 too wide) in paragraph at lines 2--2

[0.0.0.0.11]
> \pagetotal=0.0pt.
> \pagegoal=16383.99998pt.
Overfull \hbox (2.0 too wide) in paragraph at lines 3--3

[0.0.0.0.11]
> \pagetotal=0.0pt.
> \pagegoal=16383.99998pt.
Overfull \hbox (2.0 too wide) in paragraph at lines 3--3

[0.0.0.0.11]
> \pagetotal=0.0pt.
> \pagegoal=16383.99998pt.
Overfull \hbox (2.0 too wide) in paragraph at lines 3--3

[0.0.0.0.11]
> \pagetotal=0.0pt.
> \pagegoal=16383.99998pt.
Overfull \hbox (2.0 too wide) in paragraph at lines 3--3

[0.0.0.0.11]
> \pagetotal=0.0pt.
> \pagegoal=16383.99998pt.
Overfull \hbox (2.0 too wide) in paragraph at lines 3--3

[0.0.0.0.11]
> \pagetotal=0.0pt.
> \pagegoal=16383.99998pt.
Overfull \hbox (2.0 too wide) in paragraph at lines 3--3

[0.0.0.0.11]
> \pagetotal=0.0pt.
> \pagegoal=16383.99998pt.
Overfull \hbox (2.0 too wide) in paragraph at lines 3--3

[0.0.0.0.11]
> \pagetotal=0.0pt.
> \pagegoal=16383.99998pt.
Overfull \hbox (2.0 too wide) in paragraph at lines 3--3

[0.0.0.0.11]
> \pagetotal=0.0pt.
> \pagegoal=16383.99998pt.
Overfull \hbox (2.0 too wide) in paragraph at lines 3--3

[0.0.0.0.11]
> \pagetotal=0.0pt.
> \pagegoal=16383.99998pt.
Overfull \hbox (2.0 too wide) in paragraph at lines 3--3

[0.0.0.0.11]
> \pagetotal=0.0pt.
> \pagegoal=16383.99998pt.
Overfull \hbox (2.0 too wide) in paragraph at lines 3--3

[0.0.0.0.11]
> \pagetotal=0.0pt.
> \pagegoal=16383.99998pt.
Overfull \hbox (2.0 too wide) in paragraph at lines 3--3

已写出 tripos.dvi（750 字节，12 页，5 字体）

EXIT=0
```

### trip-sha

```text
trip.dvi: 177 bytes sha256 3c4515d40506b71dd2ffab90734d37e13eedd2fe67ed641b879fcd8a790d040c
tripos.dvi: 750 bytes sha256 574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150
SHA_BASELINES_MATCH
```

### pkg

```text
$ /home/ubuntu/.venvs/pixtools/bin/python scripts/pkg-regression.py
== geometry   ntex ... 错=0 dvi=有 pdf=有 | gt ... 错=0 pdf=有 | PASS 文本层=100.0%
== amsmath    ntex ... 错=0 dvi=有 pdf=有 | gt ... 错=0 pdf=有 | PASS 文本层=95.9%
== amssymb    ntex ... 错=0 dvi=有 pdf=有 | gt ... 错=0 pdf=有 | PASS 文本层=100.0%
== booktabs   ntex ... 错=0 dvi=有 pdf=有 | gt ... 错=0 pdf=有 | PASS 文本层=100.0%
== multirow   ntex ... 错=0 dvi=有 pdf=有 | gt ... 错=0 pdf=有 | PASS 文本层=100.0%
== enumitem   ntex ... 错=0 dvi=有 pdf=有 | gt ... 错=0 pdf=有 | PASS 文本层=100.0%
== hyperref   ntex ... 错=0 dvi=有 pdf=有 | gt ... 错=0 pdf=有 | PASS 文本层=100.0%
== microtype  ntex ... 错=0 dvi=有 pdf=有 | gt ... 错=0 pdf=有 | PASS 文本层=96.7%
== array      ntex ... 错=0 dvi=有 pdf=有 | gt ... 错=0 pdf=有 | PASS 文本层=96.8%
== xcolor     ntex ... 错=0 dvi=有 pdf=有 | gt ... 错=0 pdf=有 | PASS 文本层=100.0%
== tabularx   ntex ... 错=0 dvi=有 pdf=有 | gt ... 错=0 pdf=有 | PASS 文本层=94.9%
== graphicx   ntex ... 错=0 dvi=有 pdf=有 | gt ... 错=0 pdf=有 | PASS 文本层=68.4%
== etoolbox   ntex ... 错=0 dvi=有 pdf=有 | gt ... 错=0 pdf=有 | PASS 文本层=94.7%

包             NTex错   DVI     页     GT错   GT页       文本层       像素差 判定
geometry          0     有     3       0     3    100.0%         - PASS
amsmath           0     有     1       0     1     95.9%         - PASS
amssymb           0     有     1       0     1    100.0%         - PASS
booktabs          0     有     1       0     1    100.0%         - PASS
multirow          0     有     1       0     1    100.0%         - PASS
enumitem          0     有     1       0     1    100.0%         - PASS
hyperref          0     有     1       0     1    100.0%         - PASS
microtype         0     有     1       0     1     96.7%         - PASS
array             0     有     1       0     1     96.8%         - PASS
xcolor            0     有     1       0     1    100.0%         - PASS
tabularx          0     有     1       0     1     94.9%         - PASS
graphicx          0     有     1       0     1     68.4%         - PASS
etoolbox          0     有     1       0     1     94.7%         - PASS

PASS 13/13（判定口径：ntex-dvi 写出 DVI 且 0 错）
负例 footmisc PASS（报错含包名+反查指引=True，未产 DVI=True）
基线报告 → /home/ubuntu/NTex/docs/pkg-regression-baseline.md

EXIT=0
```

### gate-fmt-diff

```text
cargo fmt --all EXIT=0
git diff --check EXIT=0
git diff --no-index --check /dev/null docs/archive/m5-stage6-blade22-parshape-reuse-2026-12-15.md EXIT=0
```

## 5. 残留与边界

本刀解除第二十一刀残留 #2 的 parshape 文档整篇重放闸。只宣称此类文档的词编辑
恢复段复用，未重新跑速度基准，不改变目标 100x 口径；参数编辑仍按逐段精确闸拒绝，
不是承诺任意文档的所有未编辑段都能复用。

`\input` VFS 注入随机编辑形状仍待办；第二十一刀已有的输出组内嵌套普通组参数恢复
保守置位、已用 insert 类历史集合的保守性不在本刀范围。没有新增简化/no-op，未改
诊断原语。`SideEffects` 形状字段与其捕获还原完全保留。

**新增登记（终审 review 指出的既有作用域缺口，非本刀引入）**：数学移位组（`$...$`）
在 VM 只压 `scope_stack`、不增 `group_level`（`expand/dispatch.rs`），`close_math_scope`
不恢复赋值，builder `enter_math` 也不保存形状——`$…\parshape…$` 的赋值会泄漏到公式外
（外有普通组时延迟到该组结束才恢复）。core 与 builder 在这条路径上同步泄漏而非失步，
但偏离 tex.web `math_shift_group` 的组作用域。已在 `docs/KNOWN-SIMPLIFICATIONS.md`
维护记录登记，后续单独成对补齐数学作用域保存/恢复，不在本刀扩大修复范围。

## 6. 主控验收、修复轮与独立复测

三轮独立 Codex（gpt-6-astra，只读）review + 主控验收/修复/复测：

1. **第一轮 review（12:10）→ 需先修（P1）**：core `exec_parshape` 直接覆盖
   `self.parshape` 并推 sink，无组级保存/恢复；`reuse_verdict` 的 `delta.is_empty()`
   快路只比 `entry_ctx_verdict`，不比 builder 形状 → `\parshape 1 0pt 260pt
   {\parshape 1 0pt 100pt}` 只改外层 `260pt→220pt` 后 core 留内层 100pt、builder
   按组恢复 220/260pt 失步，后续正文段同步放行会注入旧 260pt 行盒。修复：`SavedValue::Parshape`
   （retained）+ `exec_parshape` 统一单次消费 `is_global()`（含 `n<=0` 路径）→
   push/`invalidate_saved_parshape`/`set_parshape_global` + `restore` 臂 + 同步快路
   `side_pre` 比对；核心锁 `parshape_is_group_scoped_and_global_is_retained` +
   layout 锁 `parshape_group_scoped_assignment_edit_matches_fresh` /
   `parshape_global_inside_group_survives_group_end`，强化区域锁恢复后 `k+4` 复用断言。
2. **第二轮 review（16:05）→ 需先修（P1）**：`restore` 臂立即 `sink.set_parshape(prev)`
   早于 `sink.group_end` 的 `close_paragraph`（tex.web 先 `end_graf` 后 `unsave`）→
   `\parshape 1 0pt 200pt \vbox{\parshape 1 0pt 60pt \noindent …}` 的开放段落被外层
   形状折行。GT 探针（真 `tex`）：`\vbox(18.83331+0.0)x60.0` 两行。修复：`restore`
   臂只恢复 VM 镜像不推 sink；非静默组由 `group_end` 先收段后弹 `parshape_stack`，
   对齐单元静默组由 `align_cell_begin/end` 自管栈；新增几何锁
   `vbox_parshape_restores_after_paragraph_linebreak` / `parshape_align_cell_group_scope`
   （显式 rule/skip，不依赖 TFM）。
3. **终审第三轮 review（18:1x）→ 可继续，无 P0/P1**，4 条非阻塞建议及主控处置：
   - 对齐单元锁旧版检查 `halign` 之后，被外层 Align 组恢复掩盖（反事实不成立）→
     主控改写为「同一对齐的下一单元放 `\vbox` 正文」几何断言（形状正确回落 → vbox 宽
     200pt；泄漏 → 30pt/4 行），并亲跑反事实：临时撤去 `align_cell_begin/end` 推弹 →
     `parshape_align_cell_group_scope` 红（`(VBox, 1966080, 4)` = 30pt/4 行），恢复后绿。
   - 全局锁在 `font_preamble()` 为空时跳过局部/全局差异断言（环境弱化）→ 主控改用显式
     vrule/hskip 几何（60pt 两行 vs 恢复空形状后 200pt 单行），移除条件臂。
   - 数学移位组作用域缺口 → 登记 `docs/KNOWN-SIMPLIFICATIONS.md` 与 §5 残留（见上）。
   - 文档数字/过时结论 → 本节与 §1/§3 注、plan.md 统一为终审实测。

### 终审门禁原始输出（主控独立重建二进制、串行）

```text
cargo fmt --all -- --check                 EXIT=0
git diff --check                           EXIT=0
cargo build -p ntex-dvi                    EXIT=0
cargo test -q -p ntex-core -p ntex-layout --lib
  core:   test result: ok. 629 passed; 0 failed; 3 ignored
  layout: test result: ok. 412 passed; 0 failed; 4 ignored
cargo test -q -p ntex-layout --test incr_fuzz
  test result: ok. 6 passed; 0 failed; 6 ignored
NTEX_INCR_FUZZ_SEED=5644233218953922097  incr_shape_e_deep: ok. 1 passed (300 轮)
NTEX_INCR_FUZZ_SEED=1311768467463790320  incr_shape_e_deep: ok. 1 passed (300 轮)
NTEX_INCR_FUZZ_SEED=1147797409030816545  incr_shape_e_deep: ok. 1 passed (300 轮)
cargo clippy --workspace --exclude ntex-tauri --exclude ntex-studio --all-targets -- -D warnings
  Finished `dev` profile ...             EXIT=0
TRIP:   trip.dvi   177B  sha256 3c4515d40506b71dd2ffab90734d37e13eedd2fe67ed641b879fcd8a790d040c
tripos: tripos.dvi 750B  sha256 574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150
pkg-regression.py: PASS 13/13（负例 footmisc PASS；基线仅 HEAD/mtime 元数据更新）
```

反事实原始输出（临时撤 `align_cell_begin/end` 的 `parshape_stack` 推弹）：

```text
thread 'typeset::incremental_tests::parshape_align_cell_group_scope' panicked at ...:
单元内形状必须回落外层 200pt（下一单元 vbox 宽 200pt）；
dims=[..., (VBox, 1966080, 4), ..., (HBox, 19660800, 0)]
test result: FAILED. 0 passed; 1 failed
```

（`1966080 = 30pt×65536`；恢复正式实现后该测绿。）
