# A1 xeCJK 路径闭环（`ctex-06-xecjk` PASS，兼容基线 10/10）

日期：2026-12-29

## 背景与 GT 定谳

上轮（c1）将兼容记分板推至 9/10，仅余 `ctex-06-xecjk`（`article` + `\usepackage{xeCJK}` + `\setCJKmainfont{FandolSong-Regular.otf}`）在 `xeCJK.sty:670`（`\xeCJKResetCharClass`）因缺 `\XeTeXcharclass` 死循环超时。

本轮先对真实 `xelatex`（XeTeX 0.999998）做 GT 探针，核定 5 项缺失原语的精确语法与边界：
- `\XeTeXcharclass <char> [=] <class>`：char ∈ `0..=0x10FFFF`、class ∈ `0..=4095`（默认 0），支持整数上下文与 `\the` 读取、组作用域与 `\global` retaining。
- `\XeTeXinterchartokenstate`：内部整数开关（默认 0，组作用域）。
- `\XeTeXinterchartoks <c1> <c2> [=] <toks>`：支持 `{...}` / `\toks` / `\XeTeXinterchartoks` 复制、`\the` 读取、组作用域与 `\global` retaining；水平模式下遇字符类转移（含边界类 `4095`）时回推原 token（一次性免二次触发）并前插对应 token 列表，宏/可展开原语与 `\char` 不构成边界，其余不可展开命令与空格/组界构成边界。
- `\XeTeXcharglyph <char>` 与 `\XeTeXglyphbounds <edge 1..=4> <gid>`：**作用于当前字体（无 `<font>` 参数）**，不可展开；edge 1=x_min、2=y_max、3=advance−x_max、4=−y_min（按当前缩放字号换算 sp），非原生字体报错返回 0。

## 改动摘要

- **5 项 XeTeX 原语 + 水平模式类转移注入（`ntex-font` / `ntex-core` / `ntex-layout`）**：
  - `ntex-font`：在 `otf.rs` 增加进程级 `Arc<OtfFont>` 缓存与 `glyph_bound_units`，`FontMetrics` 补 `char_glyph`/`glyph_bound`（不改 `FontMetrics` 结构布局）；`FontLoader` 与 `TfmLoader` 打通查询通道。
  - `ntex-core`：尾部追加 `XeTeXCharClass`/`XeTeXInterCharToks`/`XeTeXCharGlyph`/`XeTeXGlyphBounds`（均按 `EngineIdentity::XeTeX` 门控并置于 `BUILTINS` 的 `pdfobj` 之前，不升 `FORMAT_VERSION=26`）；`\XeTeXinterchartokenstate` 绑定尾部 count 槽 `32764`；`dispatch.rs` / `token_input.rs` 实现水平模式 `maybe_fire_xetex_interchar` + `InputFrame::InterCharDone` 一次性防重入（使 `xeCJK` 自动切 `FandolSong-Regular.otf`、插 `\CJKecglue` 并做标点挤压）。
- **端到端联动修复（7 处支撑缺口）**：
  1. `input.rs`：`utf8_input` 下支持 XeTeX `^^^^xxxx`/`^^^^^xxxxx`/`^^^^^^xxxxxx` Unicode 脱字符转义（`xeCJK.sty` l.336/l.601）。
  2. `primitive_assign.rs`：`\advance` 的 `fetch_register_target` 步进条件原语（`expl3` `l3tl-analysis` `\else: \tex_advance:D \fi:`）。
  3. `scan.rs`：`scan_number` 补 `\gluestretch`/`\glueshrink` 整数上下文降级（`l3tl-analysis` `\if_case:w \tex_gluestretch:D`）。
  4. `eqtb/mod.rs` / `codec.rs` / `cond.rs` / `primitive.rs` / `token.rs`：`EqSlot::Char` 增加 `char_given: bool` 区分 `\chardef` 与 `\let`-to-other（v26 向后兼容解码），并让 `\meaning` 遵守 `\escapechar`、字符描述使用实际字符（修 `l3tl-analysis`、`\__hook_make_prefixes:w` 与 `\token_if_chardef:NTF`）。
  5. `primitive_codes.rs` / `primitive.rs` / `save.rs` / `scan.rs`：`utfinputmode=1` 下 `>255` 码位 `\lccode`/`\uccode` 走稀疏覆盖表。
  6. `save.rs`：`\the\font` 返回当前字体选择器 cs token（消除 `xeCJK` `\xeCJK_font_gset_to_current:N` 错抓并全局覆写 `\group_end:` 导致的组泄漏）。
  7. `expand/mod.rs`：`import_state` 在 XeTeX 格式下将 `\c_max_char_int` 校准为 `0x10FFFF`（保持 `\Uchar` 未定义，使 `xeCJK` `\char_generate:nn` 经 `\Ucharcat` 可生成 `"2010`/`"2013`/`"2014`）。
- **格式快照**：使用 release `ntex-dvi --engine xetex --generate-fmt assets/fmt/latex-xetex.fmt` 重新生成（8.7 MB，TU 分支正常载入）。
- **回归测试**：`ntex-core` 新增 5 项单测（身份门控、`\XeTeXcharclass`、`\XeTeXinterchartoks` 读写作用域与水平模式触发、`\XeTeXcharglyph`/`\XeTeXglyphbounds`、支撑修复五合一），同步更新 1 项旧 `\meaning` 简化断言。

## 验收结果

- `cargo test -j 1 -p ntex-core -p ntex-layout -p ntex-format`：全绿（core 650 / format 13 / layout 448 + 集成 28）；`cargo test -j 1 -p ntex-font`：18/18 全绿
- `cargo clippy -j 1 -p ntex-font -p ntex-core -p ntex-layout -p ntex-dvi --no-deps -- -D warnings`：0 告警
- `probes/xecjk-charclass-hang.tex`：0 错、1 页（260 B DVI）
- `scripts/compat-scoreboard.py --timeout 60`：**10/10（100%）**；`ctex-06-xecjk` **PASS**（0 错、1 页、A4 `595.3 × 841.9`、像素差 **1.7**，PDF 内嵌 `FandolSong-Regular.otf` + LM OTF，视觉与 XeLaTeX GT 一致）；原 9 篇 PASS 像素差逐篇不变
- `scripts/pkg-regression.py --no-report`：**13/13 PASS** + 负例 `footmisc` PASS
- TRIP 回归锁：`trip.dvi` **177 B**（`3c4515d40506b71dd2ffab90734d37e13eedd2fe67ed641b879fcd8a790d040c`），`tripos.dvi` **750 B / 12 页**（`574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150`），与基线逐字节一致
