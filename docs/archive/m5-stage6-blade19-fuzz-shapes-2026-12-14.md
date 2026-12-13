# M5 阶段六第十九刀战报 —— 增量编辑 fuzz 扩形状（B/C/D/E）+ 两处接缝

- 日期：2026-12-14
- HEAD（开工）：`219beea`（第十八刀，已推 origin/main）
- 交付 HEAD：本刀 commit（见 plan.md 结论行）
- 工作原则：先最小复现再落码；每条结论贴原始输出行；简报假设可证伪。

## 1. 新增文档形状（5 种，均可随机编辑）

在 `crates/ntex-layout/tests/incr_fuzz.rs` 把原来的单形状 A（plain 段落/行内数学/
显示数学/hangindent/marks/count0）扩到 5 种，统一走 `run_shape`：
每轮随机挑段替换词/追加/截短/切换参数，编辑后与全新
`IncrementalTypesetter::compile(expected_doc)` 逐位比 `pages`/`page_counts`/`fonts`；
形状 D 另按落盘字节比 VFS；每 8 轮对拍 `Typesetter::typeset_dvi` 全量引擎路径。

| 形状 | 构造 | 随机编辑 |
|---|---|---|
| B | `\output={\global\advance\count0 by 1 \mark{OUT\the\count0} \shipout\box255}` + `\penalty-10000` 强制断页 | 换词/追加/去末句/切 `\vsize`/切强制断页 |
| C | `\chardef\footins=254` + `\insert254{单段超长注文}\skip254`（plain 通道，60 词单段逼跨页拆分） | 换词/追加/截注文/切 `\skip254` |
| D | `\openout0=b19out.txt` + 每段 `\immediate\write0{D-line-N}` | 换词/追加/去末句/改写行内容/切 `\hsize`；VFS 字节对拍 |
| E | `\halign{#\hfil&\hfil#\cr...}` 对齐表 + `\parshape 2 ...` 变宽段落 | 换词/追加/去末句/切 `\vsize`/切 `\parshape` 参数 |

`quick` 24 轮/形状、`deep` 300 轮/形状；临时 `shape_smoke`/`debug_e` 探针已删除，
未留诊断文件（曾有一次全量引擎路径未注入 VFS 落下的 `crates/ntex-layout/b19out.txt`
已删除）。

## 2. 接缝 D：`\immediate\write` 回滚重放导致文件重复行

### 原始输出（首次 quick，seed `0x4E5458354D354631`，D round=1 op=3 seg=27）

```
incr="D-line-0\n…\nD-line-29\nD-line-23\nD-line-24\nD-line-25\nD-EDIT26\nD-line-27\nD-line-28\nD-line-29\n"
full="D-line-0\n…\nD-EDIT26\nD-line-27\nD-line-28\nD-line-29\n"
incr_shape_d_quick --- FAILED
```

### 判「引擎错 vs 期望错」

真 `tex`（plain 预载）最小探针 `/tmp/b19gt/gt.tex`：

```
\immediate\openout0=gtout.txt
\immediate\write0{line-A}
\immediate\write0{line-B}
\immediate\write0{line-C}
\bye
```

GT 落盘 `cat -A gtout.txt`：

```
line-A$
line-B$
line-C$
```

每次 `\immediate\write` 恰写一行，无重复。且本引擎全量路径
（`Typesetter::typeset_dvi` + fresh `compile`）与 GT 一致 → **期望正确，增量错**。

### 根因

`\immediate\write` 在 `ntex-core/expand/io.rs:exec_write` 直写 `Vfs::append`，
不产生节点、不在 `ValueState`/`SideEffects` 面内。`edit(k)` 回滚到段边界时还原
expander 与排版状态（`write_streams.created=true` 一并还原），但 **VFS 内容在
回滚后仍是上一轮的**；从回滚点重放含 `\immediate\write` 的段时再次 append →
重复行。`created=true` 也使首次写不再截断兜底。

### 修法（优先级①：增量层语义，不改原语语义）

`typeset/incremental.rs`：
- `set_vfs` 把宿主 VFS 裹进 `WriteJournal`（Rc 共享句柄留在本层），写侧登记被写路径；
- 回滚点 `RollbackPoint` 增加 `vfs: Option<VfsSnapshot>`，`capture_boundary` 在有回滚点时
  `snapshot()` 全部被写路径的当前字节；
- `edit` 回滚时先 `vfs_restore()` 再重放——前段写保留、被重放段只写一次。
  `\immediate\write` 在 core 仍是直写，只是经由可快照/还原的 VFS 装饰器，**未改原语语义**。

### 回归锁 + 反事实（`incremental_tests.rs::immediate_write_rollback_restores_vfs_bytes`）

绿（修复在位）：
```
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 391 filtered out; finished in 0.04s
```
红（临时把 `vfs_restore` 短路成 `Ok(())`）：
```
typeset::incremental_tests::immediate_write_rollback_restores_vfs_bytes --- FAILED
thread '...' panicked at incremental_tests.rs:2886:9: assertion `left == right` failed: 增量编辑后的写流字节必须等于全新全量编译
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 391 filtered out; finished in 0.04s
```
还原后复跑回绿。

## 3. 接缝 E：`\parshape` 段编辑后复用旧行宽烘焙的行盒

### 原始输出（quick，E round=0 op=4 seg=4）

```
E round=0 op=4 seg=4: 增量 != 全量（页数 4 vs 4）; first differing page=Some(0)
stats=IncrementalStats { executed: 3, reused: 23, ... }
rejects[4]=被编辑段（必算）; rejects[5]=值状态变化; rejects[9]=主列表垂直上下文漂移
```

定位过程（临时 `debug_e` 探针，已删）：
- 三口径 base 一致：`E base compare: incr=4 fresh=4 engine=4 incr==fresh=true incr==eng=true`
  → **引擎/期望正确，增量编辑错**（无需 GT 反证；full 与 fresh 同证）。
- 恒等编辑（把段换成自身）也炸：`E identity edit seg1: pages=9 heights=[0,0,0,0,0,20971520,...] match_base=false`
  → 与编辑内容无关，是重放/复用机制本身。
- 去掉 `\parshape` 或 `\halign` 仍炸；把**首段**改成 header-only（空行隔开头定义与
  正文）后 `E plain-only identity: base=5 edit=5 match=true` → 发现一个**既有**边角
  （见 §4 残留），与本刀 shapes 无关；隔离后剩 `\parshape` 真接缝。

### 根因

`SegmentCache` 的节点流按录制时的行宽（含 `\parshape`）烘焙成行盒。
编辑一个 `\parshape` 段后，`delta.value_differs` 会让紧随的 `\parshape` 段重算，
但**后续非 parshape 段**的行宽也被间接改变；词法读/写依赖闸与
`side_pre`/`entry_ctx` 比较面覆盖不到这种「改一个段、间接影响其后所有段折行」的
传播，于是复用旧行盒 → 页 0 逐位不等。

### 修法（优先级②：保守拒绝闸 + 字段补齐）

- `typeset/incremental.rs`：`IncrementalTypesetter.parshape_doc` 在 `compile` 时按
  `source.contains("\\parshape")` 置位；`edit` 复用判定时该文档所有段一律
  `Err("含 \\parshape 文档：行宽影响间接折行，保守全量重放")`。
  **为何不能安全复用**：`parshape` 改的是行宽这一全局折行上下文，缓存节点流的
  行盒宽度/断行点是按旧宽度烘焙的，而依赖闭包只记词法引用、无法覆盖「非 parshape
  段也因上下文改变而重新折行」的间接影响；正确性优先，牺牲该形状编辑的复用率。
- `NodeBuilder.parshape`/`parshape_stack` 补进 `SideEffects`（capture/restore），
  与 `side_effects()` 既有「字段清单必须两处同步」的纪律对齐；闸与还原现在能看见并
  还原 `\parshape` 镜像。

### 回归锁 + 反事实（`incremental_tests.rs::parshape_doc_edit_replays_and_matches_fresh`）

绿：
```
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 391 filtered out; finished in 0.13s
```
红（临时把判定条件短路成 `false && self.parshape_doc`）：
```
typeset::incremental_tests::parshape_doc_edit_replays_and_matches_fresh --- FAILED
thread '...' panicked at incremental_tests.rs:2935:9: assertion `left == right` failed: 含 parshape 文档应保守整篇重放
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 391 filtered out; finished in 0.11s
```
还原后复跑回绿。

## 4. 残留 / 未收口

1. **既有边角（本刀未修）**：文档**首段**把头定义与正文混在一段时，恒等编辑也会
   凭空多出与页数等量的空页（最小复现：`\hsize 300pt ... \font...` 紧接正文、
   无空行分隔，然后 `edit(1, seg1)` → `base=5 edit=10`，前 5 页 height=0）。
   实测与 `\parshape`/`\halign` 无关（纯段落也复现），是首段复用时空页入 `shipped`
   的既有接缝；本刀 E 形状用空行把头定义独立成段 0（与 A/B/C/D 同形）规避，
   **未把它算作本刀 shapes 的接缝**，留待后续单刀定位。
2. **性能**：形状 E 现在每次 `edit` 整篇重放（`reused=0`）；正确性优先，复用率代价
   登记在案，待 `\parshape` 的折行上下文纳入精确指纹后再放开。
3. `SideEffects` 新增 `parshape` 两字段后 `ntex-layout --lib` 测试数 386 → 388
   （两把回归锁），无既有测试回归。

## 5. 门禁原始输出（提交前实跑）

```
lib:      test result: ok. 628 passed; 0 failed; 3 ignored; ...   (ntex-core)
          test result: ok. 388 passed; 0 failed; 4 ignored; ...   (ntex-layout)
fuzz quick: test result: ok. 5 passed; 0 failed; 5 ignored; ...（10 tests, 5 形状 quick）
fuzz deep:  test result: ok. 5 passed; 0 failed; 5 ignored; ...（5 形状 × 300 轮, 104.52s）
clippy:   Finished `dev` profile [unoptimized + debuginfo] ... in 12.50s (-D warnings 无告警)
fmt:      FMT_OK
TRIP:     trip.dvi 177 字节 / 1 页 / 5 字体；tripos.dvi 750 字节 / 12 页
          sha256(tripos.dvi)=574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150
pkg:      PASS 13/13（判定口径：ntex-dvi 写出 DVI 且 0 错）
```

TRIP 用 `cargo build -p ntex-dvi` 新编二进制（旧二进制会假复现）；
`docs/pkg-regression-baseline.md` 仅 HEAD/日期/mtime 元数据变化。
