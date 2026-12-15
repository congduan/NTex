# M5 阶段六第二十一刀战报 —— insert 寄存器快照 / 注入播种 / 已用类时序闸

- 日期：2026-12-15
- 开工 HEAD：`43245f3`（第二十刀）；仅工作区修改，未 commit / push / stash / checkout / restore。
- 实施：Codex；主控验收：✅（本轮，见 §6）；独立 review：Codex 审查通道额度尽不可用，主控独立走读代行（见 §6）。

## 1. 根因与修法

第二十刀残留 #1：`SideEffects` 漏掉 `insert_regs`，缓存贡献注入不重放 VM 的
`count_changed` / `dimen_changed` / `skip_changed` 事件。页构建器处理 `Node::Ins`
时实时读镜像，旧缩放因子 / 最大高度 / 首次插入胶水导致断页记账与全量不同。

- `page.rs`：`InsertRegs::PartialEq` 每根 Rc 先指针判等，再切片值比较；未改数组
  零扫描，写时复制机制不变，无深拷贝快照。
- `typeset/incremental.rs`、`typeset/mod.rs`：`SideEffects.insert_regs` 捕获和还原
  同步；`seed_params_for_injection` 注入前对齐参数面和 insert 镜像。
  `matches` / `side_neutral` 自动涵盖三联寄存器，未为复用率放松正确性。
- `PageState.used_insert_classes`：Rc 共享 HashSet；主列表 `record_main_node`
  遇到 Ins 时登记，包含 `record_main=None` 的缓存注入。跟随整份 builder 克隆 / 回滚，
  按实际贡献推进，不由旧段后的副作用快照覆盖。
- `typeset/sink/page.rs`：三个事件在 set 前比较旧值；值变 + 该类已用 + 非输出组 +
  本段已有主列表材料，才置 `param_after_material`。组尾恢复经过相同事件通道。
  首次 Ins 前赋值可提前播种；未出现的类（LaTeX 临时寄存器）、同值写不置闸。
  已用类保守覆盖 hold-over 重试；未来段通过还原读到正确段后值。
- 投机路径无需另改：`SegSpecResult::adoptable` 已检查 `param_after_material`，
  新副作用字段也自动使 fork 写寄存器时的 `neutral` 比较变严。

改动定位（交付工作区行号）：`page.rs:65–75`；`typeset/incremental.rs:324–352,1389`；
`typeset/mod.rs:791–807,913,1219,1533–1544,1616–1639,1927–1938`；
`typeset/sink/page.rs:3–21,80–113`；`typeset/incremental_tests.rs:3351–3449`。
文档交付含本战报、plan.md §0.1 / §2 / 阶段六待办第 2 条，以及双语 README 的 21 刀。

## 2. 通道证据与简报假设修正

页树 oracle 使用全量 `compile`；四个共用辅助函数的测试还创建全新实例再次全量编译，
先验证基线确定性，再比较增量逐位页树。所有页树断言都先于拒绝原因断言。
没有按猜测改写任何既有测试期望。

**证伪：补上段后还原后，原纯头定义段探针在只删除播种行时仍绿。**
原形状 header-only 段的寄存器可在注入结束还原，下一段材料仍读到正确值。
因此将原探针改名固化时，去掉寄存器定义后的一条空行，让段 0 同时包含头定义和
首批材料，保留段 0 真复用、reused > 0、至少两页与页树相等四个约束。
现在单独删播种行必红，但不是简报预期的 4 vs 5 页：实测 **5 vs 5 页，p0 高
1310720 vs 0**。这是有效几何差异，不能只以页数判等。

辅助探针首次用 `% target` 注释找段，被 segmentize 切为独立注释段；改为查找同时
包含 `count200` 与 `hbox` 的实际材料段后，拒绝原因检查定位正确。

## 3. 五把锁与亲跑反事实

反事实通过临时改动单个生产条件运行测试，随后用内存中保存的当前工作区内容恢复；
未使用 git restore / checkout。三个反事实批次均退出 101，恢复修复后全部绿。

| 回归锁 | 反事实 | 首个失败的可观测结果 |
|---|---|---|
| `insert_regs_seeded_for_injected_segment` | 只删除注入播种 insert_regs 一行 | 页数 5 vs 5；p0 高 1310720 vs 0 |
| `insert_regs_late_change_after_material_rejects_reuse` | 关闭 insert 寄存器时序闸 | 页数 11 vs 9；p0 高 2621440 vs 3276800 |
| `group_scoped_insert_regs_restore_after_material_rejects_reuse` | 同上 | 页数 7 vs 9；p0 高 3276800 vs 2621440 |
| `insert_regs_written_before_material_segment_reused_and_matches` | 只删除注入播种 insert_regs 一行 | 页数 6 vs 6；p0 高 3276800 vs 4587520 |
| `insert_regs_same_value_write_after_material_not_late` | 将 changed 条件改为恒真 | 目标材料段被误拒，复用断言红 |

### 反事实原始输出

#### 移除注入播种

```text

running 6 tests
...
thread 'typeset::incremental_tests::insert_regs_seeded_for_injected_segment' (1423153) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3374:9:
insert_regs 滞后：页数 5 vs 5；首个差异页 p0: got(w=13107200,h=1310720,d=0,children=[Box(BoxNode { kind: HBox, width: 13107200, height: 655360, depth: 0, shift: 0, children: [Char { font: FontId(1), charcode: 80, width: 446010, height: 447828, depth: 0 }, Char { font: FontId(1), charcode: 114, width: 256683, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 98, width: 364090, height: 455111, depth: 0 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Glue { name: None, width: 2916350, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 48, width: 327681, height: 422343, depth: 0 }, Glue { name: None, width: 2916349, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Glue { name: None, width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }] })]) vs want(w=13107200,h=0,d=0,children=[Box(BoxNode { kind: HBox, width: 13107200, height: 655360, depth: 0, shift: 0, children: [Char { font: FontId(1), charcode: 80, width: 446010, height: 447828, depth: 0 }, Char { font: FontId(1), charcode: 114, width: 256683, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 111, width: 327681, height: 282168, depth: 0 }, Char { font: FontId(1), charcode: 98, width: 364090, height: 455111, depth: 0 }, Kern { width: 18205 }, Char { font: FontId(1), charcode: 101, width: 291271, height: 282168, depth: 0 }, Glue { name: None, width: 2916350, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Char { font: FontId(1), charcode: 48, width: 327681, height: 422343, depth: 0 }, Glue { name: None, width: 2916349, stretch: 109226, shrink: 72818, stretch_order: 0, shrink_order: 0 }, Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Glue { name: None, width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }] })])
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
 3/6
typeset::incremental_tests::insert_regs_seeded_for_injected_segment --- FAILED
.
thread 'typeset::incremental_tests::insert_regs_written_before_material_segment_reused_and_matches' (1423167) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3402:9:
insert geometry: pages 6 vs 6; 首个差异页 p0: got(w=655360,h=3276800,d=0,children=[Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Glue { name: Some("lineskip"), width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }]) vs want(w=655360,h=4587520,d=0,children=[Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Glue { name: Some("lineskip"), width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }])
 5/6
typeset::incremental_tests::insert_regs_written_before_material_segment_reused_and_matches --- FAILED

failures:

failures:
    typeset::incremental_tests::insert_regs_seeded_for_injected_segment
    typeset::incremental_tests::insert_regs_written_before_material_segment_reused_and_matches

test result: FAILED. 4 passed; 2 failed; 0 ignored; 0 measured; 399 filtered out; finished in 0.21s

error: test failed, to rerun pass `-p ntex-layout --lib`
```

#### 关闭时序闸

```text

running 6 tests
.
thread 'typeset::incremental_tests::group_scoped_insert_regs_restore_after_material_rejects_reuse' (1423474) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3402:9:
insert geometry: pages 7 vs 9; 首个差异页 p0: got(w=655360,h=3276800,d=0,children=[Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Glue { name: Some("lineskip"), width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }]) vs want(w=655360,h=2621440,d=0,children=[Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Glue { name: Some("lineskip"), width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }])
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

thread 'typeset::incremental_tests::insert_regs_late_change_after_material_rejects_reuse' (1423475) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3402:9:
insert geometry: pages 11 vs 9; 首个差异页 p0: got(w=655360,h=2621440,d=0,children=[Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Glue { name: Some("lineskip"), width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }]) vs want(w=655360,h=3276800,d=0,children=[Box(BoxNode { kind: HBox, width: 655360, height: 655360, depth: 0, shift: 0, children: [Rule { width: 655360, height: 655360, depth: 0 }] }), Glue { name: Some("lineskip"), width: 0, stretch: 0, shrink: 0, stretch_order: 0, shrink_order: 0 }])
 1/6
typeset::incremental_tests::group_scoped_insert_regs_restore_after_material_rejects_reuse --- FAILED
typeset::incremental_tests::insert_regs_late_change_after_material_rejects_reuse --- FAILED
...
failures:

failures:
    typeset::incremental_tests::group_scoped_insert_regs_restore_after_material_rejects_reuse
    typeset::incremental_tests::insert_regs_late_change_after_material_rejects_reuse

test result: FAILED. 4 passed; 2 failed; 0 ignored; 0 measured; 399 filtered out; finished in 0.19s

error: test failed, to rerun pass `-p ntex-layout --lib`
```

#### 取消同值过滤

```text

running 6 tests
....
thread 'typeset::incremental_tests::insert_regs_same_value_write_after_material_not_late' (1423835) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3410:13:
rejects=[None, None, Some("段内材料之后变更排版参数：注入无法按时点复现"), None, Some("被编辑段（必算）")]
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
 4/6
typeset::incremental_tests::insert_regs_same_value_write_after_material_not_late --- FAILED
.
failures:

failures:
    typeset::incremental_tests::insert_regs_same_value_write_after_material_not_late

test result: FAILED. 5 passed; 1 failed; 0 ignored; 0 measured; 399 filtered out; finished in 0.20s

error: test failed, to rerun pass `-p ntex-layout --lib`
```

### 恢复修复后的原始输出

```text

running 6 tests
test page::insert_regs_tests::insert_regs_cow_semantics ... ok
test typeset::incremental_tests::insert_regs_late_change_after_material_rejects_reuse ... ok
test typeset::incremental_tests::group_scoped_insert_regs_restore_after_material_rejects_reuse ... ok
test typeset::incremental_tests::insert_regs_seeded_for_injected_segment ... ok
test typeset::incremental_tests::insert_regs_same_value_write_after_material_not_late ... ok
test typeset::incremental_tests::insert_regs_written_before_material_segment_reused_and_matches ... ok

test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 399 filtered out; finished in 0.19s

```

## 4. 门禁原始输出

所有 cargo 构建 / 测试串行，`CARGO_TARGET_DIR=/tmp/ntex-cron-target`。
未跑全 workspace 测试；clippy 按要求排除 GUI 两 crate。既有测试期望零改动；
`latex_output_routine_*` 四把与 `speculate_tests` 均包含于 lib 全绿结果，发行 fmt / TeX
资产存在（非缺件跳过）。原 LaTeX 复用下限 ≥5 的断言通过；本刀未重跑性能基准，
不宣称复用率或耗时与上一刀逐数相等。

```text

running 631 tests
..............................................i.i...................................... 87/631
....................................................................................... 174/631
....................................................................................... 261/631
....................................................................................... 348/631
....................................................................................... 435/631
....................................................................................... 522/631
..i.................................................................................... 609/631
......................
test result: ok. 628 passed; 0 failed; 3 ignored; 0 measured; 0 filtered out; finished in 18.88s


running 405 tests
........................................................iii............................ 87/405
.............................................................i......................... 174/405
....................................................................................... 261/405
....................................................................................... 348/405
.........................................................
test result: ok. 401 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out; finished in 34.15s


running 12 tests
ii.i.i.i.i..
test result: ok. 6 passed; 0 failed; 6 ignored; 0 measured; 0 filtered out; finished in 11.25s


running 6 tests
......
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 6 filtered out; finished in 129.29s

```

```text
    Checking ntex-layout v0.1.0 (/home/ubuntu/NTex/crates/ntex-layout)
    Checking ntex-dvi v0.1.0 (/home/ubuntu/NTex/crates/ntex-dvi)
    Checking ntex-test-support v0.1.0 (/home/ubuntu/NTex/crates/ntex-test-support)
    Checking ntex-backend v0.1.0 (/home/ubuntu/NTex/crates/ntex-backend)
    Checking ntex-mcp v0.1.0 (/home/ubuntu/NTex/crates/ntex-mcp)
    Checking ntex-wasm v0.1.0 (/home/ubuntu/NTex/crates/ntex-wasm)
    Checking ntex-trip v0.1.0 (/home/ubuntu/NTex/crates/ntex-trip)
    Checking ntex-diff v0.1.0 (/home/ubuntu/NTex/crates/ntex-diff)
    Checking ntex-bench v0.1.0 (/home/ubuntu/NTex/crates/ntex-bench)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 10.32s
```

`cargo build -q -p ntex-dvi` 与复制命令均 exit=0。

```text
已写出 trip.fmt（2247214 字节，格式快照）
已写出 trip.dvi（177 字节，1 页，5 字体）
DUMP_RC=0

已写出 tripos.dvi（750 字节，12 页，5 字体）
TRIPOS_RC=0
-rw-rw-r-- 1 ubuntu ubuntu 177 Dec 15 04:16 /tmp/b21run/trip.dvi
-rw-rw-r-- 1 ubuntu ubuntu 750 Dec 15 04:16 /tmp/b21run/tripos.dvi
3c4515d40506b71dd2ffab90734d37e13eedd2fe67ed641b879fcd8a790d040c  /tmp/b21run/trip.dvi
574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150  /tmp/b21run/tripos.dvi
```

最后再次 `cargo fmt --all` 与 `git diff --check`，均 exit=0：

```text
FMT_OK
```

宏包回归原始输出（exit=0）：

```text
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
```

`docs/pkg-regression-baseline.md` 仅 HEAD / 二进制 mtime 元数据变化，按要求保留。


## 5. 残留与边界

本刀关闭第二十刀残留 #1。`\input` VFS 注入随机编辑形状、`\parshape` 文档保守
整篇重放、输出组内嵌套普通组的参数恢复可能保守多置位仍为既有余项。
已用类集合持续记录历史出现过的类，可能保守拒绝已无挂起插入物的类变更；这是本刀
指定的安全口径，不据此缩窄时序闸。未新增依赖，未改诊断原语，未跑全 workspace 测试。

## 6. 主控验收与 review 结论（2026-12-15）

### 6.1 战报滞后与主控发现的 P1

本战报写于 04:17；之后工作区在 06:15/06:20 又有追加：新增 4 把锁（前缀编辑后按活类
复验 `late_insert_regs_rechecked_after_prefix_edit`、output/halign 批量入口登记 ×2、
投机活类复验 `speculative_late_insert_regs_use_live_classes`），并在
`speculate.rs::SegSpecResult::adoptable` 把新检查写成了
`&& !(false && self.late_insert_regs.iter().any(...))`——硬编码禁用，导致它自己的
测试 `speculative_late_insert_regs_use_live_classes` 红（当前树实测
`活类 200 应拒绝投机采纳`）。主控验收时发现并修为真正的活类交集拒绝：

```rust
&& !self
    .late_insert_regs
    .iter()
    .any(|idx| used_insert_classes.contains(idx))
```

修后 `cargo fmt --all`，当前树 409 个 layout lib 测试 = 405 passed + 4 ignored（0 failed）。
本刀回归锁合计 10 把：5 把有反事实实跑（§3 表）+ 4 把追加锁 + 1 把
`page::insert_regs_tests::insert_regs_cow_semantics`。

### 6.2 独立 review 通道状态

- 按流程尝试 Codex review（`codex exec --sandbox danger-full-access --skip-git-repo-check`，
  只读简报 /tmp/blade21-review-brief.md）：**通道不可用**——`ERROR: Your workspace is
  out of credits`（exit 1，日志 /tmp/blade21-review.log）。
- 按 skill 11-01 用户指令「不要用 Claude code 进行 review」，不改用 Claude Code。
- 处置：登记通道不可用，由主控做独立走读 review + 全量原始输出复跑（cron prompt
  「review 通道不可用 → 登记 + 验证原始输出作主控复测依据」条款）。主控走读逐项：
  ①`SideEffects` 捕获/还原/播种三处 `insert_regs` 字段集一致，`PartialEq` Rc 指针快路
  + 切片值比较足够（写时 CoW 保快照旧值）；②`used_insert_classes` 登记覆盖
  `append`/`push_node`/group_end 批量/output 回投/缓存注入/投机 fork（CoW 不污染主
  builder），整份 builder 回滚（guard/LayoutBoundary）随 NodeBuilder 克隆还原，不在
  SideEffects 属有意（只保守增长）；③时序闸口径充分：材料后改已用类拒绝；类在同段
  首次使用时 record_main_node 先登记，故「先 Ins 后改值」也能拒；「先改值后材料/后续
  段才用」允许复用安全（播种段后镜像）；投机发射用 s0 集合但采纳期逐段用活集合复验、
  拒即终止窗口走执行路径；④新增测试未改既有期望、判据以全新全量 compile 页树对拍。

### 6.3 主控复测原始结果

- `cargo test -p ntex-core -p ntex-layout --lib`：core `628 passed; 0 failed; 3 ignored`；
  layout `405 passed; 0 failed; 4 ignored`。
- `cargo test -p ntex-layout --test incr_fuzz`：quick `6 passed; 0 failed; 6 ignored`；
  `-- --ignored --test-threads=1`：deep `6 passed; 0 failed; 0 ignored`（152.9s）。
  注：deep 并发跑会因本机线程资源限制在 `thread/functions.rs:131` 失败（环境非代码），
  串行全绿。
- `cargo clippy --workspace --exclude ntex-tauri --exclude ntex-studio --all-targets -- -D warnings`：exit 0。
- TRIP（`--no-plain` 为必需：无该旗标会走 plain 预载，得到 251B/55 字体假形）：
  `trip.dvi` 177B/1 页/5 字体 sha256 `3c4515d4…d040c`；`tripos.dvi` 750B/12 页/5 字体
  sha256 `574045fb…c150`——与第二十刀基线逐字节一致。
- `scripts/pkg-regression.py`：PASS 13/13，负例 footmisc PASS。
- `cargo fmt --all` + `git diff --check` 通过。
