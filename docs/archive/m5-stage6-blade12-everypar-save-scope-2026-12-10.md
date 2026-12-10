# M5 阶段六第十二刀：`\every*` 顶层赋值不压存档（tex.web `eq_define` 层级守卫）

- 日期：2026-12-10
- 提交：`perf(m5): 阶段六第十二刀——\every* 顶层赋值不入存档 + 组内 \global retaining`
- 前置 HEAD：`9084a49`（第十一刀战报归档）
- 领地：`crates/ntex-core/src/expand/primitive_toks_state.rs`、
  `crates/ntex-core/src/expand/save.rs`、`crates/ntex-core/src/expand/mod.rs`、
  `crates/ntex-core/src/expand/tests.rs`、`crates/ntex-layout/src/typeset/incremental_tests.rs`

## 问题

`Expander::set_every_scoped`（`\everypar`/`\everymath`/`\everydisplay`/`\everyhbox`/
`\everyvbox`/`\everycr`/`\errhelp` 的共同赋值入口，刀 508ec21 为 align 组作用域而加）
此前对**任何非全局赋值**都向 `save_stack` 压入一条
`(group_level, SavedValue::EveryToks { kind, prev })` 存档。

tex.web `eq_define`（L5992-5997）的语义是**只有 `cur_level > level_one`（组内）才
`eq_save`**；顶层赋值直接替换、不压栈。缺此守卫时：

1. 现代 LaTeX（ltpara 段落钩子）在**顶层**按段反复给 `\everypar` 赋值——每段留下
   两条 level=0 存档（一条清空用 1 token、一条安装钩子用 37 token）；
2. `end_group` 只弹与组层同级的条目，**顶层存档永不回收**，`save_stack` 随段落数
   单调增长（每段约 350B 级：37 token 列表的克隆 + 条目开销）；
3. `Expander::boundary_is_clean()`（`expand/mod.rs:2310`）要求 `save_stack` 为空
   ——一旦某段在顶层给过 `\everypar`，该判定**此后恒 false**，增量段复用的第一道闸
   （`typeset/incremental.rs:1068`「expand 段边界不干净」）对所有后续段一律拒绝。

## 实测（插桩已剥离）

用临时插桩统计「修复前会压栈的顶层赋值」（`NTEX_EVERYPROBE`，仅统计
`!is_global() && group_level == 0`，计数后即剥离），以 `ntex-dvi` 跑 60 段
`article` 文档（真 `latex.fmt` + cmr10）：

```
EVSAVE 计数 = 120   （60 × kind=0 tokens=1  +  60 × kind=0 tokens=37）
产出 17322 字节 / 4 页 / rc=0
```

即 **每段 2 条 level=0 存档**。修复后这 120 条一条也不产生；`save_stack` 在段边界
回到空（其余边界条件同样满足时 `boundary_is_clean()` 为 true）。

回归锁 `toplevel_everypar_assignment_does_not_leak_save_stack`：64 次顶层
`\everypar={}` 后断言边界干净——**在旧实现上实测红**（临时回退守卫后
`test result: FAILED. 0 passed; 1 failed`），修复后绿。

## 修复 A：顶层不存档

`set_every_scoped` 的存档条件补顶层守卫：

```rust
let global = self.is_global();
if global {
    self.invalidate_saved_every(kind);   // 见修复 B
} else if self.group_level > 0 {
    let prev = self.every_field(kind).clone();
    self.save_stack.push((self.group_level,
        SavedValue::EveryToks { kind, prev, retained: false }));
}
```

组内行为不变（tex.web 的另一侧）——`group_scoped_everypar_still_restores` 锁
`\begingroup\everypar={B}\endgroup` 恢复为组前值 `A`。其余赋值路径
（`save.rs:41/112/305`）本就用 `group_level > 0` 同款守卫，本刀使 `\every*` 族与
寄存器/参数路径口径一致。

## 修复 B（Codex review P1）：组内 `\global` 的 retaining 语义

首版只做了修复 A，review（gpt-6-sol，只读）指出 tex.web `unsave` 的
`@<Store ... unless eqtb[p] holds a global value@>`（L6070-6097）还有另一臂：
**同一组内先局部、后全局赋值，出组必须保留全局值**。`set_every_scoped` 里
`\global\everypar` 不新增存档，但此前压入的局部存档仍在，`restore` 无条件回写旧值
→ 出组翻回组前值。`\output`（同为 eqtb toks 槽，`assign_output`）同病：
`SavedValue::Output` 也无 retained 判定。

GT 差分（`tex -interaction=nonstopmode`，plain 预载；`\immediate\write16` 裸探针）：

| # | 探针 | GT | 修复前 NTex | 修复后 NTex |
|---|---|---|---|---|
| R1 | `\everypar{A}\begingroup\everypar{B}\global\everypar{C}\endgroup\the\everypar` | `C` | `A` | `C` ✅ |
| R2 | `\everypar{A}\begingroup\global\everypar{C}\everypar{D}\endgroup\the\everypar` | `C` | `A` | `C` ✅ |
| R3 | `\everypar{A}\begingroup\globaldefs=1\everypar{E}\endgroup\the\everypar` | `E` | `E` | `E` ✅ |
| R4 | `\output{OA}\begingroup\output{OB}\global\output{OC}\endgroup\the\output` | `OC` | `OA` | `OC` ✅ |
| R5 | `\everypar{A}\begingroup\globaldefs=-1\global\everypar{F}\endgroup\the\everypar` | `A` | `A` | `A` ✅ |
| R6 | `\everypar{A}{\everypar{B}\global\everypar{C}}\the\everypar` | `C` | `A` | `C` ✅ |

修法：`SavedValue::EveryToks` / `SavedValue::Output` 加 `retained: bool`（与
`Register`/`Param` 同款）；`\global` 赋值路径先 `invalidate_saved_every(kind)` /
`invalidate_saved_output()` 把既有存档标失效；`restore` 侧 retained 条目只丢弃
不回写。`\globaldefs` 两臂经既有 `is_global()` 收口（>0 隐式全局、<0 取消显式
`\global`），R3/R5 即其回归锁。

回归锁：`group_global_everypar_is_retained_after_endgroup`（R1/R2）、
`globaldefs_modulates_everypar_scope`（R3/R5）、
`global_output_is_retained_after_endgroup`（R4）。

## 附带：陈旧 `#[ignore]` 销账

`latex_fmt_import_and_incremental_edit`（2026-09-19 因 `\@filef@und` 重放出
`\0article.cls` 的 VFS 缺陷而 `#[ignore]`）本轮复测通过，解禁为回归锁。已注明当前
语义：LaTeX 文档观测到 `\output` 例程时注入路径**保守全量重排**（`reused=0,
executed=2`），锁只断言「保守路径与全新实例全量编译逐位一致」，不锁复用率。
该用例在**有无本刀守卫两种实现下都绿**（保守全量重放），与本刀正交。

## 收益边界（不夸大）

- **本刀不宣称复用率/加速比提升**：LaTeX 路径另有 `\output` 保守闸（阶段六待办 2），
  解禁的用例仍是 `reused=0`。本刀清掉的是 `boundary_is_clean` 的**永久污染源**，
  为后续 `\output` 感知的段复用（及 SegmentEngine 路线）解除前置阻塞。
- 直接收益 = tex.web 语义对齐（`eq_define` 层级守卫 + `unsave` retaining 两臂）+
  存档表不再随段落数增长（60 段 120 条 → 0），长文档内存与 `boundary_is_clean`
  判定恢复正确。
- 相邻未覆盖项（登记，不在本刀范围）：`\everyjob`/`\everyeof` 走独立字段
  （`everyjob_toks` 等），目前**完全无组作用域存档**——组内赋值不恢复，属
  同族下一观察项。

## 门禁（本刀最终态，二进制由本刀源码重建：CARGO_TARGET_DIR=/tmp/ntex-cron-target）

- `cargo test -p ntex-core --lib`：**624 passed**（+3 新锁；塔顶 2 ignored）/
  `-p ntex-layout --lib`：**363 passed**（+1 解禁）；0 failed；
- `cargo clippy -p ntex-core -p ntex-layout --all-targets -- -D warnings`：0；
  `cargo fmt --all -- --check`：0；
- TRIP 构造页 251B 与 `fixtures/trip/trip.dvi` 逐字节一致（plain 预载通道）；
- tripos（`--no-plain --dump` 两步 → `--fmt trip-ntex.fmt`）750B/12 页与 fixture
  逐字节一致；
- 宏包回归 13/13 PASS（`target/debug/ntex-dvi` 已用本刀二进制覆盖后复跑，
  结果行「PASS 13/13」）；
- GT 差分六行 R1–R6 见上表（`tex` 通道，plain 预载）；
- 工作区临时插桩（`NTEX_EVERYPROBE`）已剥离；`git status` 含本刀五个源码/文档文件
  + `docs/pkg-regression-baseline.md` 的日期/HEAD/mtime 元数据刷新（无数字变化）。

## Codex review（gpt-6-sol，只读；结论：需先修 → 已修）

- 定向核查七项，结论「需先修」1 条 P1：组内局部→全局赋值的 retaining 缺失
  （即上文修复 B）。其余为非阻塞观察：层级守卫成立（`group_level=0` 与
  `level_one` 对应；普通组/`\noalign`/输出例程/对齐静默组均加层）；各赋值分支至多
  调用一次 `set_every_scoped`（消费型 `is_global()` 无二次消费）；fmt 快照与增量
  检查点直接捕获 every* 字段、不依赖 save_stack；解禁测试仍能捕获 VFS 回归、资产
  缺失时跳过；`\everyjob`/`\everyeof` 为独立字段不受影响；战报原「HEAD = 本刀 /
  只含三文件」表述与实际不符（已按本版修正）。
- review 意见处理：P1 已按 GT 表落地（修复 B）；「boundary_is_clean 恢复为 true」
  的表述已限定为「其余边界条件同样满足时」。
