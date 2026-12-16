# M5 阶段六第二十六刀勘察战报 —— 参数槽级归因（WIP / 止损，未提交）

- 日期：2026-12-16；开工 HEAD：`60e1949`，main。
- `git status --short` 开工无输出；`git fetch origin` 成功无输出；
  `git rev-list --left-right --count HEAD...origin/main` 原始输出 `0\t0`。
- 未 commit / push / stash / reset / checkout。cargo 全部串行，统一
  `CARGO_TARGET_DIR=/tmp/ntex-cron-target`；未跑 make check。
- 依用户硬规则 7「证据不支持前提时不要造提交：留 WIP + 可粘贴报告」止损。
  这不是断言参数归因在架构上永远不可实现，而是证明本简报的两个归因条件不足，
  本轮尚未建立覆盖 VM 隐式读取的完整归因，不能安全解除现有全局闸。

## 1. 根因与目标

目标仍是让非布局读取参数编辑的 33 段文档从 executed=32 变为 2，且逐位等于全量。
本轮没有实现收益优化，也没有把待办标为完成；生产语义保持 HEAD 原状。

### 1.1 假设核查与偏离简报

| 假设 | 证据与结论 |
|---|---|
| A1 | `rg -n 'value_differs' crates/`：core engine.rs:526、layout incremental.rs:1996/2249 是三个决策入口；另有 ChainDelta 构造、is_empty、layout debug recheck，未来改字段也要同步。snapshot.rs:412 仍整体比 params。 |
| A2 | **不完全成立**。expand/free.rs:167-168 明确写 `pdfrandomseed` 用 misc 64 但不入 int_param_index；实际读取在 save.rs:611、scan.rs:641，写入为 primitive.rs:248。不能仅靠 param_kind_of / int_param_index / PrevDepth 三路覆盖所有参数。 |
| A3 | 机械核对 Params 55 字段 = 54 具名字段 + misc；get/set 54 具名映射一致；misc 两端均直接索引，合法范围 0..71。未发现隐藏字段或 get/set 漏项。首个正则漏算两条多行胶水 set 臂，加入可选花括号/空白后 54/54，属于扫描器误差，非引擎缺陷。 |
| A4 | 直接布局字段扫描可列出下表，但**不能代表所有影响布局的参数读取**：VM current_tabskip（expand/align.rs:312）隐式读 TabSkip 并传入对齐节点；VM String_（primitive_expand.rs:224）隐式读 escapechar 并产出字符。两者都不要求词法闭包引用该参数名。未做运行期插桩，不能把静态 grep 宣称为全路径覆盖。 |

核心偏差：**“不被 ntex-layout 直接读”不等于“只通过参数名原语显式读”**。
例如改变 escapechar 后，后续 `\string\relax` 的词法依赖只有 `relax/string`，
它们既不是参数原语，也不展开为参数原语，但字符输出确实改变。
另有输入栈 `token_input.rs:118-121` 隐式读 UtfInputMode/EndlineChar，
赋值全局性 `save.rs:1585/1641` 隐式读 GlobalDefs，以及 fam、追踪等路径。
此处只列已发现证据，不宣称已穷尽 VM 隐式读集合。

### 1.2 LAYOUT_READ 推导（采集 HEAD 60e1949）

原始检索命令（结果保留 `/tmp/b26-layout-reads`）：

```sh
rg -n 'params\.|ParamKind|param_kind_of|int_param_index' crates/ntex-layout/src \
  --glob '!**/*tests*' --glob '!**/tests/**'
rg -n 'self\.params|params\(' crates/ntex-core/src/expand \
  --glob '!**/*tests*'
```

机械提取用 Python 遍历相同源树，排除 tests 文件/目录，取 `#[cfg(test)]` 前缀，
去除 `//` 行注释，匹配 `\bparams\.(\w+)` 与
`\bparams\.misc\[([^\]]+)\]`。再与 `Params::get` 提取的实际字段集合相交，
排除 get/set 方法与 `plain-params.tex` 字符串误命中。
命令实现完整保留 `/tmp/b26-write-report.py`。

直接具名字段扫描结果（31 个）：

| 字段 | ParamKind |
|---|---|
| `abovedisplayshortskip` | `AboveDisplayShortSkip` |
| `abovedisplayskip` | `AboveDisplaySkip` |
| `baselineskip` | `BaselineSkip` |
| `belowdisplayshortskip` | `BelowDisplayShortSkip` |
| `belowdisplayskip` | `BelowDisplaySkip` |
| `boxmaxdepth` | `BoxMaxDepth` |
| `clubpenalty` | `ClubPenalty` |
| `displayindent` | `DisplayIndent` |
| `displaywidth` | `DisplayWidth` |
| `hsize` | `HSize` |
| `interlinepenalty` | `InterLinePenalty` |
| `leftskip` | `LeftSkip` |
| `lineskip` | `LineSkip` |
| `lineskiplimit` | `LineSkipLimit` |
| `mathsurround` | `MathSurround` |
| `maxdepth` | `MaxDepth` |
| `nulldelimiterspace` | `NullDelimiterSpace` |
| `parfillskip` | `ParFillSkip` |
| `parindent` | `ParIndent` |
| `parskip` | `ParSkip` |
| `postdisplaypenalty` | `PostDisplayPenalty` |
| `predisplaypenalty` | `PreDisplayPenalty` |
| `rightskip` | `RightSkip` |
| `scriptspace` | `ScriptSpace` |
| `spaceskip` | `SpaceSkip` |
| `splitmaxdepth` | `SplitMaxDepth` |
| `splittopskip` | `SplitTopSkip` |
| `tolerance` | `Tolerance` |
| `topskip` | `TopSkip` |
| `vsize` | `VSize` |
| `widowpenalty` | `WidowPenalty` |

misc 原始下标结果：

```text
13, 19, 27, 29, 37, 50, 59, 6, MISC_TRACING_LOSTCHARS, ntex_core::param::MISC_CJK_BREAK_MODE, ntex_core::param::MISC_LEFT_HYPHEN_MIN, ntex_core::param::MISC_RIGHT_HYPHEN_MIN
```

解析常量后集合为 `{1,6,10,11,13,19,27,29,37,50,59,66}`。
简报列出的 prevdepth 在这份直接读扫描中**仅见注释**
（incremental.rs:464 指向 Expander.params.prevdepth），不计实际布局直接读取。
该扫描没有转成生产常量：VM 隐式读未归因时不能据此开放其他参数。

### 1.3 两个文件家族的改动边界

- core：仅在 snapshot.rs 追加 `param_implicit_read_tests` 两个测试；没有改变
  ChainDelta、完整 ValueState 比较、state_neutral、VM 参数分派。
- layout：无改动。SideEffects、播种/还原、param_after_material、late_insert_regs
  与 holdinginserts 特例均未动。
- 文档：plan.md 登记 WIP 和阻塞事实；本战报及 `/tmp/blade26-report.md` 同文。
  README 不刷新测试快照，不宣称第二十六刀落地。

## 2. 回归锁与反事实

### 2.1 WIP 勘察锁

1. `escapechar_edit_must_invalidate_string_without_parameter_name`：
   两段文档 `\escapechar=92` + `\string\relax`，编辑为 33；确认无动态名字、
   无写依赖、读闭包不含 escapechar；旧输出含反斜杠、全新编译含 `!`，增量须相等。
2. `randomseed_read_is_outside_named_parameter_mapping`：
   `\pdfsetrandomseed=123` + `\the\pdfrandomseed`，编辑为 456，增量须等于全新。
   两锁均检查基线/编辑/全新段执行 error 为空，避免吞错带来假证据。

### 2.2 前提反事实（不是交付验收 CF1/CF2/CF3）

仅临时移除 `non_register_values_differ` 的 params 比较；给 ChainDelta 增加
`param_differs_probe` 布尔，在 capture 精确比较两份 params、is_empty 纳入该布尔，
故参数差异**没有误走 Synced**。其余逻辑不改，单跑上述两个反例。
这些样例的预期参数名闭包闸不会命中：String_/Relax/\the/PdfRandomSeed 均非
映射到变化参数的入口；布局读取集合也不含 misc 34/64。
这是隔离遗漏读取的实验，**不是声称已实现简报全部优化然后测红**。
Python try/finally 已将临时生产改动逐字还原；最终 diff 只有测试追加。

原始输出见下（断言行号来自当次未格式化测试）：

```text
running 2 tests
implicit escapechar: read_cs={"relax", "string"}, write_cs={}, dynamic_cs=false
randomseed: read_cs={"pdfrandomseed", "the"}, write_cs={}, dynamic_cs=false
randomseed: incremental="123", fresh="456", rejects=[None, None]

thread 'incremental::snapshot::param_implicit_read_tests::randomseed_read_is_outside_named_parameter_mapping' (3989969) panicked at crates/ntex-core/src/incremental/snapshot.rs:617:9:
assertion `left == right` failed: misc 64 read must rerun
  left: "123"
 right: "456"
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
implicit escapechar: incremental="\\relax", fresh="!relax", rejects=[None, None]

thread 'incremental::snapshot::param_implicit_read_tests::escapechar_edit_must_invalidate_string_without_parameter_name' (3989968) panicked at crates/ntex-core/src/incremental/snapshot.rs:597:9:
assertion `left == right` failed: implicit escapechar read must rerun
  left: "\\relax"
 right: "!relax"
incremental::snapshot::param_implicit_read_tests::escapechar_edit_must_invalidate_string_without_parameter_name --- FAILED
incremental::snapshot::param_implicit_read_tests::randomseed_read_is_outside_named_parameter_mapping --- FAILED

failures:

failures:
    incremental::snapshot::param_implicit_read_tests::escapechar_edit_must_invalidate_string_without_parameter_name
    incremental::snapshot::param_implicit_read_tests::randomseed_read_is_outside_named_parameter_mapping

test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 633 filtered out; finished in 0.04s

error: test failed, to rerun pass `-p ntex-core --lib`
COUNTERFACTUAL_EXIT=101
```

这两条实测违背“增量与全量逐位一致”的硬规则，现有全局闸必须保留。
验收 CF1/CF2/CF3 **未运行**：本轮未实现 Params 归因/LAYOUT_READ 闸/镜像合并，
不能伪造这三个优化反事实的失败行。33 段 executed/reused 前后收益亦**未测得**。

## 3. 门禁原始输出

本节只列 WIP 实际执行项，不声称完整交付门禁通过。
所有 cargo 都带 `CARGO_TARGET_DIR=/tmp/ntex-cron-target`，无并行 cargo。

```text
$ cargo fmt --all -- --check
FMT_EXIT=0

$ cargo test -q -p ntex-core --lib
running 635 tests
..............................................i.i...................................... 87/635
....................................................................................... 174/635
....................................................................................... 261/635
....................................................................................... 348/635
....................................................................................... 435/635
....................................................................................... 522/635
......i................................................................................ 609/635
..........................
test result: ok. 632 passed; 0 failed; 3 ignored; 0 measured; 0 filtered out; finished in 11.82s

CORE_EXIT=0

$ cargo clippy -q -p ntex-core -p ntex-layout --all-targets -- -D warnings
CLIPPY_EXIT=0
```

未运行：layout --lib、incr_fuzz quick/deep、ntex-dvi 重建、TRIP、宏包回归。
因此无本轮 SHA256 / PASS 13/13 证据，docs/pkg-regression-baseline.md 未触碰。
没有改诊断原语，未触发 instrument-check 必跑约定。

## 4. 独立 review

占位：本轮由主控后置执行；本轮未委派子 agent，未进行独立 review。

## 5. 结论与后续

**WIP / 不提交 / 不 push。** 参数仍整体失效；本轮保留现有正确性闸，
仅增加两把未来实现必须保持通过的勘察锁。plan.md 仍保留“参数归因待做”。

续做最低前置条件：

1. 区分布局直接读、VM 隐式读、仅显式参数名读；VM 隐式读先全局保守拒绝，
   或建立含 String_/对齐/输入/赋值全局性/输出例程等语义的依赖闭包；不得仅
   把两个反例对应的数值或原语临时特判后宣称覆盖。
2. 对 misc 64 的 PdfRandomSeed/PdfSetRandomSeed 及随机运算消费者单独建立
   增量归因映射，保留原 VM 的“只读原语不进入 int_param_index”语义。
3. 收敛并回归锁定这些集合后，才实施参数逐槽比较、三个复用入口、SideEffects
   子集比较、pre/post 镜像合并，以及简报要求的全部收益锁/反事实/完整门禁。

残留/风险：尚未证明完整隐式读取集合；没有收益数据；布局合并尚未实现；
未完成完整门禁；没有可供主控 push 的新 commit。

## 附：最终 WIP 状态与恢复后探针

```text
$ git status --short
 M crates/ntex-core/src/incremental/snapshot.rs
 M plan.md
?? docs/archive/m5-stage6-blade26-params-attribution-2026-12-16.md
$ git diff --stat
 crates/ntex-core/src/incremental/snapshot.rs | 86 ++++++++++++++++++++++++++++
 plan.md                                      | 12 +++-
 2 files changed, 97 insertions(+), 1 deletion(-)
```

`git diff --stat` 不含尚未跟踪的新战报；`git diff --check` 退出 0。

```text
$ CARGO_TARGET_DIR=/tmp/ntex-cron-target cargo test -q -p ntex-core --lib param_implicit_read_tests -- --nocapture
running 2 tests
implicit escapechar: read_cs={"relax", "string"}, write_cs={}, dynamic_cs=false
randomseed: read_cs={"pdfrandomseed", "the"}, write_cs={}, dynamic_cs=false
randomseed: incremental="456", fresh="456", rejects=[None, Some("值状态变化（非寄存器类别：参数/catcode/编码表/流）")]
.implicit escapechar: incremental="!relax", fresh="!relax", rejects=[None, Some("值状态变化（非寄存器类别：参数/catcode/编码表/流）")]
.
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 633 filtered out; finished in 0.01s
```
