# A1 XeTeX TU 路径闭环（`en-03-fontspec` PASS，兼容基线 9/10）

日期：2026-12-29

## 背景与根因

`docs/compat-baseline.md` 原基线为 8/10，`en-03-fontspec` 报 3 错且无输出。根因链：

1. `fonttext.ltx:47-58` 通过 `\ifx\Umathcode\@undefined` 决定加载 `TU` 还是 `OT1`；此前未注册 `\Umathcode`，即使用 XeTeX 身份构建格式也走入 OT1 分支、跳过 `tuenc.def`，导致 `\UnicodeFontFile` / `\UnicodeFontTeXLigatures` 等全未定义。
2. 注册 `\Umathcode` 后，`latex.ltx:22406` 执行 `\input{load-unicode-data}`，该文件以 `\ifdefined\Uchar` 门控——刻意**不定义 `\Uchar`**使其早退，避免在初始化期遍历全量 `UnicodeData.txt`；同时将 INITEX 初始 `\sfcode` A–Z 对齐为 999（与 `tex.web`、`pdftex -ini`、`xetex -ini` 一致）。
3. `fontspec-xetex.sty:481` 通过 `\int_set:Nn \suppressfontnotfounderror {1}` 在探测字体存在性时抑制缺字错误并检查 `\ifx#1\nullfont`。

## 改动摘要

- **XeTeX 身份与原语（`ntex-core` / `ntex-layout` / `ntex-dvi`）**：
  - `EngineIdentity::{PdfTeX, XeTeX}`、`--engine xetex` CLI、`requires_xetex()` 自动检测（`\usepackage` 含 `fontspec`/`xeCJK`/`unicode-math` → 自动加载 `latex-xetex.fmt`）。
  - 注册 14 个 XeTeX 身份/原生字体查询原语 + `\Umathcode`（均按 XeTeX 身份门控，且放在 `BUILTINS` 的 `pdfobj` 之前，不向既有 `latex.fmt` 注入）。
  - `\Umathcode <char> [=] <class> <fam> <slot>`：XeTeX GT（`xetex -ini`）实测 `\Umathcode97=7 2 98` 后 `\the\mathcode97` 返回 `29282`（`0x7262`）、`\the\Umathcode` 报错（须用 `\Umathcodenum`）。8-bit 兼容域（`fam<=15` 且 `slot<=255`）复用 `mathcodes: HashMap<u32, u32>` 与 `SavedValue::MathCode { code: u32, prev }` 组作用域，`FORMAT_VERSION` 保持 26 不变（现有 `assets/fmt/latex.fmt` 无需重生成）。
  - `\suppressfontnotfounderror` 绑定尾部 count 槽（32765，XeTeX 身份注册），`exec_font` 加载失败时仅在该槽为 0 时报 `! Font ... not loadable`，非零时静默绑定 `\nullfont`。
  - `default_sfcodes()` 对齐 INITEX 大写 A–Z = 999（其余 1000）。
  - `scan_font_name` 剥离 XeTeX `[file]:features` / `kpse:` / `/OT` 等修饰。
- **格式快照**：使用 release `ntex-dvi --engine xetex --generate-fmt assets/fmt/latex-xetex.fmt` 生成（8.7 MB），转录确认载入 `tuenc.def`、`tulmr.fd`、`tulmss.fd`、`tulmtt.fd`。
- **回归测试**：新增 6 项单测（`ntex-core` 5 项 + `ntex-layout` 1 项），覆盖 XeTeX 身份门控与 `\Uchar` 未定义、`\Umathcode` 写入与组作用域、`\suppressfontnotfounderror` 静默绑 `\nullfont` 与恢复、INITEX `\sfcode` A–Z=999、XeTeX 字体名解析、`requires_xetex`。

## 验收结果

- `cargo fmt --all -- --check`：通过
- `cargo test -p ntex-core -p ntex-layout -p ntex-format`：全绿（core 645 / format 13 / layout 448 + 集成 28）
- `cargo clippy -p ntex-core -p ntex-layout -p ntex-dvi --no-deps -- -D warnings`：0 告警
- `scripts/pkg-regression.py`：**13/13 PASS** + 负例 `footmisc` PASS
- TRIP 回归锁：`trip.dvi` **177B / 1 页**，`tripos.dvi` **750B / 12 页**，SHA-256 `574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150` 与基线逐字节一致
- `scripts/compat-scoreboard.py --timeout 60`：**9/10（90%）**；`en-03-fontspec` **PASS**（0 错、1 页、A4 `595.3 × 841.9`、像素差 **2.1**；PDF 内嵌 5 款 LM OTF 正文字体 + 4 款 CM 数学字体，视觉抽查与 XeLaTeX GT 一致）；原 8 篇 PASS 像素差逐篇不变

## 次要勘察：`ctex-06-xecjk` 超时根因

最小复现探针已落 `probes/xecjk-charclass-hang.tex`（无需 `\setCJKmainfont`）。在 `NTEX_MAX_STEPS=2000000` 下 <2s 复现：并非卡在 `\setCJKmainfont`，而是在 `\usepackage{xeCJK}` 的 `xeCJK.sty:670`（`\xeCJKResetCharClass`）中对全量 CJK/Hangul/CM 码位循环调用 `\tex_XeTeXcharclass:D`（`\XeTeXcharclass` 未定义），产出 232,059 次 Undefined 并泄漏 `= <class>` 触发步数上限/超时。`xeCJK.sty` 剩余缺失 XeTeX 原语共 5 项：`\XeTeXcharclass`、`\XeTeXinterchartokenstate`、`\XeTeXinterchartoks`、`\XeTeXglyphbounds`、`\XeTeXcharglyph`。
