# M5 阶段六第二十七刀战报 —— 参数槽级归因（白名单首片：escapechar / pdfrandomseed）

- 日期：2026-12-16/17；开工 HEAD：`5d91827`，main。
- 承第二十六刀（`docs/archive/m5-stage6-blade26-params-attribution-2026-12-16.md`）的
  勘察 WIP 工作区：参数从「整份比较（全局失效）」拆为
  `ChainDelta.param_changes`（已审计白名单键）+ `param_global`（白名单外 → 保持全局失效）。
- 流程：上轮 WIP 实现（Codex 实施）→ Codex 只读独立 review 结论 **需先修**（2 项 P1）→
  主控按阻塞清单修复（白名单补全 + tracing 闸 + 3 把新锁 + 2 处注释措辞）→ 全门禁 → 提交。

## 1. 改动

- `crates/ntex-core/src/param.rs`：
  - `ParamKind`/`ParamKey` 增 `Ord/PartialOrd/Hash`（可进 `BTreeSet`）。
  - `Params::changed_keys()`：55 字段（54 具名 + misc 71 下标）**全量解构**比较，新增字段
    会在编译期强制落归因口径。
  - `ATTRIBUTED_PARAMS` 白名单：`Misc(64)`=`\pdfrandomseed`（触名 3 个）；
    `Misc(34)`=`\escapechar`（触名 53 个——见 §2 review 补齐）。
  - `Params::tracing_esc_active()`：misc 3/4/5（`\tracingcommands`/`\tracingrestores`/
    `\tracingassigns`）任一 > 0（review P1 闸用）。
  - `Params::equal_except_attributed()`：layout 侧唯一的「忽略面」（只忽略白名单参数）。
- `crates/ntex-core/src/incremental/snapshot.rs`：
  - `ChainDelta` 增 `param_changes`/`param_global`；`non_register_values_differ` 去掉
    整体 params 比较（参数单独分拣）。
  - `reads_touch_param_changes()`：变化键 → 白名单名字集合，走与 `reads_touch_slots`
    同款闭包（宏体逐 token / `\let` 别名 / `\csname` 保守真）。
  - **review P1 闸**：`Misc(34)` 变化且任一侧 `tracing_esc_active()` → `param_global`
    （tracing 赋值/恢复行经 `esc()` 隐式读 escapechar，名字集合不命中）。
- `crates/ntex-core/src/incremental/engine.rs`：`cache_reject_reason_inner` 加参数两闸
  （`param_global` → 全局失效；读闭包触及 → 重算）+ **出错段闸**（参数变化且缓存段
  `error.is_some()` → 重算，报错消息嵌入 escapechar）。
- `crates/ntex-layout/src/typeset/incremental.rs`：`reuse_verdict`/`output_reuse_verdict`
  同款两闸；`SideEffects::matches_live` 用 `equal_except_attributed` 只忽略白名单参数；
  `seed_params_for_injection`/`restore_side_effects` 的 `self.params = s.params` 改为
  仅 `ReuseVerdict::Synced` 回写（`mirror_snapshot`）——依赖判定复用（DepsCleared）时
  保留活参数，避免把编辑后的白名单参数值冲回旧快照。

## 2. Codex 独立 review 的 2 项 P1 与修法（已修，各配回归锁）

1. **P1-1 tracing 族隐式读 escapechar**：`\tracingassigns`/`\tracingrestores` 的
   `{changing \a=…}` / `{reassigning …}` / `{restoring …}` 行经 `esc()` →
   `escape_char_str()` 读 `misc[34]`，段内可不出白名单名字。
   修法：`ChainDelta::capture` 在 `Misc(34)` 变化且任一侧 `tracing_esc_active()` 时置
   `param_global`（开启状态变化本身也是 misc 5/4 非白名单 → 本已全局失效）；白名单补
   tracing 族 14 个名字覆盖「段内临时开启、组尾恢复」的净中性情形。
2. **P1-2 `expand_to_string()` 构串入口漏项**：`\showtokens`（primitive.rs:656）、
   `\special`（primitive_align.rs:103）、`\pdfliteral`/`\pdfsetmatrix`/`\pdfximage`
   （primitive_pdf_image.rs:87/250/324）、`\mark`（primitive_align.rs:194 走
   `detokenize_token`）——均已并入 `Misc(34)` 名字集合；另补 `\marks` 查询族 10 名、
   `\shipout`/`\end`/`\output`（延迟 `\write` flush 经 `expand_to_string`）。
   白名单注释改为四类读点清单（string_token 族 / 构串入口 / tracing 族 / flush）。
3. 非阻塞建议照做：layout 测试 helper 注释（「尾段须含参数名」→ `\string\relax` 正是不含
   参数名而隐式读参数的形态）、「段状态中性 ⇒ 段内未写寄存器」措辞改为「净状态不变
   （段内可能临时写过并已恢复）」（incremental.rs:1672）。

## 3. 新增回归锁（core +4 / layout +1 相对第二十六刀 WIP 的 5+4）

- core `escapechar_edit_globals_invalidates_when_tracing_assigns_active`：三段
  `\tracingassigns=1 \let\a\relax` / `\escapechar=92|33` / `\let\a\relax`——尾段依赖
  无 `escapechar`，必须由 tracing 闸全局失效；转录 `{reassigning \a=\relax}` vs
  `{reassigning !a=\relax}` 与全量逐字一致。
- core `escapechar_edit_reruns_special_payload_segment`：`\special{\relax}` 段因
  `special` 在白名单而重算（拒因 = 读闭包触及变化参数）。
- core `escapechar_edit_reproduces_showtokens_transcript`：`\showtokens{\relax}` 转录
  增量与全量逐字一致（`\relax .` vs `!relax .`）。
- layout `escapechar_edit_reruns_special_payload_node`：33 段文档尾段 `\special{\relax}`
  → `reused=31/executed=2`，尾段重算，`Node::Whatsit{text}` 载荷随 escapechar 变化、
  pages/page_counts/fonts 与全量逐位相等。
- 反事实亲跑：`tracing_esc_active` 闸临时置 `false &&` → 上述第一锁 **FAILED**
  （`rejects=[None,None,None]`，期望 `param_global`）；还原后绿。

## 4. 门禁原始输出

- `cargo fmt --all -- --check` → `FMT_OK`
- `cargo test -q -p ntex-core --lib` → `test result: ok. 639 passed; 0 failed; 3 ignored`
- `cargo test -q -p ntex-layout --lib` → `test result: ok. 430 passed; 0 failed; 4 ignored`
- `cargo clippy -q -p ntex-core -p ntex-layout --all-targets -- -D warnings` → `CLIPPY_EXIT=0`
- `cargo test -q -p ntex-layout --test incr_fuzz`（quick）→ `7 passed; 0 failed; 7 ignored`
- `cargo test -q -p ntex-layout --test incr_fuzz -- --ignored --test-threads=1`（deep）→
  `test result: ok. 7 passed; 0 failed; 0 ignored; finished in 165.46s`
- TRIP（重建 ntex-dvi，工作目录 `/tmp/b27run`，`--no-plain`）：
  - `trip.dvi` 177 字节 sha256 `3c4515d40506b71dd2ffab90734d37e13eedd2fe67ed641b879fcd8a790d040c`（同基线）
  - `tripos.dvi` 750 字节 sha256 `574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150`（同基线）
- 宏包回归（`cp` 覆盖 `target/debug/ntex-dvi`；跑后 `git checkout -- docs/pkg-regression-baseline.md`）：
  `PASS 13/13（判定口径：ntex-dvi 写出 DVI 且 0 错）`；负例 `footmisc PASS`。
- 收益：33 段文档编辑白名单参数（`\escapechar` 或 `\pdfsetrandomseed`）
  `reused=31 executed=2`（第二十六刀前 = 全局失效 `executed=32`）；非白名单参数
  （`\parindent`）仍 `executed=32`（锁有否定断言）。

## 5. 结论与后续

- 参数槽级归因首片落地：**默认全局 + 已审计白名单**（`escapechar` / `pdfrandomseed`）。
  其余参数仍全局失效，行为与 HEAD 一致；catcode/编码表/流仍整体比较。
- 白名单扩片的前置条件：新增键必须补齐「隐式读取点审计」（尤其构串入口
  `expand_to_string`/`escape_char_str` 的全部调用者与 tracing 族），并以「增量输出/转录
  == 全量」断言锁死；漏报会静默复用错输出（第二十六刀两反例）。
- 后续靶：更多参数键（如 `\tolerance`/`\hsize` 等 layout 直接读集合已有静态清单，但须
  逐键过 VM 隐式读审计）；白名单触名集合与 layout `TailReads` 的合并；100x 目标口径不变。
