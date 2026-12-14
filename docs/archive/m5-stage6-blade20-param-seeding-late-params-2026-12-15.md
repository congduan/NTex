# M5 阶段六第二十刀战报 —— 段复用注入参数播种 + 「材料之后改页构建参数」时序闸

- 日期：2026-12-14 实施，2026-12-15 收口提交
- HEAD（开工）：`29862bb`（第十九刀，已推 origin/main）
- 交付 HEAD：本刀 commit（见 plan.md 结论行）
- 工作原则：先最小复现再落码；每条结论贴原始输出行；简报/审查假设可证伪。

## 1. 主靶（接缝 F）：首段混放头定义 + 正文时，复用注入按旧参数断页

### 现场

`tests/incr_fuzz.rs` 形状 D 把段 0 恢复成「头定义 + `\openout` + 首个正文段」混合形态后，
恒等编辑第 1 段：`base=2 / edit=6`，前 5 页 `height = 0` 各含一个行盒
（`heights=[0,0,0,0,0,20971520]`）。

### 根因

段 0 被**复用**（未执行），其缓存节点流是在段内 `\hsize`/`\vsize` 生效**之后**产出的；
注入期活 builder 的 `params` 仍是段前值（`\vsize` 默认 0）→ 页目标 0 → 每个行盒各断一页。
`restore_side_effects` 在注入**之后**才把 `params` 对齐到段后值，时间窗内页构建器看到旧值。

### 修法

- `typeset/mod.rs`：新增 `NodeBuilder::seed_params_for_injection(&mut self, s: &SideEffects)`——
  注入缓存段贡献**之前**先把页构建器可见的参数面（`params` 镜像 + `\vsize` 事件面通道
  `PageBuilder::set_vsize_live`）推到该段**执行后**的快照值。页面簿记
  （`pending_pages`/`page_shipped`/页号链）仍等注入结束由 `restore_side_effects` 整体对齐。
- `typeset/incremental.rs`：`edit` 的复用注入分支在 `append` 循环前调用
  `seed_params_for_injection(bounds[j+1].side)`（`OutputSynced` 路径不播种——其注入按全量
  语义重放）。
- `page.rs`：`PageBuilder::set_vsize_live` 公开 7 行 setter（恢复事件面）。

反事实：注释掉注入前的 `seed_params_for_injection` 调用 → 回归锁红
（`恒等编辑必须与基线逐位一致`）。

## 2. 审查驱动的时序闸（`param_after_material` / `late_param`）

第一轮 review（14:05）指出：把段后参数提前播种到**整段**，只对「参数变更全部发生在
材料产出之前」（头定义段）成立。缓存节点流是段内执行时产出的，页构建器打包时读的
`\vsize`/`\topskip`/`\maxdepth`/`\holdinginserts` 若在段内材料**之后**变化（含组尾恢复），
注入无法按时点复现——必须保守执行。逐项修法（4 项 P1）：

1. **事件面漏播种** → `SideEffects` 新增 `vsize_live: Option<i64>`（`side_effects()` /
   `restore_side_effects()` 同步），`seed_params_for_injection` 同时 `set_vsize_live`。
2. **组尾 restore 回声漏判** → `sink.rs::group_end` 在 `GroupKind != Output` 且主列表已有
   材料时比较 `restored.vsize/topskip/maxdepth/misc[50]` 与当前镜像，不同即置
   `param_after_material`（比较发生在 `self.params = restored` 之前）。
3. **白名单漏 `\holdinginserts`** → `param_changed` 判定加 `ParamKind::MiscInt(50)`
   （`page.rs` fire_up/insert_accumulate 读）；group_end 比较同样纳入 `restored.misc[50]`。
4. **投机采纳绕过** → `SegSpecResult` 回传 `param_after_material`，`adoptable()` 加
   `!self.param_after_material`；fork 时清零；投机缓存 `SegmentCache.late_param` 取回传值。

置位口径（`sink.rs::param_changed` / `group_end`）：只统计页构建器**打包时**读取的 4 个
参数（`\vsize`/`\topskip`/`\maxdepth`/`\holdinginserts`），且要求「值确实变化 +
`!in_output_group` + 主列表已有材料」。其余参数（`\parskip`/`\hsize`/`\baselineskip` 等）
在材料产出时已烘焙进节点流，段后播种不影响已产出节点；LaTeX 每个 `\par` 都重写
`\parskip\z@skip`，按全部参数计数会把所有含段落的段拒掉（`latex_output_routine_*` 四把
回归锁现场）。输出组内的参数写入不算（例程在注入期断页后会按全量语义重放）。

`incremental.rs` 复用判定对 `SegmentCache.late_param` 段返回
`Err("段内材料之后变更排版参数：注入无法按时点复现")` 保守执行。
`SegmentCache` 字段：`late_param: bool`（录制时取 `NodeBuilder.param_after_material`，
每段开始执行前清零）。

## 3. 第二轮 review 的 P1：同值 `\vsize` 赋值仍可改变事件面

第二轮 review（22:08）给出反例形状（段前镜像与事件面均 300pt）：

```tex
{\vsize40pt}
\hbox{\vrule width1pt height20pt depth0pt}\penalty-10000
\vsize300pt
```

首个组结束时尚无材料 → 不置位；镜像回 300pt、事件面仍 40pt；盒子按 40pt 页目标输出；
末尾 `\vsize300pt` 与镜像同值（`changed=false`），但 `note_vsize` 把事件面 40→300。
段因此错误保留 `late_param=false`，复用时按段后 300pt 播种 → 3 个盒挤进 1 页。

**修法**（`sink.rs::param_changed` 开头）：

```rust
let event_vsize_changed = kind == ParamKind::VSize
    && matches!(value, ParamValue::Dimen(v)
        if self.page_state.page.vsize_live().unwrap_or(self.params.vsize) != v);
let changed = self.params.get(kind) != value || event_vsize_changed;
```

在 `self.params.set(kind, value)` 之前读取「赋值前有效事件面」并与新值比对
（`vsize_live().unwrap_or(params.vsize)` 与 `PageBuilder::live_vsize` 同口径）。
新增回归锁 `vsize_same_mirror_assignment_after_event_face_drift_rejects_reuse`；
并收紧 `mid_document_vsize_change_after_earlier_edit_matches_fresh`
（`last_rejects()[vs] == None` 证明改 `\vsize` 的段确实被复用，不只是 `reused > 0`）。

第三轮 review（2026-12-15，只审该 P1 增量）结论：**REVIEW: 可提交**，无阻塞；
唯一非阻塞建议（`incremental_tests.rs:3247` 注释「只推镜像」宜标注「修复前」）已改。

## 4. 新增回归锁（8 把）与 fuzz 形状

`typeset/incremental_tests.rs`（7 把）：

- `mixed_header_first_segment_identity_edit_matches_base`（接缝 F）
- `late_layout_param_change_after_material_identity_edit_matches_base`（接缝 G）
- `group_scoped_topskip_restore_after_material_rejects_reuse`（接缝 H，GT 真 `tex`
  探针 `\glue(\topskip) 29.0`）
- `vsize_event_face_seeded_for_injected_segment`（接缝 I）
- `vsize_same_mirror_assignment_after_event_face_drift_rejects_reuse`（第二轮 review P1）
- `holdinginserts_change_after_material_rejects_reuse`（接缝 J）
- `mid_document_vsize_change_after_earlier_edit_matches_fresh`（review 锁，已收紧）

辅助：`page_diff_hint`（定位首个差异页并打印维数/首两子节点——页数/页高相同而差异在
页首胶水时仅打印页数看不出问题）。

`typeset/speculate_tests.rs`（1 把）：`speculative_rejects_group_topskip_after_material`。

`tests/incr_fuzz.rs`：

- 新增形状 **F**：非 `\immediate\write`（token 列表进 `write_streams.pending`，到 shipout
  边界才展开落盘）+ `\openout`/`\closeout`，逐字节对拍（pending 列表在检查点内，VFS 快照
  还原已在第十九刀落地），quick 24 轮 / deep 300 轮。
- 形状 D/E 恢复「段 0 混放头定义 + 正文」（第十九刀曾用 header-only 段 0 规避接缝 F）。
- 文件流形状（D/F）加**非空守卫**：全量侧写流为空即失败，防形状静默退化为空跑。

## 5. 门禁原始输出（提交前实跑，2026-12-15）

```
fmt:      FMT_OK
lib:      test result: ok. 628 passed; 0 failed; 3 ignored; ...   (ntex-core)
          test result: ok. 396 passed; 0 failed; 4 ignored; ...   (ntex-layout)
fuzz quick: test result: ok. 6 passed; 0 failed; 6 ignored; finished in 10.80s
fuzz deep:  test result: ok. 6 passed; 0 failed; 6 filtered out; finished in 127.23s
clippy:   Finished `dev` profile [unoptimized + debuginfo] ... in 16.45s (-D warnings 无告警)
TRIP:     trip.dvi 177 字节 / 1 页 / 5 字体；tripos.dvi 750 字节 / 12 页
          sha256(trip.dvi)  =3c4515d40506b71dd2ffab90734d37e13eedd2fe67ed641b879fcd8a790d040c
          sha256(tripos.dvi)=574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150
pkg:      PASS 13/13（判定口径：ntex-dvi 写出 DVI 且 0 错；负例 footmisc PASS）
```

clippy 用 `--workspace --exclude ntex-tauri --exclude ntex-studio --all-targets`（GUI crate
需 GTK/X11 dev 包，本机环境红非代码回归）；TRIP 用当前源码新编 `ntex-dvi`（旧二进制会假
复现）；`docs/pkg-regression-baseline.md` 仅日期/HEAD/mtime 元数据变化。

## 6. 残留 / 未收口

1. `insert_regs` 类 insert 参数在复用注入期同样滞后（同类缺口，review 已知遗留，另立刀）。
2. `\parshape` 文档保守整篇重放（第十九刀登记，牺牲复用率）。
3. `\input` VFS 注入的随机编辑形状仍为待办；延迟 `\write` 已由形状 F 覆盖验证通过。
4. `Output` 组内嵌套普通组的参数恢复可能保守多置位（安全方向，仅牺牲复用率）。
