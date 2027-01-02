# NTex 整体进度

> **本文件是全仓唯一的进度文档**（2026-09-19 重构）。
> 任何"做到哪了 / 还差什么 / 下一步做什么"只信这里，不再散落在多份文档。
>
> | 你要找的 | 去哪 |
> |---|---|
> | 目录结构、crate 职责 | [AGENTS.md](AGENTS.md) |
> | 构建命令、开发约定 | [README.md](README.md) |
> | 架构决策（已定稿） | [RFC-1](RFC-1-token.md) / [RFC-3](RFC-3-side-effects.md) / [RFC-4](RFC-4-bytecode.md) / [RFC-5](RFC-5-parallel.md) |
> | 架构构想（愿景） | [idea.md](idea.md) |
> | 技术债明细 | [docs/KNOWN-SIMPLIFICATIONS.md](docs/KNOWN-SIMPLIFICATIONS.md) |
> | 定位工具与判读纪律 | [docs/tooling-trust.md](docs/tooling-trust.md) |
> | 历史逐刀战报、勘察全文 | [docs/archive/](docs/archive/README.md) |
>
> **维护纪律**：进度变化只改本文件；一刀闭环后，逐刀细节移入 `docs/archive/`，
> 正文只留结论 + 归档指针（归档文件按原名保留，便于全文检索）。
> README（[英文](README.md) / [中文](README.zh-CN.md)）的「开发进度」节是**速览快照**，
> 里程碑状态或关键数字变化时一并刷新，并更新节首快照日期。

---

## 0. 一页速览

### 0.1 当前焦点：LaTeX/expl3 兼容战役（唯一主线）

- 2027-01-01 收口：shipout 延迟写在输出例程局部态内展开（含 EOF 收尾），页号递增前写出；两页 LaTeX TOC/label 的 aux、toc 与 XeLaTeX 逐字节一致。回归锁 `shipout_write_uses_current_page_and_local_protection`；core 662/layout 457/pdf 51/wasm 31 全绿，相关 clippy、fmt、资产校验通过；未扩跑全 workspace。

**目标**：`latex.ltx` 加载成功 → `latex.fmt` 构建 → `\documentclass{article}` → PDF。

| 阶段 | 状态 | 关键数字 |
|---|---|---|
| plain.tex 预载 | ✅ G0–G3 完成 | 1241 行全通；`\newif` 端到端与 pdfTeX 一致；剩 G4（`\lccode/\uccode` 初表）、G5（初表分裂脑收敛） |
| expl3 全文载入 | ✅ 载入走通 | `[LOAD-DONE]` + DVI 落盘；载入期错误 2492 → **4**（NTex 独有仅 1，不阻断） |
| latex.ltx 主体加载 | ✅ **主墙已越（口径刷新 2026-10-02）** | 发行 latex.fmt 全链（latex.ltx + expl3 + NFSS 字体）可用；`\documentclass{article}` 文档端到端出 DVI（见下行）。initex 逐行推进口径：fixtures 闭包补齐后 **载入终点 l.38446**（l3text-map 段；10-04 口径 l.36005、09-12 旧口径 1147 为缺件伪影），非当前主战场 |
| `\documentclass` / article.cls | ✅ 最小闭环已通 | **主控实测（fae2350，2026-10-02）**：small2e **0 错** 1 页、sample2e **0 错**（原 Missing number ×2，第十九刀 `scan_dimen` mu 参数内部量臂 + 正号小数臂清零，b497294 同日先修 `\read` 未开流臂）、testpage `\read` 未开流已对齐 GT（Emergency stop 语义，GT nonstop 同 fatal，销账）；transformer-standalone **18 页/87 字体/49245B 与基线一致**、40 错（hypertext/URL 域字符为主） |
| 结构宏（`\maketitle`/`\section`）+ NFSS 字体 | 🟡 主体已通 | `\section`/`\maketitle`/`\LaTeX` 徽标/字号代换链已通（09-24/25 现场四连）；余 NFSS 长尾（`\ifdim` size range、`try@simples`）见 §5 P1 |

**近期进展**（2026-12-29，新在上）：

- **A1 跨页语义对齐 tex.web（longtable 续页 + 长脚注，compat-probes 3/3）（2027-01-03）**：`page.rs` `page_contents` 三态（Empty/InsertsOnly/BoxThere：empty 首盒冻 `box_there`；inserts_only 首盒只置态不重冻页目标）、`initialize_page_with_topskip`（topskip 走普通 glue 通路 + `precedes_break` 时以加 topskip 前页高做 pi=0 断点尝试）、`fire_up` 断点 penalty 改写（`\outputpenalty` 记值 + 节点自身 penalty→inf，判据用下标恒等 `best == page.len()`）、输出例程回投三段序（`new_page_prefix` 持 held-over insert 余量，`GroupKind::Output` 闭组按 `heldover → 例程回投列表 → 贡献余料` 合并；直通 `feed_one` FireUp 分支与 dead-cycle `default_output_routine` 两条不经闭组的路径立即回投，防收尾判空丢余量）、box255 恢复消费计数守卫（仅旧值非 void 时清零）、快页馈送加 `pending_pages.is_empty()` 闸。新增回归锁 5 把（去修复必红：`held_over_insert_remainder_precedes_output_returned_material` / `default_pass_through_reinjects_held_over_insert_remainder` / `default_output_routine_reinjects_held_over_insert_remainder` / `inserts_only_page_keeps_reduced_pagegoal_for_first_box` / `unvbox_pauses_page_feed_and_prepends_output_material`）。门禁：core 667 / layout 462、clippy 0、fmt 干净、compat probes **3/3**（footnote-multipage 4 页/pix 7.0、longtable-multipage 2 页/pix 6.4，文本层相似度均 1.0）、baseline **13/13**、宏包 **13/13**、TRIP 177B + tripos 750B 12 页 0 错 SHA 全绿。四轮只读 review（三轮分别命中三段序、直通回投、dead-cycle 默认输出三处余量遗漏，逐项修复复测；末轮「可继续」）。见 `docs/compat-baseline.md` 与 [战报](docs/archive/compat-longtable-footnote-pagination-2027-01-03.md)。
- **A1 超链接真实 PDF 输出（\\pdfdest / \\pdfstartlink / \\pdfendlink）（2027-01-01）**：三原语从 `PDF-PRIMITIVE-STUB` 空标记升级为真实载荷——`ntex-pdf` 写 `/Names /Dests` 名树条目、`\\Subtype /Link` 注释（`/A << /S /GoTo /D ... >>`，PDF 坐标由 DVI 当前点合成，跨行/跨页按页累计矩形）；载荷带字节长度前缀（可逆含 tab），attr 白名单解析重序列化（`/Border` `/H` `/C` `/F`，未知/畸形整段回落默认，防保留键注入），远程 `goto file{...}`（`/GoToR` 未实现）与 `user`/`thread` 只发配对 stub 不误产本地链接。兼容探针 `hyperlink-cross-page` PASS（PyMuPDF 解析出命名 GoTo，页 1→1）；记分板 baseline 13/13、probes 3/3、宏包 13/13、core+layout+pdf 1188 绿、clippy 0。见 `docs/compat-baseline.md` 与 KNOWN-SIMPLIFICATIONS §0。
- **A1 xeCJK 路径闭环 + 兼容记分板 10/10（100%）（2026-12-29）**：经真实 `xelatex` GT 对拍定谳并实现 `xeCJK` 所需 5 项 XeTeX 原语（均按 `EngineIdentity::XeTeX` 门控、不升 `FORMAT_VERSION=26`、刻意保持 `\Uchar` 未定义）：`\XeTeXcharclass`（0..=4095 组作用域表 + retaining）、`\XeTeXinterchartokenstate`（尾槽 count 32764）、`\XeTeXinterchartoks`（类对表 + 组作用域 + 水平模式类转移注入与 `InputFrame::InterCharDone` 一次性防重入）、`\XeTeXcharglyph` / `\XeTeXglyphbounds`（经 `ntex-font` 进程级 OTF 缓存直读 cmap/hmtx/bbox 并按当前字号缩放）。联动修复 `xeCJK` / `xtemplate` / `l3tl-analysis` 载入与排版期 7 处支撑缺口：UTF-8 模式下 `^^^^`–`^^^^^^` Unicode 脱字符转义、`\advance` 目标扫描步进条件原语、`\gluestretch`/`\glueshrink` 整数上下文降级、`EqSlot::Char` 区分 `\chardef` 与 `\let`-to-other（修复 `\if` 与 `\meaning`）、`\meaning` 遵守 `\escapechar`、`>255` `\lccode`/`\uccode` 稀疏表、`\the\font` 返回当前字体选择器 cs（消除 `\group_end:` 被吞覆写），以及 XeTeX 格式恢复后将 `\c_max_char_int` 校准为 `0x10FFFF`。重生成 `assets/fmt/latex-xetex.fmt`（8.7 MB，载入 TU 分支）。兼容记分板 **9/10 → 10/10（100%）**：`ctex-06-xecjk` **PASS**（0 错 1 页 A4，像素差 **1.7**，嵌入 FandolSong-Regular.otf + LM OTF，视觉与 XeLaTeX GT 对齐），`probes/xecjk-charclass-hang.tex` 0 错出页，既有 9 篇像素差逐篇零回退。门禁：core 650 / font 18 / format 13 / layout 448+28、clippy（font/core/layout/dvi `-D warnings`）、宏包回归 13/13、TRIP 177B + tripos 750B SHA 全绿。见 `docs/compat-baseline.md` 与 [战报](docs/archive/compat-xetex-xecjk-2026-12-29.md)。
- **A1 XeTeX TU 路径闭环 + 基线升至 9/10（2026-12-29）**：落地 `EngineIdentity::{PdfTeX,XeTeX}`、`--engine xetex`、`requires_xetex()` 自动切 `assets/fmt/latex-xetex.fmt`，补齐 XeTeX 身份/原生字体查询 14 原语 + `\Umathcode`（XeTeX 身份门控，复用 `mathcodes`，不升 `FORMAT_VERSION`）+ `\suppressfontnotfounderror`（尾部 count 槽，非零时 `\font` 缺字静默绑 `\nullfont` 供 fontspec 探测）+ INITEX 大写 A–Z `\sfcode=999` 对齐；刻意保持 `\Uchar` 未定义使 `load-unicode-data` 早退。重生成 `assets/fmt/latex-xetex.fmt` 实证走通 `fonttext.ltx` TU 分支（`tuenc.def`/`tulmr.fd`/`tulmss.fd`/`tulmtt.fd`）。兼容记分板 **8/10 → 9/10（90%）**：`en-03-fontspec` **PASS**（0 错 1 页 A4，像素差 2.1，5 款 LM OTF + 4 款 CM 数学字体与 XeLaTeX GT 逐一对齐），既有 8 篇零回退。另留 `ctex-06-xecjk` 最小复现探针 `probes/xecjk-charclass-hang.tex`（实锤卡在 `\usepackage{xeCJK}` l.670 `\xeCJKResetCharClass` 缺 `\XeTeXcharclass`，而非 `\setCJKmainfont`）。门禁：core 645 / format 13 / layout 448+28、clippy（core/layout/dvi `-D warnings`）/ fmt、宏包回归 13/13、TRIP 177B + tripos 750B SHA 全绿。见 `docs/compat-baseline.md` 与 [战报](docs/archive/compat-xetex-tu-fontspec-2026-12-29.md)。
- **A4 兼容记分板落地 + A1 基线（2026-12-18）**：新建 `fixtures/compat/`（3 篇：`ctex-01-article` ctexart 论文、`ctex-02-report` ctexrep 报告、`en-01-article` article+amsmath/geometry/booktabs/xcolor）+ `scripts/compat-scoreboard.py`（判据：NTex 错 0 + 页数 == XeLaTeX GT + 纸张尺寸一致 + 72dpi 灰度平均像素差 ≤8）。**基线 0/3**，三个缺口：① `ctexart` 编号 `\section` 死循环（>150s；`\section*` 正常、`\section{Intro}` 报 `! Illegal unit of measure (pt inserted)`）；② 纸张尺寸未传播（`a4paper` 无效：PDF 恒 letter 612×792，GT A4 595×842）；③ `ctexrep` `\maketitle` 丢标题/作者（只出日期）；另 ctexrep 与 en-01 文本层/页数已对齐（待纸张修复后看像素差）。见 `docs/compat-baseline.md`。

**近期进展**（2026-12-17，新在上）：

- **M5 阶段六第三十一刀**：页面装配/shipout 快路——`NodeBuilder::leaders_seen` 血缘单调标志（整体回滚 `restore_full`、段内点火回退、投机采纳均只增不减 OR）使 `push_shipped` 跳过无引导符页树的 `materialize_leaders` 扫描；`insert_accumulate` 无顶层 `Node::Ins` 时恒等返回，保留页 `children` 的 `Rc` 共享句柄（免 `unwrap_or_clone` 整表克隆）。场景 A 改正文增量 6.50–6.75 ms（27.4–27.5x）→ **5.49–6.22 ms（29.5–35.6x）**，`phase inject block` 2.65→1.98–2.06 ms、`phase append node` 1.74→1.10–1.18 ms；场景 B 无回退。新增 4 把回归锁（`leaders_seen` 回滚存活 / 无 insert 共享句柄 / 复用注入不丢引导符 / 投机采纳合入 fork 标志），逐把反事实实跑红灯——其中投机锁首版因拒绝段顺序回退提前置位而**失锁**，改为单页单行 + warmup 牺牲段形状并加 `spec_rejected ≤ 1` 断言后反事实真红。**Codex 只读 review「可继续」无阻塞项**（采纳 2 项非阻塞建议：投机专锁加强 / SideEffects 例外说明；`mid_segment_fire` 专锁与 `last_par_line` 进 SideEffects 判等限制登记残留）。门禁：core 639 / layout 442、fuzz quick 7 / deep 7（串行 159.83s）、clippy（排除 GUI）/ fmt / TRIP 177B+750B SHA / 宏包 13/13 全绿。见 [战报](docs/archive/m5-stage6-blade31-leaders-seen-fastpath-2026-12-18.md)。
- **M5 阶段六第三十刀**：`BoxNode.children` 从 `Vec<Node>` 改为 `Rc<Vec<Node>>` 写时复制（纯表示层性能刀，语义零变化）：克隆盒子共享子节点列表，所有写入经 `Rc::make_mut`、按值取出经 `Rc::unwrap_or_clone`。靶向三处增量深拷贝：复用段注入 `contrib.clone()`（2.19–2.43ms → 0.175ms）、回滚点 `LayoutBoundary::capture`（0.974ms → 0.113ms）、`edit` 起始 `restore_full`（0.74–0.79ms → 0.091ms）；`materialize_leaders` 加 `has_leaders` 只读快查（无引导符子树不重写 children，消除共享后每页 CoW 整树复制，inject block 4.42→9.25ms 回归消除后 2.57ms），`resolve_row_rule_dims` 补 null-rule 预检免无谓 CoW；refresh 回滚点刷新补相位 6/17 计时（test-only）。场景 A 改正文增量 **12.31–13.20 ms（14.2–15.0x）→ 6.60 ms（28.7x）**，场景 B 无回退；新回归锁 5 把（4 把 CoW/leaders 幂锁 + 1 把连续复用不写脏集成锁）。**Codex 只读 review「可继续」无阻塞项**（4 项非阻塞建议采纳 3：嵌套 leaders 锁 / null-rule 预检 / 注释修正）。门禁：core 639 / layout 438、fuzz quick 7 / deep 7（串行 162.35s）、clippy（排除 GUI）/ fmt / TRIP 177B+750B SHA / 宏包 13/13 全绿。见 [战报](docs/archive/m5-stage6-blade30-children-cow-2026-12-17.md)。
- **M5 阶段六第二十九刀**：`Synced`/`DepsCleared` 两条复用通道的段边界统一为原地刷新——`refresh_boundary_after_synced_reuse` 推广为 `refresh_boundary_after_reuse(at, exp_hint, marks, keep_live_snapshot)`：Synced 行为同第二十八刀；DepsCleared 在 `restore_side_effects(side, false)` 后把活 `params`/`insert_regs` 原地写回 `doc.side`（先读 builder 再借 bounds），同样回写活 marks 按 `ROLLBACK_EVERY` 密度重建回滚点；`OutputSynced` 仍 `capture_boundary`。改动传播 `live_marks_boundary` 与两通道；测试侧线程隔离 `BOUNDARY_REFRESH_PROBE`（默认关闭，开启时刷新后逐字段断言 `doc.side == 活 side_effects()`）；新回归锁 3 把（DepsCleared 刷新 / Synced marks 两分支 + 回滚点重建重放 / 白名单参数 DepsCleared 保留活值），反事实（DepsCleared 回落 capture_boundary）2 红。场景 B 改宏体 `capture boundary` 3.24 ms/60 calls → 0，`boundary refresh` 2.40 ms/60 calls。**Codex 只读 review「可继续」无阻塞项**（采纳非阻塞建议 1：`\escapechar` 场景边界 32 是密度边界文案修正）。门禁：core 639 / layout 433、fuzz quick 7 / deep 7（160.04s）、clippy（排除 GUI）/ fmt / TRIP 177B+750B SHA / 宏包 13/13 全绿。见 [战报](docs/archive/m5-stage6-blade29-boundary-refresh-deps-2026-12-17.md)。
- **M5 阶段六第二十八刀**：同步态复用边界刷新免整份捕获 + 回滚段回滚点借用（改正文增量 ~5.6%）。见 [战报](docs/archive/m5-stage6-blade28-boundary-refresh-2026-12-17.md)。
- **M5 阶段六第二十七刀**：参数槽级归因首片（默认全局 + 已审计白名单）——`ChainDelta` 增 `param_changes`（`BTreeSet<ParamKey>` 白名单键）/ `param_global`（白名单外变化 → 保持全局失效），`non_register_values_differ` 去掉整份 params 比较；白名单 `ATTRIBUTED_PARAMS` = `\pdfrandomseed`(misc 64) + `\escapechar`(misc 34，53 个触名含 `expand_to_string` 构串入口 `\showtokens`/`\special`/`\pdfliteral`/`\pdfsetmatrix`/`\pdfximage`/`\mark`/`\marks` 族/`\shipout`/`\end`/`\output` 与 tracing 族 14 名)；闸 = core `cache_reject_reason_inner` + layout `reuse_verdict`/`output_reuse_verdict` 两闸、`SideEffects::matches_live` 用 `equal_except_attributed`、`seed_params_for_injection`/`restore_side_effects` 改 `mirror_snapshot = Synced` 回写；core 另有「出错段闸」（参数变化时 `error` 段重算）与 `tracing_esc_active` 闸（`\escapechar` 变化 + `\tracingcommands`/`\tracingrestores`/`\tracingassigns` 任一侧开启 → 全局失效）。**Codex 独立 review 判「需先修」**（2 项 P1：tracing 隐式读 escapechar 转录漂移、`expand_to_string` 构串入口漏项）→ 主控补齐 + 4 把 core 锁 + 1 把 layout 锁（含反事实：禁 tracing 闸该锁红）。33 段文档编辑白名单参数 `executed=32` → **`reused=31/executed=2`**；非白名单参数仍 `executed=32`。门禁：core 639 / layout 430、fuzz quick 7 / deep 7（串行 165.46s）、clippy（排除 GUI）/ fmt / TRIP 177B+750B SHA / 宏包 13/13 全绿。见 [战报](docs/archive/m5-stage6-blade27-params-attribution-2026-12-17.md)。
- **M5 阶段六第二十六刀（WIP 勘察，已由第二十七刀接续）**：参数名闭包 + 布局直接读集合不足以覆盖 VM 隐式参数读取。两把勘察锁实证：临时移除 params 全局比较但保留非空 delta 后，`\escapechar`→`\string` 增量输出旧 `\relax`（全量 `!relax`）；misc 64 的 `\pdfrandomseed` 不在参数映射表，增量旧 123 / 全量 456。临时生产改动曾还原；参数归因续做须先归因 VM 隐式读与特殊 misc 映射。见 [勘察战报](docs/archive/m5-stage6-blade26-params-attribution-2026-12-16.md)。
- **M5 阶段六第二十五刀**：寄存器值状态从全局失效改为槽级归因——`ChainDelta` 增 `reg_changes`（dirty 影子表键并集，单侧缺键算变化），读/写依赖闭包 ∩ 变化寄存器（宏体/别名/`countdef` 绑定/五类原语族，动态 `\csname` 保守）决定重算；非寄存器 `ValueState` 等仍全局失效。布局侧 `InsertRegs::equals_on` 按「已用 insert 类 ∪ 缓存段节点流（含 `\adjust` 递归）」归因，`matches_live` 归因比较后句柄比较其余字段；`Synced` 写回 insert 镜像、`DepsCleared` 保留活镜像（`seed_params_for_injection`/`restore_side_effects` 开关），`adopt_matching_side_handles` 不再采纳 insert_regs。33 段文档寄存器编辑 `reused=1/executed=32` → **`reused=31/executed=2`**；新增 7 锁（含真 latex.fmt 写零基线、写回原值重算、insert 相关类拒绝）+ 反事实（回退整份 ValueState 比较两锁红 executed=32）。门禁：core 630 / layout 425、fuzz quick 7 / deep 7（串行 166.41s）、clippy（排除 GUI）/ fmt / TRIP 177B+750B SHA / 宏包 13/13 全绿；CodeBuddy 只读 review「可继续」（无 P0/P1）。见 [战报](docs/archive/m5-stage6-blade25-register-attribution-2026-12-16.md)。
- **M5 阶段六第二十四刀**：复用判定热路径的读依赖闭包预计算成六类 `DepFlags` 存段缓存（判定读布尔；中性段精确，非中性段回退按活 eqtb 现算，语义逐段等价），`SideEffects` 判等后采纳快照共享句柄（`BoxFile` Rc / `insert_regs`）恢复 `ptr_eq` 快路。旧闭包遍历 4~5 次/复用段消除：改正文 4.97→4.40ms（-11.5%，7.0–7.7x）、改宏体 16.4→15.99ms、LaTeX 增量 38.1→30.4ms（-20%），复用/执行分布逐项不变。新增守恒锁 1 把 + 反事实（标志恒关 22 锁红、恒动态 82 绿）。门禁：core 629 / layout 419、fuzz quick 7 / deep 7（串行；并行 deep 红系 2GB VM 线程 EAGAIN 环境噪声）、clippy（排除 GUI）/ fmt / TRIP 177B+750B SHA / 宏包 13/13 全绿；CodeBuddy review「可继续」（Codex 额度尽、Claude 配置不可用）。见 [战报](docs/archive/m5-stage6-blade24-deps-flags-2026-12-16.md)。
- **M5 阶段六第二十三刀**：`\input`/`\include` 在非空 VFS 读指纹逐路径判等后可复用，其余外部 I/O 仍拒绝；对抗探针发现并补齐文件内部宏/写依赖合并。形状 G 转正、独立探针删除，正文编辑断言复用；新增六锁与反事实。外部 VFS 热更新不在 edit 契约，投机黑名单与 100x 目标口径不变。主控接管补全门禁（Codex 额度尽，CodeBuddy 独立 review「可继续」），修 clippy `type_complexity` 一处并加固两锁断言；core 629 / layout 418、fuzz quick 7 / deep 7、clippy（排除 GUI）/ fmt / TRIP 177B+750B SHA / 宏包 13/13 全绿。见 [战报](docs/archive/m5-stage6-blade23-input-vfs-reuse-shape-g-2026-12-15.md)。
- **M5 阶段六第二十二刀**：解除 `\parshape` 文档级整篇重放闸；E 实测先红，定位并补齐 `halign` 批量行盒贡献录制后恢复复用；三轮独立 Codex review 还补齐 core `\parshape` 组级保存/恢复 + `\global` retaining、builder 恢复时序（先收段后弹栈）与对齐单元静默组栈，终审修正两处测试弱化。词编辑锁 reused=17，靠后参数编辑 reused=14；新增 8 锁（core 1 + layout 7）、更新 1 锁与 E 正文复用断言，反事实亲跑红。核心/终测：core 629 / layout 412、fuzz quick 6 / deep 6 + E 三种子各 300 轮、clippy（排除 GUI 两 crate）/ fmt / TRIP 177B+750B SHA / 宏包 13/13 全绿；终审 review「可继续」（无 P0/P1），数学移位组 `$…\parshape…$` 既有作用域缺口登记 KNOWN-SIMPLIFICATIONS。见 [战报](docs/archive/m5-stage6-blade22-parshape-reuse-2026-12-15.md)。

- **M5 阶段六第二十一刀**：`insert_regs` 纳入 Rc 共享副作用快照与注入前播种；已用 insert 类在材料后的变更（含组尾恢复）走时序闸，关闭第二十刀残留 #1。主控验收通过（修 1 项 P1：投机 `adoptable` 的 `false &&` 禁用检查；core 628 / layout 405 绿、fuzz quick 6 / deep 6、clippy / TRIP 177B+750B SHA / 宏包 13/13；Codex review 通道额度尽不可用已登记，主控独立走读代行）；见 [战报](docs/archive/m5-stage6-blade21-insert-regs-seed-2026-12-15.md)。

1. **vlist 宽度口径对齐 tex.web vpackage**（2026-11-02）：竖直列表宽度从「max 全部子节点
   width」修正为 tex.web `vpackage`（L13187-13218）口径——只有 box（width+shift）/rule/
   leaders（取 leader_ptr 宽）贡献宽度，竖直 glue/kern 只推进自然高；下沉为 node.rs
   `vlist_width()` 单一 helper，`vpack`/`\vsplit`/插入体/页盒装配全部收敛（页盒 fire_up
   box255:=vpackage 同口径）。GT 铁证 `\vsplit` 探针 shift 计宽/胶不计宽逐点一致；
   回归锁 6 把；core 605 + layout 全绿、tripos 12页/750B、宏包 13/13。
   全录 [docs/archive/vlist-width-vpackage-2026-11-02.md](docs/archive/vlist-width-vpackage-2026-11-02.md)。
2. **expl3 载入闭包补件**（`76d11bb`，10-09）：fixtures 51 件缺件（5 `enc.def` + 41 base `*.fd` +
   hyphen/zerohyph + utf8 系）补齐后 `latex_probe` `pass1 OK, dumped=true`，载入终点
   **89.4% → l.38446（95%+）**，残 1 错（`Missing number @38446`）可恢复。
3. **`--auto-pkg` 引擎接线**（`3f09883`，10-09）：typeset 前 quick-scan 包名单，VFS miss 项走
   `ntex-pkg` resolve → `SourceChain` 取料注入；缺包报错含包名 + 反查指引。
   实测 enumitem 零手工备料 0 错出 DVI。
4. **错误恢复刀A/C**（`0f271ee` / `c0849ed`，10-09~10）：`fetch()` 向扫描语境暴露 Source EOF +
   定界参数 EOF 恢复臂（插 `\par`、废弃坏宏调用）；`\errhelp` 消费链（interaction 门控 + 组作用域）
   + `\errmessage`/`\message` 实参展开吞错修复 + error_anchor 跨扫描污染修复。
5. **宏包 CI 回归集 13/13 全绿**（刀D~I，10-10 ~ 10-11）：`scripts/pkg-regression.py` 13 包矩阵；
   刀D 首跑 **9/13** → 刀E/F/G（`\ifdim` 谓词展开臂 / `scan_dimen` 循环展开臂 / `^^` 置换 reswitch）**12/13**
   → 刀H（pdfTeX protrusion 原语族 `\rpcode`/`\lpcode`/`\pdfmatch`/`\pdffontexpand`）
   → 刀I（`\pdfprotrudechars`/`\pdfadjustspacing`）**13/13 收官**；基线
   [docs/pkg-regression-baseline.md](docs/pkg-regression-baseline.md)（HEAD `6515add`）。
   **刀P三轮回归清除（`f094a56`，10-14）**：远端刀Y/Z 合流后全矩阵复测发现 amsmath
   0→114 锁 FAIL——worktree 逐提交二分定责刀P二轮 `recover_groups_to_math_scope`
   误伤 align inline math；收窄触发条件后 0 错 PASS，**13/13 维持**（教训：守卫修复
   必须同时验「漏」与「误伤」两把锁，远端合流后必跑全量回归集）。
6. **TRIP/ETRIP 语义收口五连**（刀J~N，10-11）：`\the parshape` 内部量臂 + pass2 fatal 三连
   （`b0913c6`）、`\end` 救济语义（`e207209`）、halign preamble 展开臂（`a331a66`）、
   `\message` 恢复边界（`5179b89`）、`\let` 别名原语两阶段执行语义
   （`f46432d`，**TRIP endgame 打通**）。
   **TRIP endgame 十三连（刀O~X + P三轮，10-12 ~ 10-14，Codex gpt-5.5 接力）**：
   deadcycles 全局性+超限强制 ship（`e2e767d`）、`\PAR` 组恢复三条路径全清
   （`03a7b9b`+`f094a56`+`658edad`）、Output loop 门控+诊断（`d78ff29`）、
   `\output` save/restore 时序（`cfcdb71`）、`\vadjust` penalty 进页材料（`fbd0032`）、
   段内 penalty 与页断点分离（`0d5d305`，页数 31→9 虚假 ship 全消）、输出例程回投
   生命周期（`6c58296`，`\end` 例程内可恢复）、断页重启动 yield（`638f65a`）、
   畸形 math/alignment 恢复组态（`0f15264`）。现状：**9 页/0 Engine error、
   deadcycles/Output loop 链与 GT 同构**，残差收敛中（GT 16 页）。
7. **wasm 裸 trap 根因修复**（2026-10-11，工作区未提交）：`edef` 探针里**无条件** `Instant::now()`
   （`e1a5bb33` 起）在 wasm32 无 OS 时钟 → `panic = abort` 下成无位置裸 trap；`\edef`/`\xdef`
   是全部 LaTeX 文档的必经路径 ⇒ 工作台 LaTeX 模式一编译即炸（native 单测 / 深 fuzz 全绿照不出）。
   修：`prog_start` 改惰性 `prog.then(Instant::now)` + `tests_wasm_clock` 回归锁；
   KNOWN-SIMPLIFICATIONS §5 已登记（含 fuzz 片段表缺 `\edef`/`\xdef` 的覆盖缺口）。
7. **save_stack retaining 语义**（刀N，10-19 ~ 10-20，Codex gpt-5.6-terra 实施
   + Claude 两轮 review + 主控收口）：tex.web 弹栈 "unless eqtb[p] holds a global
   value" 分支落地——`SavedValue::Param` 加 retained 旗标，全局赋值标记同槽旧条目
   失效，restore 时丢弃并转录 `{retaining <当前值>}`；顺带撤销 `\vsize.pt` 零值
   读值守卫（tex.web 无条件赋值，GT `\vsize.pt`=0.0pt 铁证）。TRIP 现场实证：
   trip.tex L151 `\global\vsize=16383.99998pt` 此前被组结束冲回 2000pt（断页链
   全变），修复后 **tripos 从 1 页硬失败 → 13 页 0 错**（GT 12 页，残差 =
   `apply_layout_defaults` 运行时覆盖快照 misc 槽，下一刀靶）。core 563 +
   layout 313 全绿（含 4 把 GT 对拍锁）/ clippy 0 / pkg-regression 13/13 /
   small2e 0 错。残留：寄存器族 retaining 未接、Eqtb 侧 trace 打保存值、
   「值不变不 push」hack 待随层级模型退役。全文见
   [docs/archive/save-stack-retaining-2026-10-20.md](docs/archive/save-stack-retaining-2026-10-20.md)。
8. **刀 AJ R8 WIP（未提交，10-20）**：当前 HEAD 新构建下 tripos 基线实为 13 页、
   `pagegoal=16383.99998pt`。诊断见裸 EOF 前已 ship 12 页，`finish` 误冲第 13 页；
   CLI 严格 EOF 门控后为 12 页，core 563 + layout 314 / pkg 13/13 绿，trip.tex 177B。
   Claude Code review CLI 尚未返回审查结论，未提交推送；卡点与原始输出见
   `/tmp/bladeAJ/r8-report.md`。
9. **刀 AJ R12（已推 `65bb62e`，10-20）**：修复 `\the` / `\showthe`
   的 `\lastkern`、`\lastskip` 镜像误读，`scan_int` 通用参数臂抢先命中，以及
   外层 vmode 贡献列表被页构建器抽空后的 `last_*` 回读。hmode/vmode 双轨探针
   已与 pdfTeX 的 5.0pt / 327680 对齐；core 563 + layout 316、仪器 13/13、
   宏包 13/13 全绿，tripos 12 页 750B、构造页 177B。**全本 TRIP 仍 9 页、
   Missing number 13（GT 16 页、6）**，首个可见前序节点分叉在 L190 的
   `\unkern` 后（GT `\lastkern=2pt`、NTex 0）；R12 原战报按当时门禁记录为 WIP，后续由主控提交。
   原始输出与卡点见 `/tmp/bladeAJ/r12-report.md`。
10. **刀 AJ R13 WIP（未提交，10-20；起点 `65bb62e`）**：已定位 TRIP L189 的
    `\discretionary` 第三组 `\kern2pt` 被 NTex 字符化时丢弃；GT 的尾 kern 属于
    replacement，`\unkern` 不得删除。定向修后 L190 `\lastkern` 0→**2pt** 对齐，
    core 563 + layout 318、宏包 13/13、仪器 13/13 全绿，tripos 12 页 750B、构造页 177B；但全本仍
    **9 页 / Missing number 13**（GT 16/6），L317 `\lastskip` 仍偏差且 L296 的
    数学/组恢复先分叉。按收敛门禁保留 WIP，不提交推送；原始输出与卡点见
    `/tmp/bladeAJ/r13-report.md`。
11. **刀 AJ R14 WIP（未提交，10-20；起点 `f915563`）**：GT 组栈确认为外层
    math shift → vtop → 内层 math shift；NTex 在内层 `$$` opening 前把 vtop
    误作未闭组回收。两版窄探针均到 0 错，但 trip.tex L298 `\ifvmode…\fi`
    均触发约 11.9s watchdog，已逐版撤销。最终源码仍为 9 页 / Missing number 13，
    core 563 + layout 318 全绿；未过全本门槛，不提交推送。诊断、原始输出与
    下一步可证伪卡点见 `/tmp/bladeAJ/r14-report.md`。

    **刀 AJ R16 ✅ 收口（`306a250` 已推，10-21，Codex gpt-6-sol 一轮 + 主控收口）**：
    保留 R15 的 mode 分派与 vtop 组保护；显示数学收尾先恢复外层模式，再用展开后的
    token 检查配对 `$`，使 TRIP L296-298 的 `\ifvmode` 真支与 GT 对齐。全本无挂死，
    9 页，组错配族 Too many `}` / Missing `}` / Missing `$` 分别为 1/2/7（此前
    3/4/11）；Missing number 仍 13（GT 6、16 页）。core 565、layout 320、宏包
    13/13 全绿；tripos 12 页零错。Claude 外部 review 300s 超时（0B，R14 同型通道
    故障），按刀 AJ R11 先例主控亲自 review（放行，无必修项），缺席事实记入战报。
    逐字页序仍待后续收口；**下一刀靶** = Missing number 13→6 主发散源 + tripos
    页内容空（每页 0B vs GT 21B，`apply_layout_defaults` 覆盖快照 misc 槽链）。
    战报 [docs/archive/blade-aj-r16-closure-2026-10-21.md](docs/archive/blade-aj-r16-closure-2026-10-21.md)。

12. **Tauri 裸 `multline*` 片段修复**（10-20，未提交）：片段补壳按标准数学环境
    自动加载 `amsmath`（Tauri JS / native studio Rust 同步）；用户原公式实际 WASM
    从 5 条错误 / 0 页恢复为零错 / 1 页，补壳与显式整文档的盒树和 DVI 完全一致。
    回归用例：`fixtures/repro/repro_multline_fragment.tex`。

13. **Tauri 多列公式与 blindtext 文档闭环**（10-20）：周期对齐列扩展已修
    （`169d284`），三组等号横坐标与 LaTeX 参考逐 sp 一致；补齐 blindtext 官方资产，
    修复行末反斜杠读取、默认语言及 `prevdepth` 初值偏 1sp 引发的空白首页。
    发行 fmt 已真实重建，原文档零错一页、标题和两段正文均可见。验证与归档见
    [tauri-align-blindtext-2026-10-20.md](docs/archive/tauri-align-blindtext-2026-10-20.md)。

14. **默认常用宏文件资产补齐**（10-20）：新增 3,533 个运行文件，覆盖清单中的
    27 个宏包及 3 个文档类入口；上游依赖容器 SHA-512 与实际发行文件 SHA-256
    均登记，15 个基础宏文件保留既有版本，默认 fmt/字体不变。实际 Tauri bundle
    全部 3,932 个主名覆盖，资产校验加入 `make check`。最小 WASM 加载/出页
    **19 PASS / 10 ERROR / 1 TIMEOUT**，兼容限制与复现范围见
    [归档](docs/archive/default-tex-assets-2026-10-20.md)。
    **✅ 10 ERROR 家族收官（2026-11-05 复核，HEAD `bb45c12`）**：`scripts/asset-load-audit.sh`
    CLI 通道全矩阵重跑 = **27 PASS / 3 ENGINE-GATE / 0 ERROR / 0 TIMEOUT**——
    8e506b2 的 10 ERROR（biblatex/beamer/minted/tikz/pgfplots/standalone/ctex/
    ctexart/xeCJK/fontspec/unicode-math）已由后续各刀（pdfmdfivesum/pdfliteral 族/
    pdfpageattr/pdffilemoddate/fandol 分支等）全部消费；仅剩 xeCJK/fontspec/
    unicode-math 三项 XeTeX 系引擎门（pdfTeX 语义下 by-design 拒绝，与真 pdfLaTeX
    同构，非缺陷）。**资产审计专项收官**，队列②完成。

15. **真实文档验收收尾**（10-21）：`\mathop{...}\nolimits` 形成的 `Classed(Op)`
    现按 tex.web `op_noad` 接受 limit 控制并保留上下限布局 subtype；`figure` 后直接
    `\end{document}` 的最小复现于当前 HEAD 已零错，新增端到端回归锁。论文原文未改，
    新构建基线 **42 页/2 错** → 修复后 **42 页/0 错**，`dvipdfmx` 零 image special
    警告，PDF `/tmp/real-doc/technical-report-ntex-final.pdf`。GT **54 页**；页面文字
    NTex 常排到 y≈780–799pt、GT 常止于 y≈660–672pt，残差归于纵向断页/输出定位，
    不能靠数学或浮动体错数解释。core 571 + layout 322、TRIP 构造 177B、tripos
    12 页/614B/0 错、宏包 13/13 绿。证据与原始输出索引见
    [docs/archive/real-doc-closure.md](docs/archive/real-doc-closure.md)。

16. **刀 AJ R18 equation 几何修复**（10-21）：`\begin{equation}` 的后续公式因 VM
    `\displaywidth` 保持 360pt、布局镜像却被组尾恢复为 0，旧入口的“数值未变”守卫
    跳过同步，导致公式 x0≈17pt、编号插入公式中。现每次进入 display 都同步
    `\displaywidth`，10 处同款公式与 pdfTeX 的 x0=203.2pt、第二式 x0=325.8pt、
    编号右缘 x1=484.4pt 一致；真实文档仍 42 页/0 错（GT 54 页）。core 571 +
    layout 323、tripos 12 页/614B、构造页 177B、宏包 13/13 全绿。编号
    “x1>500pt”的原验收阈值与 GT 484.4pt 相矛盾，按 GT 版心右缘验收。
    证据与原始输出见 [R18 战报](docs/archive/blade-aj-r18-report-2026-10-21.md)。

17. **刀 AJ R19 纵向版心修复**（10-21）：双引擎确认 `\vsize=\textheight=541.40024pt`
    本来一致；页构建器却只为无名胶水累计高度，漏算带名 `\baselineskip`，使
    541pt 的 `pagegoal` 容纳约 700pt 正文。现正页高时统一计入带名胶水，并保留
    INITEX 零页高构造期的既有 TRIP 行为。真实文档 **42→53 页**（GT 54），
    页底超 752pt **26→0 页**，最底 y=701.43pt（与 GT 相同），两趟 0 错。
    无浮体 `article` 探针 10→14 页（GT 14）；公式几何 x0=203.2/x1=484.4
    不回退。完整验证与原始输出见 [R19 战报](docs/archive/blade-aj-r19-report-2026-10-21.md)。

18. **LaTeX 官方三文档数学链三签名收口，终验 WIP**（10-21）：`split` 所需
    `\everydisplay`、数学字符按真实模式成 Op noad、`\mkern-\thinmuskip` 的 mu
    尺寸扫描分别修复并提交（`777ef95`/`97e8f0e`/`a276f8e`）。T1/T2/T3
    两遍原文重排为 **45 页/18 错、39 页/9 错、50 页/0 错**（GT 44/41/46 页），
    三数学签名在 T1/T2 均归零；T1 的 `! OK.` 信息行另计 15，不入错数。
    core 575 + layout 325、宏包 13/13 全绿，TRIP 构造 177B；tripos
    12 页/750B、Transformer 53 页/0 错均与本轮起点 a933fe6 实测一致，
    任务给出的 614B/42 页为较早口径。T1/T2 残错及 GT 页数差仍待收口；
    证据与 PDF 见 [终验战报](docs/archive/docfix-closure.md)。

19. **testmath「原始代码泄漏」R20 定性，WIP**（10-21）：抽查的 p17–p35
    反斜杠源码是官方 `testmath.tex` 刻意展示的示例（`verbatim`、`\cn`）；
    GT PDF 同样含这些源码。独立最小探针显示 `\pmod`、`\genfrac`、
    `\boldsymbol` 的 `\meaning` 与 pdfTeX 一致，单页 PDF 渲染出取模、分式和 π，
    无命令名裸排。重排 testmath 仍为 **39 页/9 错**，GT **41 页/0 错**；
    两份 PDF 的上述三命令原样文本出现次数均为 2/7/8。原「约 180 处泄漏」
    指标被 GT 对照证伪，不据此补命令或改定义机制。九条已有错误与页数差
    另案定位；证据与限制见 [R20 战报](docs/archive/blade-aj-r20-report-2026-10-21.md)。

20. **刀 AJ R21：testmath 九错清零、发行 fmt 的 `\error` 冲突解除，官方文档验收仍 WIP**
    （10-22）：显示公式后的显式 `\par` 复位续排状态，消除 amsthm 定理/proof
    交界 `missing \item` ×5；无花括号数学重音消费 nucleus，消除 `Missing { inserted`
    ×4。重建 v24 `latex.fmt` 后 `\error` 在 LaTeX 格式中未定义，amsldoc 的
    `\newenvironment{error}` 成功。两遍原文：T1 **44 页/2 实质错**（嵌套重音
    `\macc@nucleus`、索引末尾 multicol 模式），T2 **39 页/0 错**，T3
    **50 页/0 错**；GT 分别 44/41/46 页、均 0 错。core 577 + layout 327
    与集成测试全绿，Transformer 真实文档 53 页/0 错、TRIP 构造 177B、
    tripos 12 页/750B、宏包 13/13 保持。页数差及 T1 两错继续跟进，
    数学重音字形编号仍未传到布局（见 KNOWN-SIMPLIFICATIONS），
    [R21 战报](docs/archive/blade-aj-r21-report-2026-10-22.md)含原始输出与 PDF。

21. **视觉对比组 3 表格纵向挤压修复，字形待续**（10-23）：`p{}` 对齐单元格内的
    `\vtop` 被单列表现场误判为外层竖模式，首段多插零宽 `\parskip`，使单元格
    高度变 0、深度多出 5.51pt；长表每行累计后压到页码。改用盒子组判定内部
    竖模式，回归锁修前红、修后绿。表格探针 816.23pt→565.20pt，与 pdfTeX
    565.20pt 对齐；fntguide 同源重排表格四处行坐标逐项一致，T3 50→49 页/0 错
    （GT 同源 46 页，冻结官方 PDF 41 页）。core 577 + layout 334、tripos
    750B/12 页、TRIP 构造 177B、Transformer 53 页/0 错、宏包 13/13；
    T1 44 页/1 错，T2 40 页/0 错。TS1 尖括号字体通道与 22 对最终复核仍待续，
    诊断现场 `/tmp/avd-group3/WIP.md`。

22. **代码健康重构：SavedValue 与赋值路径**（10-23）：R1 五种寄存器保存项合并、R2 五个
    `assign_*` 共用流水线并将 `\tracingassigns` 收为 helper、R3 参数映射单一事实源；
    `\toks` tracing 的唯一行为变更单独提交并有转录测试。四步 core 580→581、layout 334
    全绿；TRIP 构造 177B、tripos 750B/12 页/0 错、Transformer 53 页/0 错、宏包
    13/13、T1 44 页/1 错、T2 40 页/0 错、T3 49 页/0 错；公式 x0=203.2pt、
    编号 x1=484.4pt，页底越线 0 页。与 `a4b4815` 同目录对拍的五份 DVI
    （tripos、Transformer、T1/T2/T3）SHA-256 全同。R4 文件拆分留下一刀；Claude 简报尝试超时。
    证据与限制见 [重构战报](docs/archive/refactor-saved-value-2026-10-23.md)。
    R4 已完成，见 [R4 文件拆分战报](docs/archive/refactor-split-r4-2026-10-23.md)。
23. **数学重音 skew/放大链**（10-23）：tex.web `make_math_accent` 三件语义——TFM
    list_tag 重音字形渐进放大、lig_kern skew 定位（`xn_over_d` 字阶缩放）、vbox 高度
    补偿 kern；`\skewchar` 全链路（FontSink 新事件 + 增量镜像 + fmt v25→v26 携带
    skewchars 覆盖表）。core 581 + layout 335 全绿（新回归锁 0x62/0x63/0x64 链）；
    trip 177B、tripos 12 页/750B、T1 44 页/1 错、T3 49 页——四份 DVI 与 R4 基线
    SHA-256 逐字节相等；T2 40 页/0 错 DVI +31B（skew kern 生效，日志逐行一致）；
    宏包 13/13；GT 对拍真 TeX：窄 shift 0.14294 逐位一致、宽 4.45254 vs 4.45255
    （1sp 舍入）。发行 latex.fmt 已重生成 v26 入库。
    见 [战报](docs/archive/math-accent-skew-2026-10-23.md)。
24. **biblatex 加载与出页闭环**（10-23）：真根因是 `\meaning` 漏印 `\long`，致 etoolbox 的 `\patchcmd\ifthenelse` 重新分词核验失败；修复后 0 错、`Hello.` 出 1 页 DVI/PDF，core 582 + layout 335、宏包 13/13、trip 177B/tripos 12 页 750B、T2 40 页/T3 49 页均守基线；见 [战报](docs/archive/biblatex-closure-2026-10-23.md)。
25. **ctex/ctexart Fandol native DVI 闭环**（10-23）：`unavailable` 真因是 CLI 把 `\pdfoutput=1` 信号送给只写 DVI 的引擎，ctex 上游在 pdfTeX PDF 模式显式拒绝 Fandol；对 ctex 自动选其 pdfTeX/DVI 分支后，原样中文探针 0 错出 1 页 DVI，dvipdfmx PDF 文本层含“中文测试”；core 582 + layout 335、宏包 13/13、trip 177B/tripos 12 页 750B、T2 40 页/T3 49 页守基线。仓库 `ntex-pdf` 的 CJK mapline 和自包含 Fandol 资产仍待续；见 [战报](docs/archive/ctex-fandol-2026-10-23.md)。
26. **xeCJK 首错勘察**（10-23）：原样探针仍停在 l3 消息包装；独立 8 行探针复现 `\__iow_wrap_next_line:w` EOF，而直接长文本包装通过。首个确定门槛是 `xeCJK.sty:44` 的 XeTeX-only critical 消息，属 XeTeX 系能力边界；消息包装的终止符/展开差异留后刀。见 [战报](docs/archive/xecjk-survey-2026-10-23.md)。
27. **l3 `\iow_wrap` 扫描中断修复**（10-23）：根因是 `\if`/`\ifcat` 的 `\noexpand` 操作数把 `\let` 字符别名误归 relax/256，导致 `\c_space_token` 与结尾宏误判字符码相等，提前吃掉包装尾哨兵；修复后 critical-wrap 仅有预期的 xeCJK critical 消息，direct-wrap 0 错出 DVI，三探针脚本加断言。core 回归锁和全基线见 [战报](docs/archive/iow-wrap-fix-2026-10-23.md)。
28. **今日四刀测试补强**（10-23）：新增前缀显示、字符别名边界/分组、ctex 快扫边界与数学重音位移回归锁；core 586、layout 336、仪器 14/14、tripos 12 页/750B 全绿，顶层 `\input` 漏检以 ignored 用例登记；见 [战报](docs/archive/test-hardening-2026-10-23.md)。
29. **交互旗标与 accent 非零 kern 双靶**（10-23）：修复 `--interaction` 在 `.fmt` 导入前设置而被格式状态覆盖，并把旧 CLI 测试中的未定义 `\error` 改为真实的 `\errmessage`/`\the\interactionmode` 断言；数学重音补 `f/A` 非零 skew kern 用例。core 586、layout 336、CLI 6、仪器 14/14、tripos 12 页/750B/0 错、宏包 13/13 全绿；见 [战报](docs/archive/interactionmode-and-accent-2026-10-23.md)。
30. **beamer 最小闭环：`\pdfpageattr`/`\pdfpagesattr` toks 参数**（10-24）：beamer 经 hyperref 链每页 shipout 触发 `\pdfpageattr`，注册前每页 2 错（Undefined + `\the` 误用）。实现为 Expander 独立字段（GT 实锤与 `\toks32765` 隔离，非寄存器槽），赋值臂走 `set_every_scoped` kind 7/8 组局部恢复；GT 实锤 toks 赋值不展开（递归 `\the\pdfpageattr` 形态真 pdfTeX 也 capacity exceeded——上轮遗留锁期望错按 GT 修正）。**关键教训：fmt 快照是 eqtb 权威源，「单测绿 + plain 绿 + fmt 红」= 快照陈旧非注册缺失，重生成发行 fmt（9097042B）入库后全通**。发行资产树口径 beamer 最小文档 0 错 / 22493B DVI / PDF 文本层 `Hello beamer.`。core 587 + layout 336、宏包 13/13、trip 177B/tripos 12 页 750B（`--no-plain` 姿势再证）；WASM 资产包通道复现环境缺失，审计表 beamer 行升级待下轮复测。**⚠ 上一轮工作树在方案重构中途被打断（BUILTINS 长度没改=编译崩+赋值臂缺失），战报早期验证数字出自中间态不可信；cron 接管轮补齐三处后全链亲测收口**。见 [战报](docs/archive/beamer-pdfpageattr-closure-2026-10-24.md)。
31. **`\pdfliteral` 三模式 + `\pdfcatalog` openaction 吞参**（10-24）：`\pdfliteral` 升级 origin/direct/page 三模式（origin 按 pdftex 内容流铁证以 DVI 当前点锚 `q 1 0 0 1 x y cm … Q` 包裹，三标签载荷防歧义），`\pdfcatalog` 补 openaction 子句完整吞参（关键字只扫一次按命中分支吞实参——重复 scan_keyword 同词第二次必不命中，曾漏数字实参成 Missing { 回归）。hyperref 真实文档 PDF 文本层不再泄漏 `openaction goto page 1{/Fit}`，宏包回归 hyperref 相似度 93.0%→**100.0%**。page 模式页级隔离未实现（KNOWN-SIMPLIFICATIONS 登记）。review 通道 124 超时登记不可用，主控亲自 review（发现并补登记 1 项简化声明缺失）。core 590 + layout 336、clippy 0、宏包 13/13、trip 177B/tripos 12 页 750B SHA `574045fb` 与基线逐字节相等、beamer 最小文档 0 错。见 [战报](docs/archive/pdfliteral-catalog-closure-2026-10-24.md)。

32. **`\pdfmdfivesum` 原语 + pdftexcmds/minted 探测链闭环**（10-25）：cron 前轮 Codex
    WIP 主控接管收口——pdfTeX 可展开摘要原语真语义（RFC 1321 直译零依赖；
    text 形实参全展开取字节、`file{name}` 花括号形取文件摘要、缺文件空展开），
    四处接线与 `\pdfstrcmp` 同族同构（枚举尾部追加 `.fmt` 序号安全 + 发行
    latex.fmt 重生成入库）。pdftexcmds 0 错载入探测 native 后走原生分支，
    text/file 双形值与 pdflatex GT 逐字一致。core 593 + layout 336、clippy 0、
    宏包 13/13、trip 177B/tripos 12 页 750B、small2e 0 错全绿；Claude 定向
    review「可继续」（本轮通道正常），建议项 file 形 VFS 单测已补（GT 实测值）。
    语法陷阱（真 pdfTeX file 形必须花括号，裸名 GT 同报 Missing {）与
    「0 错 ≠ 链路通」（探针忘 makeatletter 时 `\pdf@...` 被切碎仍 0 错）
    见 [战报](docs/archive/pdfmdfivesum-pdftexcmds-2026-10-25.md)。

33. **`\pdfliteral` origin 模式 CTM 累积语义对齐 pdfTeX**（10-26）：cron 前轮 WIP
    主控接管收口——旧实现每 literal 包 `q 1 0 0 1 x y cm … Q`，`Q` 弹栈丢弃
    未完结路径致 **tikz 线条全部消失**；真 pdfTeX 语义 = 裸 `cm` 锚不包 q/Q、
    平移跨 literal 持久累积（dx/dy 相对上次锚点增量）、同点连续 literal 只锚
    一次、绝对坐标操作前累计取负复位。页级 acc 累积器实现 + 回归锁
    `origin_literal_writes_bare_cm_with_accumulating_translation`（锚一次/无
    重复锚/复位取负/二次锚增量四断言）。端到端：real-tikz 8 项 drawing 逐点
    同形、唯一恒定偏移 (0.40,0.26)pt（排版侧画布锚点微差）、PNG 墨迹像素
    GT 2472 = NTex 2407。ntex-pdf 35（+1 回归锁）+ core 594 + layout 336、
    clippy 0、tripos 12 页 750B SHA `574045fb` 逐字节相等、宏包 13/13。
    Claude 定向 review「可继续」5/5（状态机不变量/浮点精度链/q-Q 平衡/
    兼容面/工程面），4 条注释与文档债备注已随手清。见
    [战报](docs/archive/pdfliteral-origin-ctm-2026-10-26.md)。

34. **standalone.cls 闭环 + `\pdffilemoddate` 原语 + 资产审计矩阵入库**（10-26）：cron 前轮
    WIP 主控接管收口——pdfTeX 可展开文件时间原语（`D:YYYYMMDDHHMMSS` 串，Hinnant
    civil-from-days 零依赖），三展开位 + `is_expandable_prim` 白名单 + BUILTINS 457→458
    （枚举尾部追加，fmt 已重生成入库）。**接管补刀 = CLI VFS 链 `file_mtime` 断链**：
    trait 新方法走默认实现，`SearchPathVfs`/`KpsewhichVfs` 两层包装均未转发，CLI 探针
    恒空展开（单测通道 LocalVfs 直读照不出——「trait 加默认实现的新方法，包装器必须
    显式转发并在 CLI 通道 e2e」教训入库）；补转发后 CLI 返回真值。已登记偏差（KNOWN-
    SIMPLIFICATIONS 10-26 条）：GT 输出本地时区（`+08'00'`）vs NTex UTC + `Z`——
    filemod/standalone 只按位比对数字段，偏移段不参与比较语义，无害；WASM MemVfs
    恒空展开（确定性换真实时间）。**验收：standalone 最小文档 0 错 1 页，DVI→PDF
    与 GT pdflatex 逐像素 md5 相同**；core 595（+1 锚点锁）+ io 8（+1 链路锁）+
    layout 336、clippy 0、宏包 13/13、trip 177B/tripos 12 页 750B MD5 逐字节相同、
    small2e 双通道（自动检测 + `--fmt` 快路径）双 0 错。**新工具 `scripts/asset-load-audit.sh`
    入库**（CLI 通道 30 项资产审计矩阵）：现状 **27 PASS / 3 ENGINE-GATE（xeCJK/
    fontspec/unicode-math，XeTeX 系 by-design）/ 0 ERROR / 0 TIMEOUT**——对照
    8e506b2 WASM 基线 19/10/1，近四刀（pdfmdfivesum/pdfliteral 族/pdfpageattr/
    本刀）连带清偿 minted/tikz/pgfplots/beamer/standalone/biblatex 全部 ERROR。
    见 [战报](docs/archive/standalone-pdffilemoddate-2026-10-26.md)。
    **10-27 收口勘误**：①上轮入库 fmt 系中间态二进制产物（早于 primitive/builtins
    最终编辑，缺第 458 builtin 名，新二进制报「未知原语编号」）——本轮 HEAD 二进制
    重生成入库，教训「fmt 重生成必须是 WIP 收口最后一步」入战报；②Claude Code
    定向 review 通过（3 low 非阻塞，措辞两处已改，2 笔技术债登记）；③复测全链绿
    （core 597/tripos MD5 逐字节相同/宏包 13/13/审计 27+3/0）；④asset-load-audit.sh
    相对二进制路径 bug 顺手修。

35. **vsplit splittopskip/mark 语义刀**（10-30）：cron 前轮 WIP 主控接管收口——
    `prune_vsplit_top` 对齐 tex.web `prune_page_top`（删到首个盒/规则、穿透
    Mark、首盒前插 `max(0, splittopskip−首盒高)` 胶水）+ `\vsplit` marks
    写入侧（splitfirst/splitbot 按 class 分桶，切分前清、first 保首/bot 覆盖）。
    GT 对拍真 etex 四探针逐字一致（双类 mark 两次切分/余量高度/负宽钳制/
    fallback 路径）。review 通道 124×2 登记不可用，主控亲自 review（Rule
    dimensions 臂/调用点全覆盖/mark 顶层语义/clippy 逐项核过）。layout 344
    （+3 回归锁）、clippy 0、trip 4/4、tripos 12 页 750B SHA `574045fb` 逐字节
    相等、宏包 13/13。见 [战报](docs/archive/vsplit-splittopskip-marks-2026-10-30.md)。

**历史刀**（≤ 2026-09-18，全文见 [docs/archive/](docs/archive/README.md)）：

- **第十八刀** 尾递归鞍具校准 → `make check` 797 → **800 全绿**；pdfTeX 对照证明原否定结论有误；
  **真实主墙仍未越过**（输入栈泄漏与 Call/Ret 均已证伪）。
- **第二十五刀** `\the\value{counter}` 操作数宏展开 → corpus `\the` 同源错误群清零
  （`small2e` `^!` 7→4、`lppl` 60→31、`sec1` `\the` 错 1→0）；`ntex-core` 435 passed。

**现场四连**（2026-09-24 / 09-25，全部有 GT 逐字/DVI 对照）：

1. **EC「TC」TS1 字形通道**（`e87321b`）：`\thanks` 脚注标记（`\textasteriskcentered`）
   走 TS1/`tcrm*`，此前预览方框 + 工作台 `Font … not loadable`。修：`ts1_to_unicode`
   （槽位锚定 `ts1enc.def`）+ EC 四位数尺寸名归档 + `assets/tfm` 随包 5 族度量；
   残差见 [docs/KNOWN-SIMPLIFICATIONS.md](docs/KNOWN-SIMPLIFICATIONS.md) §5。
2. **`cur_font` 组回滚**（2026-09-25）：tex.web 的 `cur_font_loc` **是 eqtb 字**（随组保存），
   NTex 的 expander 镜像是裸字段 → `\LaTeX` 徽标内层 `\fontsize\sf@size\z@\selectfont`
   的字体泄漏出组，第二个徽标起的 `\kern-.36em`/`\kern-.1667em`/`\lower.5ex` 全按内层
   字体的 quad/x-height 算——用户看到"LaTeX 的 a 位置不对"。修：`SavedValue::CurFont`
   （排版侧 `NodeBuilder` 早有 `font_stack`，缺的只是 expander 这一半）。验收：用户样张
   DVI 与 pdfTeX 逐指令一致（±1sp 取整），文档纵向节奏同时回正 ~13pt；回归锁
   `ntex-core::expand::tests::cur_font_is_saved_and_restored_by_groups`（去修复必红）。
3. **工作台字形覆盖面**（2026-09-25）：`ui/fonts` 只覆盖手挑的少数 CM 尺寸 → 用户两条
   现场（`\LaTeX` 徽标 A 灰方框 = `cmr8`；`$E=mc^2$` 不渲染 = `cmmi12`+`cmr8`）。
   修：按 `ot1cm*.fd`/`om*.fd` 声明的名字矩阵补 33 个 LM OTF、`GLYPH_FONTS` 重写
   （70 名）、`lm_file_name` 补 `lmromanslant`/`lmromancaps`/`lmmono*-italic|slant|caps`/
   `lmromanunsl`/`bolditalic`/`lmsans*-oblique|bold`/`lmsansdemicond` + 数学粗体与大字号族
   （顺手改对 `cmsl` 的错名：LM 里的文件叫 `lmromanslant*`，不是 `lmroman*-oblique`）。
   两面由 `ui_font_manifest_matches_rust_claim`（名单↔映射）与
   `workbench_manifest_covers_fonts_used_by_latex_docs`（文档级：探针文档用到的每个
   字体都有轮廓 + 度量）钉住；遗留见 KNOWN-SIMPLIFICATIONS §5。
4. **`\limits`/`\nolimits`（limit_switch）**（2026-09-25）：`\[ \int_0^1 \frac{dx}{e^x} \]`
   的上下限堆到积分号**上下左侧**（用户截图"积分渲染有问题"）。`\int` = `\intop\nolimits`
   （tex.web：op_noad subtype 0=normal/displaylimits、1=limits、2=nolimits；make_op 只在
   subtype=1，或 subtype=0 且 display 样式时堆叠），而 NTex 的 make_op 只看"是否 display"
   → `\nolimits` 被忽略。修：core 新增 `Sink::math_limit_switch`（limit_switch 原语）→
   layout 记入 `MathChar.limits` → make_op 分派，nolimits 走 tex.web 的 make_scripts
   （副标在算符右侧，含斜体修正 delta 的水平偏移）。验收：`intg.tex` DVI 上下标 x 偏移与
   GT 逐点一致（sup +655361、sub +364090 sp）；回归锁
   `ntex-layout::typeset::tests_math::op_limit_switch_controls_script_placement`
   （用 `\mathchardef` 原语构造，不依赖 plain 预载；去 limits 判定必红）。2026-09-26
   续批补齐 [docs/archive/breadth-2026-09-23.md](docs/archive/breadth-2026-09-23.md) #25/#26：
   display style 分支加回归锁（`\sum` displaylimits 堆叠、`\intop\nolimits` 仍右侧脚本位），
   `make_op` 大算符盒宽纳入 italic correction，裸 `\displaystyle\int` 约 10pt、有下标
   nolimits 时扣回约 5.55557pt。
4. **Tauri PDF 与预览字体同源**（2026-09-25）：预览走 LM OTF，PDF 另抓只覆盖 plain
   47 件的 CM PFB；LaTeX 新字号/TS1 请求 404 后仍导出裸 `/BaseFont`，查看器替代导致
   样式变化、无替代字形时直接丢字。修：`set_glyph_font` 同时向 PDF 登记 OTF + 预览
   同源 slot→Unicode 表，`ntex-pdf` 给 TFM 8-bit 字体新增 slot→CID 的 Type0/CFF 写出，
   前端对已注册 OTF 不再 fetch PFB。实链验收：wasm 导出 `cmr10/cmmi10/cmr7` 三族均
   `CID Type 0C / embedded=yes`，Poppler 144dpi 渲染正文、数学、上标全部可见；回归锁
   `write_pdf_reuses_preview_otf_for_tfm_8bit_font` + `registers_8bit_slot_map_with_font_bytes`。

**fmt 快照重建刀**（2026-09-20）：真实论文（arXiv 1706.03762 standalone）`a\_b` 死循环根因 =
**陈旧 fmt 快照**——`assets/fmt/latex.fmt` 建于 09-19 00:33，早于 `883b9b3` active 槽隔离；旧槽
模型下 latex.ltx L15916 `\gdef_{\_}` 把 active `_` 定义写进同名单 cs `\_` 槽，robust 壳被覆盖成
自引用体（`\meaning\_` = `macro:->\_`，3700 万步不收敛）。引擎侧 `exec_def` 的 `active_slot`
臂已正确（plain 路径探针实证），重生成 fmt 即愈：最小复现文本/数学模式出 DVI，
`\copyright`/`\sqrt`/`\textunderscore` 无回归；paper 推进到 l.342 `tabular`（`\if 缺 \fi`，
下一堵墙，halign 域）。重建曾被宿主依赖卡住：`\InputIfFileExists{hyphen.cfg}` 命中宿主 TinyTeX
babel 配置（引用宿主缺失的 dehypht-x-2024-02-28.tex）→ 断字配置已钉进发行树（`hyphen.cfg`
垫片转投官方回退 `hyphen.ltx` + Knuth `hyphen.tex` 入库），默认 `--generate-fmt` 从此确定性。
**流程教训：引擎语义提交后必须重生成发行 fmt**（README「引擎语义变更后重生成发行 fmt」本次漏执行）。
新露头残差（登记未修）：auxiii `\ifx\reserved@a\reserved@b` 判 NE（pdfTeX GT 判 EQ），robust
壳缺 `\x@protect ⟨cs⟩` 前缀（嫌疑 286eddc \meaning 语义变更）——\write 文本面偏差，非阻断。

**新墙（只登记未修）**：`\ifdim` 的 NFSS size range 解析 ——
`Missing number <to be read again> \@M`（裸 `\show\@M` = `\mathchar"2710`，`\number\@M` = 10000）。

**expl3 官方套件口径**（l3kernel `.lvt` × 187）：载入终点 **l.36005 = 89.4% 行 / 90.0% 字节**，
载入期真错 573 → **1**（不阻断）；墙 = `\__codepoint_finalize_blocks_aux:n` 的 `\__int_step:Nw` 块循环。
**✅ 2026-10-04 墙拆除（四刀连环 e080686）**：①`\ifeof` EOF 尾行判定（8c75995）②else 分支
尾递归输入栈帧消解（025784d，34931 行读循环）③scan_int EOF 探测误报 fatal——
`try_scan_backquote`/`peek_csid` 的 fetch(None) 改交 Missing number 恢复（beffd0f）。
发行 fmt **v23 已生成入库**（assets/fmt/latex.fmt，9082372B），`--generate-fmt` 全链复活。
expl3 载入终点已越过 l.36005（exgeneric 过、backend def 链通）。
**✅ 2026-10-09 载入闭包补件 + dumped=true（76d11bb）**：fixtures 缺件链补齐
（5 enc.def + 41 base/*.fd + hyphen/zerohyph + utf8 系，51 件）——latex_probe
`pass1 OK, dumped=true`，载入终点 **l.38446**（l3text-map 段，89.4%→95%+）。
SurveyVfs read() mem 优先（写后读一致）。廿七刀证伪 chardef 假说但落 3 把
回归锁（fd50153）。残 1 错 Missing number @38446（01F0 mapping，带病可恢复；
纯 expl3 场景不现，依赖 latex.ltx 前置语境，另案）。
剩余 10.6% 行 = codepoint 收尾 / l3text 五段 / l3legacy+l3deprecation / 文件尾 / exgeneric 尾。

### TRIP 残差归因（2026-10-21）

刀 AJ R17（起点 `db10d95`）以新建 release 二进制、20s watchdog 复核：格式构造
1 页/177B（工作目录含 `trip.tfm`）；加载 R8 快照且不放 `trip.tfm` 时，tripos
12 页/614B/0 错，全本 9 页/1169B/13 条 Missing number；GT 为 16 页/6 条。
按**事件而非净数**对齐：4 条同位，NTex 独有 9 条，GT 独有 2 条，故净多 7 条。
L315 的 J 仍为首个可见前序分叉：GT 是普通字母，NTex 是未定义 active J，处于
L294–298 故意错配的嵌套显示数学之后；不据此推断一般 catcode 组恢复失效。

| 源行／事件 | NTex 与 GT 的差异及根因归属 | 裁决 |
|---|---|---|
| 318 | NTex `\penalty\lastkern` 多报 1 次；GT 正常扫描。L315 的 J 和 `\lastskip` 已先分叉；独立 `\vbox{\kern1pt\penalty\lastkern}` 双引擎均零错，属畸形盒子链后续状态。 | 【TRIP 特有搁置】 |
| 336（第 1、2 次） | NTex 在 `\expandafter\xx\span` 展开的 `####\cr` / `\tabskip` 对齐恢复中多报 2 次；GT 不报。该宏故意生成非法对齐模板。 | 【TRIP 特有搁置】 |
| 390 | NTex 对 `\ifdim72p\iftrue t1i\fi n\fi\fi` 多报 1 次；GT 只报 Missing `=` 和 Extra `\fi`，畸形尺寸扫描与条件交错。 | 【TRIP 特有搁置】 |
| 410 | NTex 对合法 `\advance\xspaceskip by-\xspaceskip` 多报 1 次；GT 正常。`param_kind_of` 漏 `XSpaceSkip`，导致胶水扫描无法读取该内部量；LaTeX `nfssfont.tex` 有同类 `\advance\xspaceskip`。R17 接入通用参数表和 `\the` 回读，已清。 | 【同源必修】✅ |
| 411 | NTex 对合法 `\spacefactor2000` 多报 1 次；GT 正常。是 L410 扫描错位的连带报错；R17 随前项消失，独立探针 SF=2000。 | 【同源必修】✅ |
| 428 | NTex 对 ``\catcode`q=7 \catcode`\qqM=0`` 多报 1 次；GT 不报。q 改为上标类后故意触发 `^^`/反引号读时序。 | 【TRIP 特有搁置】 |
| 429（第 1、2 次） | NTex 在 ``\catcode`\qq1qM=13 \defqqM`` 多报 2 次；GT 只报宏定界失败及非法 `#`，由上一行的特殊 catcode 流级联。 | 【TRIP 特有搁置】 |
| 106（GT 独有） | GT 在 `\write10{\uppercase{\number{\outputpenalty}}}` 延迟展开时对故意非法的 `\number{` 报 1 次；NTex 不报。该错误为 TRIP 生成文件的畸形输入，`\write` 扩展语义的通用欠账另按 §5 追踪。 | 【GT 特有销账】 |
| tripos 源行 2（GT 独有） | GT 读生成的 `\uppercase{0{\outputpenalty}}` 时多报 1 次；NTex 未走到同一错误位，属于 TRIP 自写文件/再次输入的畸形链。 | 【GT 特有销账】 |

四条同位为 trip.tex 253、257、298、419。R17 后 Missing number **11 vs 6**
（NTex = 4 同位 + 7 独有；GT = 4 同位 + 2 独有），全本仍 9 页/1169B，tripos 仍 12 页/614B/0 错；
core 567 + layout 320 全绿、宏包 13/13、small2e/sample2e 均 0 错。
**TRIP 专项关闭**：真实 LaTeX 同源项已修；残余 16 页逐字对齐及 tripos 每页内容差异
降级为长期观测项，不作为返回主线的门禁。详见
[R17 战报](docs/archive/blade-aj-r17-report-2026-10-21.md)。

**✅ 2026-10-28 收敛诊断刀（队列①收尾，零代码改动）**：当前 HEAD `49bba04` 复测
—— trip.tex 全本（**正确姿势 = `--no-plain --dump` 两步**；plain 预载进快照会
产出「9 错无页面」假形态）137 错/9 页/2492B vs GT 8 错/16 页/2920B；剩余 11 条
Missing number 与 R17 归因表逐条吻合，全部为 TRIP 折磨构造（`\setbox=` 缺号/
`\mathchardef A`/`\span` 模板/`^^M` catcode 游戏），**与真实文档不同源四重实证**
（small2e/sample2e 双 0 错、宏包 13/13、资产审计 27 PASS+3 GATE/0 ERROR、
官方三文档 R21 后 2/0/0 错）；tripos 12 页/750B/0 错与基线逐字节一致。
**裁决：TRIP 专项维持关闭**，够用阈值（tripos 12/12 + 无挂死）复核成立；
重开入口（若日后需要）= L315 `J` active 分叉 + ini 段 7 条报错路径补齐，
均不满足「真实文档同时改善」门槛。详见
[诊断战报](docs/archive/trip-convergence-diagnosis-2026-10-28.md)。

### 0.2 各线状态

| 线 | 状态 |
|---|---|
| 主线：LaTeX/expl3 兼容 | ✅ 主墙已越（2026-10-02 口径刷新）；`\documentclass` 最小闭环已通；余长尾见 §0.1/§5 |
| 输出例程战 | ✅ 刀 1–5 全落（`\outputpenalty`/box255/insert 分配/`\newinsert`/页号链） |
| 格式预载（G 线） | ✅ G0–G3；剩 G4/G5 |
| M5 增量计算 | 🟡 阶段一~五完成 + 阶段六刀 1–30（最新：第三十刀 `BoxNode.children` 共享化 `Rc<Vec<Node>>` + `materialize_leaders` 无引导符快路（改正文增量 12.3–13.2ms → **6.60ms / 28.7x**，contrib clone 2.43→0.175ms、layout rollback 0.974→0.113ms、rollback restore 0.79→0.09ms）；第二十九刀 Synced/DepsCleared 边界统一原地刷新（DepsCleared 完整捕获清零）；第二十八刀同步态边界刷新免整份捕获 + 回滚点借用（改正文增量 ~5.6%）；第二十七刀参数槽级归因首片（白名单 escapechar/pdfrandomseed，33 段文档编辑走 `reused=31/executed=2`）；第二十五刀寄存器槽级归因 + insert 镜像按类归因（33 段文档编辑走 `reused=31/executed=2`）；第二十四刀复用判定闭包标志预计算 + 共享句柄采纳（改正文 4.97→4.40ms、LaTeX 增量 38.1→30.4ms）；第二十三刀 `\input`/`\include` VFS 读指纹复用 + 文件内容依赖合并 + fuzz 形状 G；第二十二刀恢复 `\parshape` 文档段复用，补齐对齐行贡献录制；第二十一刀 insert 寄存器快照 / 注入播种 / 已用类时序闸；第二十刀复用注入参数播种 + 「材料之后改页构建参数」时序闸（`\vsize`/`\topskip`/`\maxdepth`/`\holdinginserts`）+ fuzz 形状 F 延迟 `\write` + 混合首段恢复；第十九刀 fuzz 扩 B/C/D/E 四形状 + 修 `\immediate\write` 回滚重复行 / `\parshape` 旧行宽复用两处接缝；第十八刀段内 shipout 可见状态闸 + 增量编辑 fuzz 常驻 CI；第十七刀 marks 族读取按入口指纹复用，42 段探针 0.85x→1.92x；第十六刀尾部读取指纹闸；LaTeX 编辑 8x 级（release 8.1–8.7x；dev 11–12x）；见 §2 M5 阶段六注） |
| M9 中文 | 🟡 刀 1–6 全落（`\char` 扩位 + `\utfinputmode` + 宿主端端到端 + CJK 断点/断字/标点挤压 + 中文粗斜体）；遗留见 §5 P1 |
| 宏包生态 | 🟡 `ntex-pkg` 解析/契约/取料①② + `--auto-pkg` 引擎接线；13 包 CI 回归 **13/13**（基线 [docs/pkg-regression-baseline.md](docs/pkg-regression-baseline.md)） |
| M2 字节码 | 🟡 双轨等价全绿；吞吐 **1.01x**，≥2x 结构性不可达 → 转 M7 `.fmt` v2 |
| 渲染/预览端 | ✅ PDF 后端 + 软光栅/vello + studio + wasm/tauri 工作台可用；真字形与缩放等遗留见 §2 M8 |
| 技术债 | 见 §5；明细 [docs/KNOWN-SIMPLIFICATIONS.md](docs/KNOWN-SIMPLIFICATIONS.md)（待做 33 处 / 已修 ✅ 29 处 / 部分 ⚠️ 8 处，按行计，最近维护 2026-10-11） |

### 0.3 KPI 与口径登记

- **corpus 探针**：⚠ **两处口径冲突，已登记待对齐** ——
  本节此前记 **5/8 PASS + 3 EMPTY**（2026-09-17）；2026-09-19 在 `b08d77d` 后实测为
  **2/8 PASS + 0 EMPTY**（PASS = `math/basic-expressions`、`math/symbols-matrix`；
  plain 三例从 EMPTY 转 FAIL：仍缺 `\shipout` 类债；`small2e` 90s 超时）。
  待补一次对照说明；在那之前**以 09-19 实测为准**。
- **corpus 的 LaTeX PASS 是降级渲染**（`\documentclass` 等全 Undefined，只排出裸文字），
  真 LaTeX 结构/字体/版式未通 —— 不要把它读成 LaTeX 可用。
- **TRIP / ETRIP**：逐字节全绿已按 2026-09-03 决策解绑；2026-10-21 R17
  归因后 TRIP 专项关闭，16 页逐字对齐转长期观测（见上节）。ETRIP 仍按自身计划推进。
- **EVIDENCE 口径**：任何数字入库须带 commit / 命令 / 样本规模；仪器失真史见
  [docs/tooling-trust.md](docs/tooling-trust.md)（开工定位前先读）。

### 0.4 下一步（按执行序，2026-10-11 口径刷新）

> ⚠ **2026-12-17 已重排**：当前唯一执行序见 **§0.5 执行计划：迈向专业排版工具**；本节仅保留历史口径。

> 主墙 88.4% 已越、`\documentclass` 最小闭环已通（见 §0.1），本节旧序作废重排：

1. **`\read` 未开流恢复臂** ~~（testpage 卡死点）~~ ✅ 已修（b497294，第十八刀）；
   testpage 销账：GT nonstop 下同 fatal（交互式版面询问文档）。
2. ~~**sample2e `Missing number, treated as zero` ×2**~~ ✅ 已清（fae2350，第十九刀）——
   根因非 NFSS：`scan_dimen_body` 缺 `\thinmuskip` 系内部量臂 + `+`/小数正号前瞻臂
   （LaTeX `\,` = `\tmspace+\thinmuskip{...}`/`\kern+.16667em` 级联）。余 NFSS 长尾
   （`\ifdim` size range / `try@simples`）未动，撞上即做。
3. ~~**transformer-standalone 40 错清账**~~ ✅ 销账（2026-10-02 GT 裁决）：40 错全部为
   「原文档对 GT 也不合法」构造——①23× Undefined（`\multirow`/`\specialrule`/
   `\cmidrule` 等，standalone 简化件没 `\usepackage{booktabs,multirow}`，GT 同报）；
   ②15× Missing number/Illegal unit（`\newlength` 声明的 **skip 寄存器**裸用于数学
   维度/上标语境，GT 同构复现 3 错同型；真 TeX 语义即如此）；③2× Limit controls
   （`\_` 非算符，GT 同病）。**引擎错误构成已与 GT 对齐，无引擎刀**；hyperref 评估
   转宏包生态闭包时做。
   **2026-10-03 复核**：booktabs/multirow 入 assets 后重跑仍 40 错——与预期一致
   （样张源头缺 `\usepackage{booktabs,multirow}`，非引擎缺口；样张补包名属改原文，
   不做）。
4. **宏包生态闭包**（最大体量项）：geometry/amsmath/hyperref/biblatex/tikz/ctex
   CI 回归集 + ntex-pkg 引擎接线（缺包即报 + 一条命令补）。
   **✅ 引擎接线（3f09883，2026-10-09 卅一刀）**：`--auto-pkg` 预处理路线——
   typeset 前 quick-scan 包名单，VFS miss 项走 ntex-pkg resolve→SourceChain
   （本地 TL 树→tlnet）取料注入；miss 报错含包名+反查指引。实测 enumitem
   零手工备料自动载入 0 错出 DVI。auto_pkg_cli 集成测试 2 passed。
   **刀 1（b81b587，2026-10-03 第二十一刀）**：booktabs ✅（本体零债）+ multirow ✅
   （`scan_glue` 补 countdef'd cs int_val 落穿臂——`\advance\myskip \mycnt\mydim`
   count 系数×dimen 内部量乘积；tex.web L9094 scan_glue S 分支，无硬报错路径）。
   三线表最小样张 0 错出 DVI。assets 备料已入（booktabs.sty/multirow.sty，9e2e90a）。
   **刀 2（b735923，2026-10-03 第二十二刀）**：`\cmidrule`/`\specialrule` 墙拆除 ✅——
   `\noalign{\ifnum0=`}\fi` 陷阱此前把 halign 组干净关掉（Extra \endgroup +
   ended by）。修：`close_group_and_resume_align`（tex.web L21663 handle_right_brace
   no_align_group 臂）——裁决键=分派时组级，token 级平衡计数不可靠（msg 机器扫描层
   消费组定界符）。b26 cmidrule 真宏 13 错→0 错。三线表全构造（top/mid/bottom/
   **刀 3（bd533ad，2026-10-03 第二十三刀，Codex）**：hyperref 8 个 PDF 原语注册 ✅——
   `\pdfminorversion`（misc int）/`\pdflinkmargin`（dimen 参数）可赋可读；
   `\pdfinfo`/`\pdfcatalog`/`\pdfcolorstack`/`\pdfdest`/`\pdfstartlink`/`\pdfendlink`
   吞参数发 `PDF-PRIMITIVE-STUB` specials。fmt VERSION 22→23（misc 扩容）。
   h1 探针 19→6 错（Undefined 16→7），HYPER-OK 出 DVI。KNOWN-SIMPLIFICATIONS 已登记。
   **遗留债（定性修正 2026-10-03 深夜）**：fmt 生成停 v22 **非回归**——v22（09-27
   生成）时 latex.ltx 载入墙在 88.4%（早于 l.36005），\dump 前根本没走到 codepoint
   段；ctex 战役把载入推过 l.36005 后才暴露 **expl3 官方套件 89.4% 墙**（§0.1 已
   登记的 \__codepoint_finalize_blocks_aux:n \__int_step:Nw 块循环）= fmt 生成与
   latex_probe 同一堵墙。修复路径 = 既有战役目标（expl3 codepoint 装载段），
   非 fmt 链语义破坏。**影响不变**：fmt 停 v22 期间，新原语作业走无 fmt 慢路径；
   h1 残 6 错 = v22 回落 plain 后的结构宏 Undefined（非本刀域）。
   **✅ CI 回归集落地（刀D，2026-10-10）**：`scripts/pkg-regression.py` + `fixtures/pkg-regression/`
   13 包矩阵 + 基线文档入库；**刀E/F/G 三连修复后 12/13 PASS**（xcolor/graphicx/geometry
   全部转绿，仅剩 microtype——pdfTeX protrusion 原语缺口 rpcode/lpcode/pdfmatch/
   pdffontexpand，FAIL(1128) 但整篇跑通出 DVI，文本层 80.4%）。刀G（0c38ca4）：
   `\ifdim` 谓词扫描缺宏展开臂（trig `\TG@@sin` 递归收敛全炸的根因）；刀E
   （dc89ccb+4a988dc）：scan_dimen 数字循环缺展开臂 + 数量×内部量截断 +
   format_dimen 舍入 + preamble `\rshift` 泄残流误报；刀F（23c7a2d）：`^^` 置换
   产物缺 reswitch 重分派（microtype `^^Q`/`^^X` 引擎条件编译失效 → 自引用定义
   → edef 栈超限）。
   **刀H（2026-10-11）：microtype 尾刀——pdfTeX protrusion 原语族注册 ✅**：
   `\rpcode`/`\lpcode`（凸出量读写，赋值恒全局、**不可展开**——GT p2 edef 保字面
   实锤；`ProtrusionCodes` 内存表，不入 fmt，KNOWN-SIMPLIFICATIONS 登记）+
   `\pdfmatch`（可展开，1=匹配/0=不匹配/−1=坏 pattern 布尔语义；POSIX 子集回溯
   引擎，KNOWN-SIMPLIFICATIONS 登记）+ `\pdffontexpand`（吞参 no-op）。
   级联修复两处：`scan_font_ident` 补宏展开臂（tex.web §586 get_x_token，
   microtype `\MT@font` macro 形身份）+ `scan_number_inner` 补 `\fontcharwd` 等
   整数语境臂（sp 值按整数读）。mt2.tex **1128→2 错**（残留
   `\MT@protrudechars`/`\MT@adjustspacing` = `\let\pdfprotrudechars`/
   `\pdfadjustspacing` 整数参数未注册，照实记录 /tmp/bladeH-report.md），DVI 保持，
   文本层 80.4%→95.7%。fmt 已重生成（FORMAT_VERSION 保持 23，新变体尾部追加）。
   刀E/F/G 探针 e2t/g4t/g8t 复跑 DVI 逐字节一致。ntex-core 528 绿（基线 514+14 新）。
   **13 包矩阵**（ntex --auto-pkg vs pdfTeX GT）三次快照：刀D 首跑 **9/13**（非 PASS=
   geometry 1 错、xcolor 10 错、graphicx 40 错，均出 DVI；microtype 719 错无 DVI）
   → 刀E/F/G 后 **12/13** → 刀I **13/13 全绿**。caption 缺包负例验
   「缺包即报+反查指引」契约 ✅。
   **✅ 刀I 收官（6515add + bcb3884，2026-10-11）：全矩阵 13/13 PASS** ——
   microtype `\MT@protrudechars`/`\MT@adjustspacing` 经 `\let` 别名落到新注册的
   `\pdfprotrudechars`/`\pdfadjustspacing` 整数参数（凸出量 `\rpcode`/`\lpcode` + `\pdfmatch`
   已在刀H 注册）→ microtype 0 错 / 文本层 96.7%；基线报告
   `docs/pkg-regression-baseline.md`（HEAD 6515add，重跑逐字节幂等）。
5. 并行线：M1-13 错误恢复通用机制收口（刀A/C 已落，余 `errorstopmode` 停等 /
   half_error_line 口径，见 §5 P0）、M5 阶段六、M7 `.fmt` v2
   （发行 fmt 载入仍分钟级，产品化前必修）。

---

### 0.5 执行计划（2026-12-17 战略重排 v2 · 唯一执行序）：替代主流 TeX 引擎

**战略定位**：不再以「补齐 TeX 规格」为终点，而是做成 **XeLaTeX / LuaLaTeX / ctex 的替代品**——同一份文档不改源码就能排、更快、零安装、错了不糊。

**替代的三根楔子（按用户切换成本排序）**
1. **兼容**：今天用 `xelatex` + ctex/xeCJK/fontspec + amsmath/geometry/graphicx/hyperref/booktabs 排的文档，NTex 不改源码 0 错出等价结果（主战场 = 中文论文/报告/简历 + 常见英文模板）
2. **快**：冷启动 <200ms（发行 fmt）、300 页 ctex 文档冷编 <5s（fmt v2 + 并行）、改 1 字 <50ms（预览三端接增量）
3. **省事**：零 TeX Live 安装（自动取包 + 校验）、任意错误不中断且定位到源码行、SyncTeX/编辑器/AI 工具直接可用

**完成定义（DoD，全部满足才算「项目完结」）**
- D1 **兼容矩阵**：语料库（中文 ctex 模板 20+、英文常用模板 10+）**0 错率 ≥95%**；输出对拍 XeLaTeX 视觉一致（像素级）
- D2 错误恢复：任意语法错误 nonstop 不中断 + 源码行定位（fuzz 锁死）
- D3 速度：冷启动 <200ms、300 页 ctex 冷编 <5s、改 1 字 <50ms
- D4 零安装：干净机器单二进制 + 缺包一条命令补齐出 PDF
- D5 CI 硬门禁全绿（check + real-engine + 宏包/语料回归 + fuzz）——已达成，保持

**排序原则**：① 兼容 > 速度 > 省事（用户不换过来的第一名原因是"排不对"）；② 一切以「真实文档语料 0 错率」为唯一进度尺；③ 速度楔子只做用户可感知的三项（冷启动/冷编/编辑延迟）；④ 内部比值与冷门规格原语不再设门禁。

#### 阶段 A（P0）兼容性冲刺 —— 替代的前提：主流文档「不改就能排」
- A1 **中文主战场（对 ctex 的替代）**：ctexart/ctexrep 全链；xeCJK 子集（fontset/family 切换、`\zihao`、标点挤压、禁则、行距）；fontspec（OpenType 字体选择/特性/字号）；Fandol / Noto / Source Han 字体链路；ctexart mark 页眉泄漏 WIP 收口
- A2 **英文/通用宏包矩阵**（按真实文档使用频次）：amsmath+amssymb → geometry → graphicx → hyperref → booktabs/multirow/xcolor → 其余按语料命中推进；biblatex/tikz 排最后并明示支持等级
- A3 **错误恢复收口**：`\read` 未开流、`errorstopmode` 停等、`\write` 展开层静默丢弃、`half_error_line`；契约 = nonstop 不中断 + 行号定位
- A4 **语料回归基建**：建 `fixtures/corpus/` 真实文档库（中文论文/报告/简历 + 英文模板），每篇断言「0 错 + 对拍 XeLaTeX 像素级一致」；宏包回归 13 → 30+
  - **A4 门禁补强（待真跑验收）**：已有 13 篇 `fixtures/compat/` 的历史视觉基线与
    新建 `fixtures/compat-probes/` 的跨页语义探针分开计数；后者要求 longtable
    每个数据行恰好一次且跨页真实重复表头、长脚注首尾跨页、PDF GoTo
    命中源文字及真实目标页/坐标。不得把低像素差或宏包加载成功当作语义通过。
    `scripts/compat-scoreboard.py` 先构建本提交 CLI、两引擎目录隔离、验证双方
    进程返回码/错误/非空产物及逐页尺寸；定向运行不覆盖完整基线。
    `compatibility.yml` 独立真引擎门禁保存 PDF、日志和 JSON；系统 TeX Live
    与历史 TinyTeX 基线环境不同，须实测后再登记通过率。探针任何失败均如实报红，
    禁止降低既有像素差阈值或虚报兼容率。支持 `--profile release`，为后续同机
    冷编基准留接口；尚未完成三项性能目标。
- A5 长脚注 split/holdover、`\halign` 精化、数学矩阵（语料撞上即做）
- 验收：D1 + D2

#### 阶段 B（P0）速度楔子 —— 把「比 XeLaTeX 快一个量级」做成可测事实
- B1 `.fmt` v2：mmap 零拷贝 + 三层 fmt + 部分求值 + 项目级 fmt；顺带补快照缺口（凸出表、断字表入 fmt）
- B2 冷启动对标：`latex.ltx` 加载 <200ms、ctex 300 页冷编 <5s；bench 仪表盘对照 xelatex/lualatex（同机同文档）
- B3 并行（M6）：`Send` 化 + rayon，8 核 ≥3x（为 300 页冷编目标服务，提前到本阶段）
- 验收：D3（冷编部分）

#### 阶段 C（P1）改字无感 —— 增量变成产品体验（差异化）
- C1 三端预览接 `IncrementalTypesetter`（wasm / studio / tauri），撤 250ms 全量防抖
- C2 参数归因续做 + 增量断页/shipout（目标大文档编辑 <50ms；100x 比值只作观测）
- C3 SyncTeX 源码映射
- 验收：D3（编辑部分）

#### 阶段 D（P1）零安装与交付 —— 切换成本的最后一公里
- D1 取料 ③ CTAN / ④ 离线归档 + GPG detached 验签；`--auto-pkg` 全链
- D2 单二进制分发（CLI `ntex` 对齐 xelatex 常用参数）+ 字体资产自动备料
- D3 MCP/AI 工具链（差异化卖点：AI 文档生成直接调引擎）
- 验收：D4

#### 阶段 E（P2）工程护栏
- panic 审计、bench 对标进 CI（nightly）、L2 逐字节兼容、vello web 后端、文档与发布

**冻结 / 降级（不再占主线）**：M2 字节码吞吐（1.01x→2x）；TRIP/ETRIP 逐字节洁癖（只作回归护栏）；100x 内部比值；语料撞不上的冷门 TeX 原语。

**节奏**：A（兼容冲刺，决定「有没有人用」）与 B（fmt v2 + 并行，决定「为什么用 NTex 而不是 XeLaTeX」）并行推进；**A1 中文主战场优先于一切**，A 收口后 C → D → E。

---

## 1. 里程碑总览

| # | 里程碑 | 核心交付 | 状态 | 验收标准（Exit Criteria） |
|---|---|---|---|---|
| M0 | 地基 | workspace / CI / 基准框架 / TRIP 框架 | ✅ 完成 | 基准脚本与测试框架跑通 |
| M1 | 解释器内核 | Token + 16 catcode + 宏展开 + 核心原语 | 🟡 核心完成；TRIP endgame 已打通（刀J~N），semantic diff 未归零 | **TRIP 通过** |
| M2 | 字节码编译 | 字节码 IR + 编译器 + 执行器 | 🟡 双轨全绿；吞吐未达标 | TRIP 仍绿；吞吐 ≥ 解释器 2x（实测 **1.01x 未达，结构性**） |
| M3 | 排版核心 | 节点/盒子/胶水/Knuth-Plass/TFM/断页/DVI | ✅ 核心完成 | DVI 与真实 TeX 逐字节一致 |
| M4 | 数学 + e-TeX | 数学模式 / e-TeX 原语 / 断字 / 错误模型 | ✅ 功能完成；ETRIP 收尾中 | **ETRIP 通过**（逐字节口径已降级，见 §2 M4） |
| M5 | 增量计算 | 求值图 / 依赖追踪 / 副作用隔离 / VFS | 🟡 阶段一~五 | 改 1 处仅重算受影响段落（目标 100x；实测 4.3x/1.1x） |
| M6 | 并行 | 段落级并行展开 / 布局 / 整形 | 🟡 投机原语 + 窗口调度器落地（M6-1/2）；`\output` 例程边界已收口（LaTeX 投机面打开）；真并行待 `Send` 化 | 8 核加速比 ≥ 3x（300 页基准）；plain 实测采纳率 ≈50%，LaTeX 投机面已打开（逐位一致测试锁定） |
| M7 | `.fmt` v2 | 三层 fmt + 部分求值 + 项目级 fmt | ⬜ 未开始（v1 已可用） | `latex.ltx` 加载 <200ms；ctex 300 页冷编 <10s |
| M8 | 渲染 / 输出 | PDF 后端 + GPU 渲染 + WASM 预览 | 🟢 主体可用 | 简单文档 L2 逐字节一致；WASM 增量预览流畅 |
| M9 | 生态冲刺 | ctex/xeCJK/OpenType/CJK 捷径 | 🟡 中文刀 1–6 落地；宏包管理解析/契约层落地（`ntex-pkg`）+ `--auto-pkg` 接线；13 包 CI 回归 **13/13** | 目标宏包 CI 回归全绿 |

**依赖链**：M0 → M1 → M2 → M3 → M4 → M5 → M6 → M7 → M8 → M9
（M5 依赖 M2/M3；M7 依赖 M2/M5；M6 可与 M5 部分并行）。
**北极星对照**：M5/M7/M8/M9 + LaTeX 兼容战役共同收口四项用户指标（见 §3）。

---

## 2. 里程碑明细

> 只记"当前状态 + 剩余项"；已闭环的实施细节在 `docs/archive/plan-full-2026-09-19.md`。

### M0 地基 ✅

- workspace / CI（`.github/workflows/ci.yml`：门禁 job + 观测 job）/ 差分工具 / 基准框架
  全部就绪。
- **RFC 状态**：RFC-1（Token 表示）、RFC-3（副作用模型）、RFC-4（字节码）**已定稿**；
  RFC-5（并行）在册；**RFC-2（不可变状态模型）未单独成文**——其内容已由 M5 实际落地
  （可回滚检查点 + 盒子寄存器写时复制），独立文档仍待补。
- **基准集**：已建"每千 token 展开吞吐"；未建——`latex.ltx` 加载耗时（M7 前无意义）、
  300 页中文冷编（M7 前）、增量"改 1 字重算耗时"（M5 前）。
- **剩余**：RFC-2 成文（低优先）。

### M1 解释器内核 🟡

核心（M1-1~7、M1-9~12、M1-15）已实现。逐项现状：

| 项 | 状态 |
|---|---|
| M1-1 Token 骨架 / M1-2 InternTable / M1-3 eqtb 槽 | ✅ |
| M1-4 输入与 catcode 固化 / M1-6 展开主循环 / M1-7 扫描顺序原语 | ✅ |
| M1-5 宏定义（`\def`/`\edef`/`\gdef`） | ✅（`\newcommand` 引擎侧未内建，LaTeX 宏层自备） |
| M1-8 参数匹配 | ✅ 无分隔 + 分隔均实现；`\long` 前缀已注册接线 |
| M1-9 条件原语 / M1-10 寄存器 / M1-11 组作用域 | ✅（M1-11 朴素快照回滚未改 eqtb 版本指针，O(1) 优化未做） |
| M1-12 模式状态机 | ✅ 由 `ntex-layout::typeset` 承接 |
| M1-13 错误模型 | 🟡 交互模式 + 上下文行 `l.N` 已做；**错误恢复通用机制（`back_input`/`\errhelp`）待补** ← P0 |
| M1-14 TRIP 冲刺 | ✅ 专项关闭：tripos 12/12 页零错、全本无挂死；16 页逐字对齐降为长期观测（R17 残差表见 §0） |
| M1-15 性能基线 | ✅ |

> 历史标注澄清：`\long`（M1-8）/`\chardef`（M1-3）/`\box`、`\muskip`（M1-10）
> 代码**均已实现并注册**，旧"待补/未实现"标注是文档滞后，勿再按旧标注排期。

### M2 字节码编译 🟡

- 已落地：定长 u64 IR（`Emit{token}` / `EmitArg{n}` / `End`）、定义期编译器、执行器、
  双轨等价框架（**100 用例等价全绿**）、原语 dispatch 表、字节码成为默认路径
  （`Expander::new()`，解释器退为调试工具）。
- **可选优化项已撤销**：常量条件折叠（A6 —— TeX 的 `\if*` 是展开期求值，`\let\iftrue\iffalse`
  会使折叠产物与运行期语义不符）。
- **未做**：M2-5 arena（token/指令 bump 分配）、`\expandafter`/`\futurelet` 专用指令、
  编译失败路径。
- **吞吐结论（2026-09-03，release，`ntex-bench expand-dual`）**：比值 **1.01x**，
  未达 2x 且属**结构性**——RFC-4 零解包 IR 与解释器 `TokenArray` 完全同构
  （均为 8B/token），执行器本体 <10%，Amdahl 上限远低于 2x。全管线
  `expand-throughput` 469ms / 42.6 万调用/s。**≥2x 需改 IR 设计或降共享成本 → 转 M7。**

### M3 排版核心 ✅

- 节点 / 盒子（`\hbox`/`\vbox`/`\vtop`）/ 胶水与 badness / Knuth-Plass 折行 /
  TFM 解析与字体表 / lig+kern + `\sfcode` / 断页 DP / `\output` 例程 + box255 /
  `\shipout` → DVI —— **全部完成**；`dvipdfmx` 实机验收，DVI 与真实 TeX 逐字节一致
  （残余差异仅排版器未实现字体 kern 表）。
- **RFC-3 VFS + 副作用模型**落地：10 个读写原语走 `ntex-io` VFS，`\write` 延迟到 shipout
  边界提交，`\write18` 拒绝。
- **`.fmt` v1** 内存快照（`ntex-format`：确定性编码 + roundtrip 测试）；mmap 零拷贝留 M7。

> `badness` 重复实现已合并；折行 active 集淘汰 + `\tolerance` 默认值 200 为评审 A1 修复项。

### M4 数学 + e-TeX ✅（功能）/ 🟡（收尾）

- **功能全落**：数学模式状态机（`$`/`$$`、8 类原子、spacing 表、上下标、字阶）、
  分式/根式/定界符、样式原语、fontdimen 数学参数 + 数学字体族、显示数学细化、
  Liang 断字 + `\patterns`、数学错误模型、e-TeX 核心与扩展
  （`\protected`/`\ifdefined`/`\ifcsname`/`\unless`/`\numexpr`/`\detokenize`/`\unexpanded`/
  `\dimexpr`/`\glueexpr`/`\ifprimitive`/`\scantokens`/`\eTeXversion`）。
- **ETRIP 原语**：A 组 **42/42 ✅**、B 组 **36/36 ✅**、C 组**全部已接线 ✅**
  （原语级明细见 [docs/archive/ETRIP-primitives.md](docs/archive/ETRIP-primitives.md)）。
- **收尾口径（2026-09-03 决策，仍有效）**：`etrip.log` 从"逐字节比对"降级为
  **semantic diff 归零 + 错误块抽查**（当前 **−3051/+2352**）；`\showbox`/`\showlists`
  诊断格式逐字节对齐、read-again 与 `l.N` 间的 `...` 省略行、两行光标、79 列断行等
  格式差**不再死磕**，留 M8 L2。
- **剩余 P0**：错误恢复通用机制（与 M1-13 同一项，见 §5）。

### M5 增量计算 🟡（阶段一~五）

铁律：**增量结果与全量重跑逐位一致**，全程由测试锁死。

| 阶段 | 内容 | 提交 |
|---|---|---|
| 一 | 文本级切段 + 段边界轻量快照 + 词法读写依赖 + `edit` 双路径 | `0099b1f` |
| 二 | 可回滚完整检查点 + `edit` 单路径化 + ChainDelta 偏差判定 | `c2a2418`（前置 `7601d1d`） |
| 三 | 段级增量延伸到排版层端到端（`IncrementalTypesetter`） | `b585864` |
| 四 | 排版层依赖判定（宏体编辑省重排）+ 四闸复用判定 | `55bcb09` |
| 五 | 复用判定开销削减（盒子寄存器写时复制）→ **增量墙钟首次 < 全量** | `14f7bc7` |

**实测（release / 120 段文档）**：改正文 **4.3x**（13.4ms vs 58ms）、改宏体 **1.1x**
（30.1ms vs 33ms）。目标 100x。

**100x 目标口径（2026-12-16 裁定：保留北极星，拆成两条判据）**
- 现行实测（release）：改正文 7.0–7.7x（4.40ms）、LaTeX `\output` 文档 5.8–8.7x（30.4ms / 176.6ms）、改宏体 1.2–1.6x。
- 适用边界：100x 只考**局部正文编辑**；宏体/参数等语义上必须全排的编辑不适用。比值随同代全量耗时变化（第二十四刀全量 267.8→176.6ms 时比值 7.04x→5.81x 反向），比较必须同代码版本、同机。
- 判据 ①：单段重排成本 ≈ 0（段级复用，**已达成**：33 段文档 `reused=31/executed=2`）。
- 判据 ②：大文档端到端比值（如 300 页文档编辑一次 <10ms）——需先落「增量断页 + 增量 shipout」与判定 O(1) 索引两刀；当前 4.4ms / 30.4ms 的地板是 O(文档) 的装配、输出与指纹扫描。

**阶段六第一刀 ✅（2026-10-31，InsertRegs Rc 写时复制）**：段边界检查点
（`LayoutBoundary`）每段克隆 NodeBuilder 时深拷贝的三根 32768 槽插入寄存器
向量（counts/dimens/skips，≈1.5MB/份）改 `Rc` CoW——克隆退化引用计数，写侧
`Rc::make_mut` + 同值 no-op 短路（写频不高于捕获频，模式先例 = 阶段五
`BoxFile`）。实测（release / 同一 120 段基准 / 2GB VM）：改正文 4.2x→**5.2x**、
改宏体 1.3x→**1.6x**（均 +~25%）。诊断插桩（已剥离）钉出剩余开销分布：
A 场景 16ms 中 reinject 页面装配重跑占 10ms——**下一刀靶 = 复用段装配重跑**；
B 场景 61 段真实重排 21.7ms 为合法开销。回归锁
`page::insert_regs_tests::insert_regs_cow_semantics`（CoW 四点语义）。

**阶段六第二刀 ✅（2026-10-31，IoState 诊断域惰性化）**：`NodeBuilder::append`
热路径上每节点 `format!("{node:?}")`（只为 20 万节点才打印一次的 watchdog 付费）
改三个 O(1) 标量——`nodes_appended`（既有）、`last_char: Option<(FontId, u32)>`
（Char 采样）、`last_tag: i8`（e-TeX `\lastnodetype` 类型码，纯 Kern/Glue 挂死时
恒新鲜）；watchdog 打印移到 push 之后（`last_rank = len−1` 才指向刚追加节点，
review F1 修正）。实测（release / 同一基准）：改正文 **5.2x→6.5x**（多轮
5.7~6.5x）、改宏体 ~1.1x（61 段合法重排主导，本刀对 B 场景无实质收益属预期）。
回归锁 `io_state_diagnostic_fields_stay_lazy_scalars`（标量域 + ≤48B 封顶 +
last_tag 刷新语义）。CodeBuddy review P-with-fixes 四项（F1 rank 差一位 /
F2 非 Char 定位 / F3 注释漏字段 / F4 注释算术）全部修复。

**阶段六第三刀 ✅（2026-11-01，复用段装配重跑去深拷贝）**：`reinject`（复用段节点流
重注入 = 页面装配重跑）每节点要付的**整棵行盒子树深拷贝**从 3 次削到 1 次，三处：
① [`PageBuilder::process`](crates/ntex-layout/src/page.rs) 头节点改**盒子摘出**
（`contrib.remove(0)`）而非 `contrib[0].clone()`——盒臂必定摘头（入页 / 持有后丢弃），
不存在 fire_up 保头分支；② `package`（tex.web `vpackage`）用 `page.drain(..cut)` 把页内
贡献的所有权搬进 box255，不再 `to_vec()` 深拷贝（`fire_up` 的余料回收下标随左移 `cut`）；
③ 回滚点 expand 半边（`RollbackPoint::exp`）与段缓存 `record_post` 改 `Rc<StateSnapshot>`
共享：执行段之后段边界状态精确等于该段 post；同步态复用要分两档——**非中性**段先
`restore_to(post)` 整体推进（活状态 = post），**中性**段（`state_neutral` 口径现已含
对输出可见的控制态，见下条 P1-1）跳过执行不改状态、与 post 输出等价，两档才可共享。
每 8 段一次的 32768 槽整份 checkpoint 捕获（实测 ~180µs/次）退化为引用计数；只有
依赖判定（偏差态）复用后活状态带偏差，仍真捕获。实测（同一 release 基准 3 跑取中位）：改正文
**6.4x→7.9x**（9.92ms→7.14ms，全量 59.0ms）；改宏体 ~1.1–1.3x 两侧同量级（61 段真实
重排主导，本刀对 B 无实质收益属预期）；dev profile 同基准 7.0x→9.9x（24.22→16.75ms）。
**P1-1 修复（2026-11-01，review 收口）**：中性口径只比 `ValueState` + eqtb 时，
`\tracingcommands` 改 `shown_trace_mode` 的段被判中性 → 不还原、回滚点却共享旧 post；
下一轮 `edit` 回滚恢复旧段的转录模式记忆，转录与全量不一致。修法：`snapshot_states_equal`
补**对输出可见的控制态**比较（`shown_trace_mode`/追踪抑制/诊断行号/`ended` 等；排除
每 token 必变的 `last_tok` 与结构帧），见 `ControlState::output_visible_equal`。回归锁
`trace_control_state_rollback_matches_full_transcript`（两轮 edit，第二轮回滚后的探针
转录尾块与全量逐字节一致）。分相诊断探针（`NTEX_INCR_DIAG`）数据固化后**已剥离**
（对齐前两刀收尾形态）。
**P1-1 后续（同日，review 阻塞项收口）**：`error_anchor` 生命周期根治——锚点改为
**一次值扫描内有效、扫描结束（含 clamp）即恢复外层值**（`scan_dimen` /
`scan_dimen_mu` / glue plus-minus 三处收口；`scan_dimen_body` 只负责写入）。此前
成功扫描后锚点粘滞，后续无关报错的 `l.N` 被拉回旧行；增量下复用段跳过扫描时
锚点与全量不同 → 行号漂移。回归锁 `successful_dimen_scan_does_not_leave_stale_error_anchor`
（全量）/ `stale_error_anchor_does_not_leak_across_segments`（SegmentEngine 增量 vs
全量转录一致）/ `dimension_too_large_reports_value_line`（锚点唯一合法用途：clamp
回溯值所在行）。`ControlState::output_visible_equal` 排除 `error_anchor` 的理由随之
收窄为「段边界恒 `None`，粘滞值不存在，无需比较」。全链验收（core 606 + layout 346 +
宏包 13/13 + TRIP 177B/750B SHA 同基线 + clippy 0）与后续登记见
[战报](docs/archive/m5-stage6-review-fixes-2026-11-01.md)。
**遗留两靶 ✅ 收口（同日，[战报](docs/archive/engine437-neutral-criteria-2026-11-01.md)）**：
①`SegmentEngine`（engine.rs ~L454）内联旧两维判据改调 `snapshot_states_equal`
（与排版层管线同口径，含 `output_visible_equal`）——回归锁
`end_segment_control_state_rejected_on_chain_delta`（去修复必红已实证）；
②`transcript()`「单调累积」文档按实现重写（各段缓存转录拼接、edit 回滚后编辑段
及其后重算/复用、前缀保留）。Codex review（gpt-6-sol 只读）P-with-fixes 两条
需修/收窄项均已采纳落实。门禁：core 607 + layout 346 + clippy 0 + TRIP
177B/750B（tripos MD5 `92100387…` 与基线一致）。
**下一刀靶**：结构性 owned 拷贝——复用段 `contrib.clone()`（缓存节点流每轮深拷贝，
dev A 场景 ~2.3ms）+ `finish_doc` 的 `shipped.clone()`（全页深拷贝，~3.8ms），二者需
节点/产出 `Arc` 化才能再削；expand 侧每执行段两次 `StateSnapshot::capture`（ntex-core）。

**阶段六第四刀 ✅（2026-11-02，shipped 页面 Rc 化）**：`page_state.shipped`
`Vec<BoxNode>` → `Vec<Rc<BoxNode>>`（`push_shipped` 入队处包 `Rc`），`CompileOutput.pages`
/ `Typesetter::shipped` / `FinishOutput.shipped` 同步改共享句柄——`finish_doc` 与
`finish` 的整页树克隆退化为引用计数；回滚截断（`LayoutBoundary::restore_full`）仍只
`truncate` 队列，元素不动（页树入队后只读 = 安全性前提）。下游 `&[BoxNode]` 入口：
`ntex-dvi::write_dvi`/`write_dvi_with_counts` 泛型化为
`P: Borrow<BoxNode>`（源兼容，`&[]` 一处显式标注 `write_dvi::<BoxNode>`）；
`ntex-backend` 渲染 trait 不动，演示 CLI / 端到端用例在边界摊平一次。
**实测（本机 release，HEAD 对照 worktree 交错 4 轮）**：改正文增量
**8.92–9.55ms → 7.11–7.37ms（−20%）**、加速 7.6–7.9x → 7.5–7.8x（全量同幅下降
66–80ms → 55ms，正是去掉的两处全页深拷贝）；改宏体 30.5–32.6ms → 28.8–29.7ms
（−7%，无回退）。本机绝对墙钟约为第三刀记录环境的 1.4 倍（同 commit 对照），
故以对照差值而非绝对值判读。回归锁 `shipped_pages_shared_not_deep_copied`
（交付后 `Rc::strong_count ≥ 2` + 编辑后前缀页 `Rc::ptr_eq` 仍共享 + 与全量逐位一致）。
**副刀（复用段 `contrib` 共享）判无收益，保留 `clone`**：探针实测缓存节点流深拷贝
0.46ms/轮（1026 节点 × 50 轮 = 23.18ms），而 `append` 必须 owned——`append_ref`
逐字段拷贝对 Box/Vec 变体同样是深拷贝，只能省外层 Vec 缓冲与一次搬运（≤0.05ms，
<1%），不足以抵消新增 API 与借用面，故不做。逐刀全录
[战报](docs/archive/m5-stage6-blade4-shipped-rc-2026-11-03.md)。

**阶段六第七刀 ✅（2026-11-04，eqtb 槽向量 Rc 写时复制）**：`Eqtb.slots`
`Vec<EqSlot>` → `Rc<Vec<EqSlot>>`，`ensure`/`slot_mut` 走 `Rc::make_mut`；检查点
`EngineCheckpoint.eqtb` 改 `Rc<Vec<EqSlot>>`——捕获 = 引用计数、还原 = 共享（下次写
自动分离），`slots()`/`restore_slots` 语义不变、fmt 格式不动。回归锁两把
（共享锁 + fork 隔离锁），去修复必红已实证。
**实测（release，HEAD 对照 worktree 交错 3 组共 15 轮）**：post 捕获最小
**45.1 → 42.1µs/段（−6.6%）**，与本刀削掉的 eqtb 分量一致（instrumented：
`to_vec` 6.8µs → `Rc::clone` 0.11µs，465 槽）。**本机 `nproc=2` 且实测期 load 14.4，
墙钟不可判读（场景 A 7.44→7.41ms、场景 B 22.6→23.2ms，噪声内，无回退）**。
**⚠ 刀靶前提被证伪**：post 的真大头是 `value_state()` 的 `runtime_digest()`
（~35µs/段，占 90%+），不是 `eqtb.to_vec`；`<10µs` 需下一刀动 digest，见
[战报](docs/archive/m5-stage6-blade7-eqtb-cow-2026-11-04.md)。

**阶段六第八刀 ✅（2026-11-04，runtime_digest 成分迁移至精确比较）**：`params` /
`lccodes`/`uccodes` 三字段从 `runtime_digest()` 摘除迁入 `ValueState` 精确比较
（削 params Debug 串 ~30µs + lcc/ucc 循环 ~4µs/段）；digest_diag 勘察插桩剥离，
`ValueExtras` 还原通道不变。基准场景 A **5.8x**（5.50ms，全量 32.07ms）、场景 B
1.3x（17.94ms，本机 2 核高负载噪声带，与 HEAD 同幅波动无回退）。core 609 +
layout 362、clippy 0、fmt 冒烟 3373B、trip 251B 与 `fixtures/trip/trip.dvi`
golden 逐字节一致（**177B 为 vsize 修正前陈旧口径**，blade4 战报有案）。Codex
gpt-6-sol 实施、主控收口+review（自查纠正 FmtState/ValueState 落点错位一处）。
见 [战报](docs/archive/m5-stage6-blade8-digest-migration-2026-11-04.md)。

**阶段六第九刀 ✅（2026-11-04，font_loads/name 表/math_fonts 迁 ValueState 精确比较）**：
第八刀点名的「可精确比较却进指纹」最大嫌疑成分落地——`font_loads`（Debug 串
格式化）+ `font_names`/`font_cs_names`/`math_fonts` 四字段从 `runtime_digest()`
摘除，迁入 `ValueState` 精确比较（第八刀同形态）；回归锁
`font_tables_are_compared_exactly_outside_runtime_digest`（digest 恒等 + ValueState
必变双向断言）。**Codex gpt-6-sol 额度耗尽首实战**：实施完成后退出（无 commit），
主控接管 diff 审查 + 全量验证收口（review 缺席事实在案）。门禁：core 610
（+1 新锁）+ layout 362 全绿 / clippy 0 / TRIP 251B golden + tripos 750B/12 页
逐字节一致 / fmt 冒烟 3373B = 基线。基准 A 增量最小 7.05ms（基线 7.71ms），
B 与全量同幅波动（噪声带）。TRIP 验证口径勘误：251B/1 页 = 直接跑（plain
自动预载），`--no-plain --dump` 两步跑的是全本 4015B/9 页——blade8 战报两形态
混写已在此勘正。见 [战报](docs/archive/m5-stage6-blade9-font-tables-exact-2026-11-04.md)。

**阶段六第十刀 ✅（2026-11-05，`4e111af` + review 必修，fontdimens/protrusions
迁 ValueState 精确比较 + Rc 写时复制）**：post 捕获最后一座大表成本山头——
expl3 intarray 场景 34931 条 fontdimens 时 capture 93.9µs/段（digest 逐项哈希
79.6µs 占 85%）→ **3.4µs（27.9×）**，与空表打平。`FontDimens`/`ProtrusionCodes`
内部 Rc 化（第七刀同形态：写路径必经 `Rc::make_mut`、`replace_from` 共享分配），
两表迁入 `ValueState` 精确比较（`Rc::ptr_eq` 快路径 188ns + 深比较兜底，拒绝
「指针身份进 digest」——地址复用假相等）；**顺手收口预存正确性洞**：protrusions
此前既不在 digest 也不在 ValueState（比较面盲区，缓存错复用），迁移锁旧 HEAD
即红。**Codex review 抓到 1 项需修（主控落码）**：`import_state` 重建 fontdimens
却不清 protrusions——凸出量不随 fmt 持久化，同实例旧 `\rpcode` 泄漏过界；补
`ProtrusionCodes::clear()` + import 清空 + 回归锁（去修复必红实证）。
门禁：core 616 + layout 362 全绿 / clippy 0 / trip 251B golden + 全本 4015B/9 页 +
tripos 750B/12 页逐字节一致 / 宏包 13/13。见
[战报](docs/archive/m5-stage6-blade10-fontdimens-exact-2026-11-05.md)。

**阶段六第十一刀 ✅（2026-11-05，`bb45c12`，战报归档次轮补齐）**：`Registers::restore_dirty`
整份重分配（`*self = Self::new()`，32768×5 槽五大数组 ~1.2MB 级）改「撤销活脏键 +
影子表直接重放」——利用「未写槽恒为零值」+「影子表只在此处整体替换」两不变量，
开销从随寄存器文件总量降为随脏键数。**A/B 实测（本轮交错复测）**：SegmentEngine
场景 A edit 3.9ms→0.71ms（**~5.4×**），全量 run 持平（噪声对照排除机器漂移）。
回归锁两把（fresh_replay 等价 + 影子表整体替换）。Codex review（只读，次轮补做）
结论可继续无必修项。见
[战报](docs/archive/m5-stage6-blade11-restore-dirty-2026-11-05.md)。

**阶段六第十二刀 ✅（2026-12-10，`\every*` 顶层赋值不入存档 + 组内 `\global` retaining）**：
`set_every_scoped` 此前对**任何非全局赋值**都压 `save_stack` 存档；tex.web
`eq_define`（L5992-5997）只在 `cur_level > level_one`（组内）才 `eq_save`。现代
LaTeX（ltpara）在顶层按段给 `\everypar` 赋值，**每段 2 条 level=0 存档永不回收**
（60 段文档实测 120 条）——`save_stack` 随段落数增长，`boundary_is_clean()` 恒
false，增量段复用的第一道闸对所有后续段一律拒绝。修 A = 存档条件补
`&& self.group_level > 0`；review P1 修 B = 对齐 tex.web `unsave` 的 retaining
臂（同一组内局部→`\global` 赋值出组保留全局值；`\every*` 与 `\output` 的存档
加 `retained` 标记、`\global` 赋值路径失效既有存档）——GT 六行 R1–R6 实测
（`tex` 通道），回归锁 5 把。附带解禁陈旧 `#[ignore]` 用例
`latex_fmt_import_and_incremental_edit`（复测通过；LaTeX `\output` 保守全量路径
仍 `reused=0`，本刀不宣称复用率提升——清掉的是前置污染源）。门禁：
core 624 + layout 363 全绿 / clippy 0 / trip 251B golden + tripos 750B/12 页逐字节
一致 / 宏包 13/13。见
[战报](docs/archive/m5-stage6-blade12-everypar-save-scope-2026-12-10.md)。

**阶段六第十三刀 ✅（2026-12-11，`\output` 文档中性段复用 + fmt 寄存器回滚基线）**：
真 LaTeX 文档（`latex.fmt` 恒定义 `\output`）此前**一律保守全量重排**（`reused=0`），
增量收益在真实文档上完全拿不到。两处根因：①`Registers::restore_dirty` 撤销活脏键时
按**零值**回滚，而 `import`（fmt 装载）直接写寄存器数组不经 `set_*`——装载初值不在
影子表，回滚把 `\count10`/`\count11` 分配器计数器归零，重放段重新分配寄存器号 →
`ValueState` 判「值状态变化」→ 后续段全灭。修 = `import` 时建 `baseline`
（`capture_non_zero`），回滚回落基线（未装载仍回零，行为不变）；②新增
`ReuseVerdict::OutputSynced`：同步态 + 值/控制状态中性 + **排版副作用中性**
（`side_neutral`，仅 `\output` 文档付一次捕获）+ 链偏差不触四闸 + 段前排版边界吻合 +
段前无待执行页面才复用；注入后按全量语义 `run_pending_output()` 执行例程，
`ChainDelta::capture` 重建链偏差（非空则 `prev_post=None` 防陈旧 hint 进缓存）——
例程新副作用即本轮权威，**不回写旧 post**；另加装配状态读取闸（`ASSEMBLY_READ_CS`：
`\pagetotal`/marks 等读值不进 `SideEffects`，缓存会把录制时读值固化）。注入逐节点
append 时若页面在段**中途**填满，段剩余缓存节点是「例程未执行」状态下录制的 →
恢复注入前的 builder 守卫并**只重执行该段**（`stats.restarts` 记录；**不重放前段**
——前段 `\write`/`\message` 已落 VFS，重放会重复写出）；恰在段末填满则按正常路径
执行例程。`A/B（真 latex.fmt，
41 段/2 页）`：全量 1208ms vs 增量 101ms = **11.96x**（dev；release 同场景 8.1–8.7x），
复用 21/41，修复前恒 1.00x。
回归锁（layout 8 把）：`latex_output_routine_reuses_neutral_segments`（两轮编辑逐位一致 +
`reused>=5`）、`latex_output_routine_mid_segment_break_falls_back`（段中途断页回退执行）、
`latex_output_routine_assembly_read_not_reused` 与 `latex_output_routine_indirect_assembly_read_not_reused`
（直接/宏体间接读装配状态都被拒）、`assembly_read_table_covers_page_state_and_marks`
（24 个装配读取原语表项）、`external_io_table_covers_input_and_write_families` 与
`segment_with_external_io_is_not_reused`、`let_aliased_primitive_is_not_reused`
（`\input`/`\immediate\write` 族闸 + `\let` 复制的原语别名同闸）；
core 1 把 `registers_restore_dirty_falls_back_to_import_baseline`。
门禁：core 625 + layout 371
全绿 / clippy 0 / trip 177B + tripos 750B/12 页 / 宏包 13/13。余项：`\write` 流内容 /
`\input` VFS 注入 / marks 语义仍保守闸；`SegmentEngine` 内联旧中性判据待独立小刀。见
[战报](docs/archive/m5-stage6-blade13-output-routine-reuse-2026-12-11.md)。

**阶段六第十四刀 ✅（2026-12-12，`\mathcode`/`\delcode` 覆盖表迁 ValueState 精确比较 +
Rc 写时复制）**：两表此前每执行段付两条全量路径——`runtime_digest()` 逐项哈希
（LaTeX 文档 `fontmath.ltx` 给每个数学符号赋 `\mathcode`，上百条时实测 ~48µs/段）
+ `ValueExtras` 整表 `HashMap` 克隆（还原真值）。新增 `SharedCodes`
（`Rc<HashMap<u32,u32>>`：`Clone` = 引用计数、写经 `Rc::make_mut`、`PartialEq` =
`ptr_eq || 内容比较`）并迁入 `ValueState`；`runtime_digest` 摘两表、`ValueExtras`
删两字段，还原改经 `cp.value`（Rc 共享，写侧自动分离）。`.fmt`（`FmtState`）保持
owned 拷贝（`to_map`/`from_map`），格式与 VERSION 未动。**量化（dev，`capture_checkpoint`
×500 取均值，基线 = `a19cda1` worktree 同探针）**：空表 51.48→**6.27µs**、
3000 条 `\mathcode` 566.12→**6.14µs**（成本与表规模解耦，90×）；41 段真 `latex.fmt`
edit-vs-full 基准 110.7ms vs 基线 111.3ms（噪声内无回退，复用 21/41 不变）——
收益形态是「捕获不随表增长」，不是该场景加速比提升。回归锁
`mathcodes_delcodes_compared_exactly_outside_runtime_digest`（指纹不变 + 比较面必变 +
ptr_eq 共享 + 写后快照隔离 + 内容判等五段；review 后补 delcodes 隔离锁 +
检查点重复还原锁，falsification 实测两锁去修复即红）。门禁：core **628** + layout **371** 全绿 /
clippy 0 / fmt 通过 / trip 177B + tripos 750B/12 页（MD5 `92100387…` 逐字节一致）/
宏包 13/13。起点为 cron 前轮半成品 WIP，主控接管补齐 `ValueState` 字段/还原路径/
digest 摘除并补锁。见
[战报](docs/archive/m5-stage6-blade14-mathcodes-cow-2026-12-12.md)。

**阶段六第十五刀 ✅（2026-12-12，复用段链偏差按 Rc 身份重锚 + 无点火段免全量扫描）**：
`\output` 文档（`OutputSynced`）每复用一段此前无条件付一次 `ChainDelta::capture`
全量状态扫描（41 段 LaTeX 实测 ~0.94ms/次 × 21 复用段）——注入只动 builder 不动
expander，例程未点火时是纯开销。现按「无待执行页 + `\deadcycles`/`output_prev_count`
未变」（新增 `Expander::output_housekeeping_state()`）跳过重扫，变化时照旧全扫。
同时收口两轮 review 的 **P0 代际接缝**：`ChainDelta` 参照改为按 `Rc::ptr_eq` 与段
`record_exp` 身份绑定（`delta_ref` 身份链），跨轮缓存刷新的「前段已更新、本段仍旧值」
接缝处按段 `record_exp` 重锚（`stats.delta_realigns`）；回滚点 expand 半边改
`exp_hint = prev_post`（`Some` 恒等于活状态），删掉无条件共享旧 `record_post` 的写法
——否则下轮 edit 回滚即丢重放链上的宏改动。**量化（dev，同机反事实对照）**：强制每段
捕获 115.9ms/24 次捕获 vs 本刀 91.4–102.1ms/3 次捕获（chain delta 22.45ms→2.9ms，
每次编辑省 14–24ms ≈ 12–21%）。回归锁：代际接缝④段**逐步**与全新实例全量对拍 +
`delta_realigns > 0`、无点火段 `delta_captures <= 6`、测试内 `incr_strict_link` oracle
（参照漂移即红）。falsification 两向亲跑（`exp_hint` 回退 → ④红；关身份重锚 → oracle
段 3 红）。门禁：core **628** + layout **371** 全绿 / clippy 0 / fmt 干净 / trip 177B +
tripos 750B/12 页（SHA-256 `574045fb…` 与基线逐字节一致）/ 宏包 13/13。review：review15/16
（Codex）P0 均已修；本轮 Claude 429 + Codex 余额尽，登记不可用，改派 CodeBuddy 只读
第三轮 + 主控独立复测为提交依据。见
[战报](docs/archive/m5-stage6-blade15-chain-delta-realign-2026-12-12.md)。

**阶段六第十六刀 ✅（2026-12-13，装配尾部读取指纹闸：`\lastskip` 族段可复用）**：
第十三刀的 `ASSEMBLY_READ_CS` 闸（24 项装配读取一律保守执行）把一整族**纯读**也挡住了
——`\lastskip`/`\lastkern`/`\lastpenalty`/`\lastnodetype`/`\prevdepth` 的读值完全由
「主列表尾部 + 页构建器 `last_contribution` 镜像」决定，入口逐位相同即读值相同。
新增 `TailReads` 入口指纹（尾节点 5 态 + 页最近贡献三项 + `prev_depth`/`page_total` +
`goal/stretch[4]/shrink/depth` + `has_box`/`last_is_box` + insert 三表 + 零空盒裁决三元组
+ `vsize_live` + `insert_state` + `insert_penalties`），闸改三段判据：**余集（19 项，现算
全集减 `TAIL_READ_CS`）保守** → 指纹漂移保守 → 段内 `page_resets>0` 保守（断页切点按段外
最佳断点历史，不在指纹内）；`page_resets` 计数放 `start_new_page`，覆盖 `fire_up` 与
`feed_one` 页目标收紧重建两条清页路径。**量化（dev，同机反事实 A/B）**：尾部读取合成
文档 60 段 **0.88x（executed=62/reused=0）→ 2.11x（executed=4/reused=58）**；真实
`latex.fmt` 41 段文档 6.14x vs 6.58x 抖动区间内（其 6 段拒绝是非尾部装配读取，按设计不动、
无回退）。回归锁 8 把，**两向 falsification 亲跑**：关两个拒绝臂 → 7 红；恢复刀前全保守
口径 → 8 红（含复用锁 `executed==1`）。review18/19/20（Codex）P1/P2 全落码；review21
（CodeBuddy 只读）「可提交」2×P2 → 探针删除 + `readdiag_note` 补齐三类拒绝诊断；Claude
通道 429 不可用已登记。门禁：core **628** + layout **379** 全绿 / clippy 0 / fmt 干净 /
trip 177B + tripos 750B/12 页（SHA `574045fb…` 逐字节一致）/ 宏包 13/13。见
[战报](docs/archive/m5-stage6-blade16-tail-read-fingerprint-2026-12-13.md)。

**阶段六第十七刀 ✅（2026-12-13，marks 族读取指纹闸）**：
`ASSEMBLY_READ_CS` 中 marks 12 项改按段入口十二份 map（文本 + token）判等；
尾部与 marks 两半独立比较，段内页重置仍拒绝。修复了复用非读取断页段时旧副作用
覆盖活 marks 的接缝：入口漂移且段会写入或轮转 marks 即重算，其他段保留活 marks。
同机 42 段 marks 探针，执行/复用 41/1 → 1/41，edit-vs-full 0.85x → 1.92x；
两向 falsification 均让对应回归锁变红。`vsplit` 对 split marks 有写点，入口指纹
仍覆盖全部六对 map。见
[战报](docs/archive/m5-stage6-blade17-marks-fingerprint-2026-12-13.md)。

**阶段六第十八刀 ✅（2026-12-14，段内 shipout 可见状态闸 + 增量编辑 fuzz 常驻）**：
第十六/十七刀放开装配读取后，新增随机编辑 fuzz（`tests/incr_fuzz.rs`，seed
`0x4E5458354D354631`）立刻抓出两类「增量 ≠ 全量」接缝，同根于「复用只重跑页面
装配、不重放段内赋值」：①round 20——段内 `\count0` 自增被复用后，页 4 标签 2 vs
全量 3（盒树逐位相同，只有 `page_counts` 镜像漂移）；②round 4——上游编辑把断页点
推进 marks 读取段，段入口 marks map 相同而页累计几何漂移，旧门只比 marks 半仍放行
（`\firstmark` 读值烘旧页）。修法：`SideEffects::ship_visible_eq` 只比 shipout 可见
三项（页号链/`output_defined`/`in_output_group`）→ `SegmentCache::ship_writes`
（快照实差 + `\mark`/`\marks`/`\vsplit` 词法依赖）首次成为复用第一道闸；尾部指纹
判等从 `reads_tail` 扩到 `reads_tail || reads_marks`（marks 可见性是页作用域的）。
**不用整份 `side_neutral` 当闸**——`page_shipped`/`ship_seq` 每次点火必变，会把所有
点火段拒掉。回归锁 2 把（`ship_state_write_in_segment_rejects_reuse` 反事实亲跑：
闸短路即红，页号链 2 vs 3；`marks_read_rejects_page_geometry_drift` 用 fuzz round 4
的 delta-shrunk 文档）+ fuzz quick 24 轮常驻、deep 300 轮入 CI（闭环待办第 5 条
「随机编辑模糊测试进 CI」）。同域探针量级不变（marks 42 段 1.92x 不回归）。
见 [战报](docs/archive/m5-stage6-blade18-ship-visible-state-2026-12-14.md)。

**阶段六第十九刀 ✅（2026-12-14，增量编辑 fuzz 扩形状 B/C/D/E + 两处接缝）**：
`tests/incr_fuzz.rs` 从单形状 A 扩到 5 种（B `\output` 例程 + 强制断页、
C insert 单段超长脚注跨页、D `\immediate\write`/`\openout` 文件流逐字节对拍、
E `\halign` + `\parshape`），每种 quick 24 轮 / deep 300 轮随机编辑，统一与全新
`compile` 逐位比 pages/page_counts/fonts（D 另比落盘字节）。首跑抓出两处接缝并当刀修复：
①**D**：`\immediate\write` 直写 VFS 不在状态面内，`edit` 回滚后重放段重复 append →
文件多一轮行（GT 真 `tex` 探针确认每次恰一行，引擎/期望正确）；修法 `set_vfs` 裹
`WriteJournal`，回滚点快照被写路径字节、回滚时先还原再重放（**未改 core 原语语义**）。
②**E**：`\parshape` 改行宽间接影响其后非 parshape 段的折行，词法依赖闸覆盖不到 →
复用旧行宽烘焙的行盒、页 0 逐位不等；修法加 `parshape_doc` 保守整篇重放闸
（登记「为何不能安全复用」）+ `NodeBuilder.parshape`/`parshape_stack` 补进 `SideEffects`。
两把回归锁反事实亲跑红→绿。残留：首段混头定义与正文时出现空页（既有边角，E 用
header-only 段 0 规避、留后续单刀）、parshape 文档暂牺牲复用率。
见 [战报](docs/archive/m5-stage6-blade19-fuzz-shapes-2026-12-14.md)。

**阶段六第二十刀 ✅（2026-12-15，复用注入参数播种 + 「材料之后改页构建参数」时序闸）**：
①**接缝 F**（第十九刀残留）：首段混放头定义 + 正文时，段 0 被复用注入的缓存节点流是在
段内 `\hsize`/`\vsize` 生效后产出的，而注入期活 builder 的 `params` 还是段前值
（`\vsize=0`）→ 页目标 0、每个行盒断一页（fuzz 现场 `base=2 / edit=6`，前 5 页 height=0）；
修法 = `NodeBuilder::seed_params_for_injection` 在注入**前**把参数面（`params` 镜像 +
`\vsize` 事件面 `PageBuilder::set_vsize_live`）推到段后快照值，页面簿记仍等注入结束整体
对齐。②**时序闸**（review 三轮驱动）：段内**材料之后**改页构建器打包时读取的
`\vsize`/`\topskip`/`\maxdepth`/`\holdinginserts`（含组尾 restore 回声、`\vsize` 事件面
同值赋值）则注入无法按时点复现——`NodeBuilder.param_after_material` 录制进
`SegmentCache.late_param`（含组尾比较 + `MiscInt(50)` + 事件面有效值比对），复用判定
保守执行；投机分支 `SegSpecResult.param_after_material` 拒绝采纳。`SideEffects` 补
`vsize_live`。③fuzz：新增形状 **F**（非 `\immediate\write` 延迟落盘 + `\openout`/
`\closeout` 逐字节对拍）、D/E 恢复「段 0 混头定义 + 正文」、文件流形状加非空守卫。
新增回归锁 8 把（7 incremental + 1 speculative）+ `page_diff_hint` 诊断；
core 628 / layout 396 绿、fuzz quick 6 + deep 6（127s）绿、clippy 0、tripos 12 页/750B
sha 不变、宏包 13/13。残留：`insert_regs` 类滞后（另立刀）、`\input` VFS 注入形状待办。
见 [战报](docs/archive/m5-stage6-blade20-param-seeding-late-params-2026-12-15.md)。

**阶段六第二十一刀（2026-12-15，insert 寄存器注入播种；✅ 已收口）**：
`SideEffects` 补 `InsertRegs`（Rc CoW、指针快路判等），捕获 / 还原 / 注入前播种同步。
主列表贡献（含缓存注入）记录已用 insert 类；三联寄存器真正改值且该类已用、
段内已有材料、非输出组时置 `late_param`，覆盖组尾恢复，不误杀无关寄存器与同值赋值。
回归锁 10 把（5 把反事实实跑 + 4 把追加 + CoW 语义锁）；core 628 / layout 405、
fuzz quick 6 / deep 6（串行）、clippy / fmt 全绿，TRIP 177B / 750B SHA 不变、宏包 13/13；
第二十刀残留 #1 关闭。主控验收发现并修 1 项 P1（投机 `adoptable` 的 `false &&`
硬编码禁用 late 类检查，其自带测试红）。Codex review 通道额度尽不可用（登记），
主控独立走读 review + 原始输出复测代行。
见 [战报](docs/archive/m5-stage6-blade21-insert-regs-seed-2026-12-15.md)。

**阶段六第二十二刀（2026-12-15，\parshape 文档复用恢复）**：
删除 `parshape_doc` 四处文档级闸，保留形状副作用快照、摘要与逐段失效判定。
直接删闸的 E quick/deep 第 0 轮先红：对齐行批量 `extend` 漏录贡献，复用会丢表；
补齐 `record_main_node`（同时保留 insert 类登记）后通过。三轮独立 Codex review 的
两轮 P1 均修复：core `\parshape` 组级保存/恢复 + `\global` retaining；builder 恢复时序
改为 group_end 先收段后弹栈（对齐单元静默组由 align_cell_begin/end 管栈）；同步快路
补 `side_pre` 的 parshape/parshape_stack 防御比对。终审 review「可继续」；
主控改写对齐单元几何锁并亲跑反事实红、全局锁去环境弱化。
词编辑复用 17 段，靠后参数编辑复用 14 段，受影响区域拒绝；新增 8 把回归锁
（core 1 + layout 7）、更新 1 把既有锁，E op 0/1/2 每轮断言复用。
core 629 / layout 412、fuzz quick 6 / deep 6 + E 三种子各 300 轮、clippy / fmt 全绿，
TRIP 177B / 750B SHA 不变、宏包 13/13。只恢复此类文档段复用，不更新 100x 目标口径。
数学移位组 `$…\parshape…$` 既有作用域缺口登记 KNOWN-SIMPLIFICATIONS（本刀不扩范围）。
见 [战报](docs/archive/m5-stage6-blade22-parshape-reuse-2026-12-15.md)。

**阶段六第二十三刀（2026-12-15，`\input` VFS 读指纹复用 + fuzz 形状 G）**：
写日志增按路径最近读结果与序号；段缓存保存执行期读指纹，两条复用路径共用闸，
同步快路前也校验。仅 `input/include` 在非空指纹逐字节判等后放行，其余外部 I/O 保守拒绝。
对抗探针证伪“只比文件字节足够”：文件内宏读取与写操作也须并入段依赖，已补齐。
新增六锁，恢复旧禁令/跳过字节比较/去原语值匹配/缺文件依赖均亲跑红；
不变文件锁 reused=13，文件漂移与写后读都拒绝旧缓存并对齐全新 compile。
G 覆盖块状和行内 input、文件切换及后续宏读取；每轮三维全量对拍、每八轮引擎对拍，
quick 24 轮与 deep 三种子各 300 轮通过，正文 op 0/1/2 均有复用；独立草稿探针已删除。
外部直接修改 VFS 不在 edit 契约内，未进入重放窗口的段不主动重探测；
投机路径仍不投机 input，不改 100x 目标口径。门禁原始输出见 [战报](docs/archive/m5-stage6-blade23-input-vfs-reuse-shape-g-2026-12-15.md)。

**阶段六第二十五刀（2026-12-16，寄存器槽级归因 + insert 布局镜像按类归因）**：
寄存器值与其余 `ValueState` 拆分：`ChainDelta.reg_changes` 取 dirty 影子表键并集
（单侧缺键算变化，缺键 ≠ 零），读/写依赖闭包（宏体/`\let` 别名/`\countdef` 绑定/
五类原语族；动态 `\csname` 保守）∩ 变化寄存器决定是否重算；非寄存器值状态、输出
控制态仍全局失效。布局侧 `InsertRegs::equals_on` 只比「已用 insert 类 ∪ 缓存段
节点流（含 `\adjust` 递归）」，`matches_live` 归因比较后替换句柄比其余字段；
`Synced` 写回录制 insert 镜像、`DepsCleared` 保留活镜像（避免无关类编辑值被旧快照
冲掉），`adopt_matching_side_handles` 不再采纳 insert_regs；`note_insert_node` 补
Adjust 递归登记。33 段文档寄存器编辑 `reused=1/executed=32` → `reused=31/executed=2`；
新增 7 锁覆盖五类寄存器/间接读/latex.fmt 导入基线写零/后续段写回原值/insert 已用类
拒绝 + 反事实（回退整份 ValueState 比较两锁红）。门禁：core 630 / layout 425、
fuzz quick 7 / deep 7、clippy（排除 GUI）/ fmt / TRIP 177B+750B SHA / 宏包 13/13
全绿；CodeBuddy 只读 review「可继续」。见
[战报](docs/archive/m5-stage6-blade25-register-attribution-2026-12-16.md)。

**阶段六第二十六刀（2026-12-16，参数槽级归因勘察，WIP / 止损）**：
未解除 params 全局闸。勘察反例证明“布局直接读取 + 参数原语词法闭包”不完备：
`\string` 隐式读取 escapechar，且 misc 64 的 PdfRandomSeed 不在 int_param_index；
临时移除参数比较、同时保持 delta 非空后，两例均错误复用旧输出（`\relax`/`!relax`、
123/456）。临时生产代码改动已还原，仅保留两把勘察回归锁；core 632、fmt/clippy
通过，完整收益锁、CF1/2/3 与布局/fuzz/TRIP/宏包门禁未做。按硬规则 7 不造提交；
先补 VM 隐式读取归因与特殊 misc 映射，再继续参数归因和镜像合并。见
[勘察战报](docs/archive/m5-stage6-blade26-params-attribution-2026-12-16.md)。

**阶段六第二十七刀（2026-12-16/17，参数槽级归因首片：白名单 escapechar/pdfrandomseed）**：
参数从整份比较拆为 `ChainDelta.param_changes`（`BTreeSet<ParamKey>`，白名单键）+
`param_global`（白名单外 → 保持全局失效）；`Params::changed_keys()` 55 字段全量解构
（新增字段编译期强制归因）。白名单 `ATTRIBUTED_PARAMS`：`Misc(64)`=`\pdfrandomseed`
（3 触名）+ `Misc(34)`=`\escapechar`（53 触名 = string_token 族 + `expand_to_string`/
`escape_char_str` 构串入口 `\showtokens`/`\special`/`\pdfliteral`/`\pdfsetmatrix`/
`\pdfximage`/`\mark`/`\marks` 族/`\halign`/`\valign`/`\shipout`/`\end`/`\output` +
tracing 族 14 名）。闸：core `cache_reject_reason_inner` 与 layout `reuse_verdict`/
`output_reuse_verdict` 加 `param_global` + `reads_touch_param_changes` 读/写闭包；
`SideEffects::matches_live` 用 `Params::equal_except_attributed`（唯一忽略面）；
`seed_params_for_injection`/`restore_side_effects` 改 `mirror_snapshot = verdict == Synced`
回写（DepsCleared 保留活参数）；core 加「出错段闸」（参数变化时 `error` 段重算）与
`tracing_esc_active` 闸（`Misc(34)` 变化 + misc 3/4/5 任一侧 >0 → 全局失效，tracing
赋值/恢复行经 `esc()` 隐式读 escapechar）。**Codex 只读 review 判「需先修」**（2 项 P1：
tracing 隐式读、`expand_to_string` 入口漏项）→ 主控按阻塞清单补齐并加 4 把 core 锁 +
1 把 layout 锁（`special` 载荷节点、`showtokens` 转录、tracing 转录）；反事实亲跑
（禁 tracing 闸 → 该锁红）后还原。收益：33 段文档编辑白名单参数 `reused=31/executed=2`
（前 = `executed=32`），非白名单参数仍 `executed=32`。门禁：core 639 / layout 430、
fuzz quick 7 / deep 7（串行 165.46s）、clippy（排除 GUI）/ fmt / TRIP 177B+750B SHA /
宏包 13/13 全绿。见
[战报](docs/archive/m5-stage6-blade27-params-attribution-2026-12-17.md)。

**阶段六第二十八刀（2026-12-17，同步态复用边界刷新免整份捕获 + 回滚点借用）**：
`edit()` 回滚段 `bounds[start].rollback.layout` 由「整份克隆 + `restore_full` 内部再克隆」
改为分字段借用直接调 `restore_full`；`verdict == Synced` 复用后新增
`refresh_boundary_after_synced_reuse`——保留 `bounds[at].side`（`restore_side_effects(side,true)`
66 字段对称还原已证明活值==side），仅回写 `!restore_cached_marks` 分支的活 marks（`MarksSnapshot::write_into_side`
12 字段），回滚点仍按 `ROLLBACK_EVERY` 密度重建并覆盖旧值（缺失/残留回落完整捕获）；非 Synced
路径仍 `capture_boundary`。测试侧剖析扩 20 槽 + append 4 探针（全 `#[cfg(test)]`）。A/B 实测
（dev，169 段改正文）：增量 12.62→12.34–12.36 ms（14.5x→15.0–15.8x），`side boundary` 228µs→6µs、
`capture boundary` 1.66→1.19 ms，合计 ~5.6%；语义零变化。Codex 只读 review「可继续」无阻塞项。
门禁：core 639 / layout 430、fuzz quick 7 / deep 7（160.53s）、clippy / fmt / TRIP 177B+750B SHA /
宏包 13/13 全绿。见
[战报](docs/archive/m5-stage6-blade28-boundary-refresh-2026-12-17.md)。

**阶段六第二十九刀（2026-12-17，Synced/DepsCleared 复用边界统一原地刷新 + refresh 回归锁）**：
`refresh_boundary_after_synced_reuse` 推广为
`refresh_boundary_after_reuse(at, exp_hint, marks, keep_live_snapshot)`：Synced 行为同
第二十八刀；DepsCleared（`keep_live_snapshot=true`）在 `restore_side_effects(side,false)`
后把活 `params`/`insert_regs` 原地写回 `doc.side`（先读 builder 再借 `bounds`），同样
回写活 marks 并按 `ROLLBACK_EVERY` 密度重建回滚点；`OutputSynced` 仍 `capture_boundary`；
`live_marks_boundary` 两通道保存。测试侧线程隔离 `BOUNDARY_REFRESH_PROBE`（默认关闭，
开启时刷新后逐字段断言 `doc.side == 活 side_effects()`）+ 3 把回归锁（DepsCleared
刷新 / Synced marks 两分支 + 回滚点重建重放 / 白名单参数 DepsCleared 保留活值），
反事实（DepsCleared 回落 capture_boundary）2 红。场景 B 改宏体 `capture boundary`
3.24 ms/60 calls → 0、`boundary refresh` 2.40 ms/60 calls（回滚点 capture 并入）。
中间波折：Codex 实施轮以场景 A 实测证伪简报归因（场景 A 全为 Synced、0 DepsCleared）
后按止损条款停手，主控改锁场景并分相位后收口。Codex 只读 review「可继续」无阻塞项
（采纳非阻塞建议 1：边界 32 为密度边界文案修正）。门禁：core 639 / layout 433、
fuzz quick 7 / deep 7（160.04s）、clippy / fmt / TRIP 177B+750B SHA / 宏包 13/13 全绿。见
[战报](docs/archive/m5-stage6-blade29-boundary-refresh-deps-2026-12-17.md)。

**阶段六待办**（= M5 全部剩余项）：

1. ~~检查点捕获增量维护~~ → 首刀已落（InsertRegs CoW，加速比 4.3x/1.1x →
   5.2x/1.6x）；~~复用段 reinject 的页面装配重跑~~ → 第三刀已落（去三次行盒子树
   深拷贝，改正文 6.4x→7.9x）；~~结构性 owned 拷贝~~ → 第四刀已落（shipped 页面
   Rc 共享；`contrib.clone()` 实测无收益保留，见上）；~~eqtb 槽向量整份拷贝~~
   → 第七刀已落（Rc CoW，post 45.1→42.1µs）；~~runtime_digest params/lcc/ucc
   Debug 串与表循环~~ → 第八刀已落（迁精确比较，基准 A 5.8x）；~~font_loads
   Debug 串/name 表/math_fonts~~ → 第九刀已落（迁精确比较）。**余项**：
   digest 剩余成分（hyphenchars/skewchars 小表逐项哈希实测 ~ns 级、parshape /
   penalty_arrays / 流状态——mathcodes/delcodes 已由第十四刀迁出），
   与 record_post 恒真捕获；
2. **副作用边界** —— ~~`\output` 例程回放~~ → 第十三刀已落（中性同步段可复用，注入后按
   全量语义执行例程；LaTeX 编辑 11.96x，浮动区间 11.6–12.3x）；~~`\lastskip`/`\lastkern`/
   `\lastpenalty`/`\lastnodetype`/`\prevdepth` 尾部读取~~ → 第十六刀已落（入口 `TailReads`
   指纹判等，尾部读取合成文档 0.88x→2.11x）；~~marks 族读取（12 项）~~ →
   第十七刀已落（入口 marks 指纹判等，合成探针 0.85x→1.92x）；
   `\write` 流内容 → ~~第十九刀 `\immediate\write` 回滚重复行接缝~~（VFS 快照/还原锁死逐字节一致）；~~延迟 `\write` whatsit 重放~~ → 第二十刀形状 F 覆盖（pending token 列表在检查点内，随机编辑逐字节对拍绿）；~~`\parshape` 文档保守整篇重放~~ → 第二十二刀已解除（补齐对齐行贡献录制、正文词编辑恢复段复用）；~~`\input` VFS 注入随机编辑形状~~ → 第二十三刀形状 G 转正，读指纹判等恢复 `\input`/`\include` 段复用（其余外部 I/O 仍保守拒绝，外部 VFS 热更新不在 edit 契约）；
3. `Expand(source, snapshot)` **纯函数化**收尾；
4. 寄存器/参数**槽级归因**（消除偏差全局失效）：寄存器已由第二十五刀落地（dirty 键并集 `reg_changes` ∩ 读/写闭包；insert 布局镜像按「已用类 ∪ contrib 类」归因 + `Synced`/`DepsCleared` 播种还原口径）；参数已由第二十七刀落地**首片**（默认全局 + 白名单 `\pdfrandomseed`/`\escapechar`，`param_changes`/`param_global` 两维 + `tracing_esc_active` 与出错段闸；其余参数仍全局失效）；catcode/编码表/流等剩余 ValueState 仍全局失效，参数白名单扩片待做（每键须过 VM 隐式读审计+隐式输出锁）；
5. ~~**随机编辑模糊测试进 CI**~~ → 第十八刀已落（`tests/incr_fuzz.rs`：quick 24
   轮默认跑 + deep 300 轮 CI `--ignored`；首跑即抓出页号链镜像与 marks 页作用域
   两类接缝并当刀修复）；第十九刀扩到 5 种文档形状（B/C/D/E）；第二十刀加形状 F（延迟
   `\write`）与混合首段恢复；
6. `.aux`/`.toc` 增量；
7. 内存：现为 O(文档) 量级。

### M6 并行 🟡（M6-1 + M6-2 已落地）

段落级并行布局（rayon）、展开阶段并行（段边界 + 快照隔离 + 无跨段副作用）、
字体整形并行（为 M9 HarfBuzz 铺路）、确定性保证（每段独立快照、按段序合并）。
验收：8 核 ≥3x 且与单线程逐位一致。设计见 [RFC-5-parallel.md](RFC-5-parallel.md)。

**已落地（2026-10-15，投机执行原语 + 窗口调度器）**：

- **投机执行原语**（M6-1）：`Expander::fork_isolated`（`expand/checkpoint.rs`）——派生
  独立执行器（intern 克隆 + 完整检查点 + 哨兵 VFS + **私有字体表副本**，RFC-3 副作用
  隔离）；`NodeBuilder` 加投机标记（`typeset/mod.rs`：`SpecMode` 段首胶水延后烘焙、
  `spec_taint` 装配状态读取 taint、`is_shaped`/`interline_glue_node` 两路共用）。
- **窗口调度器**（M6-2）：`typeset/speculate.rs`——静态黑名单预过滤（`SPEC_BLACKLIST`，
  与运行时 taint 双保险）+ 发射/采纳/终止协议 + `SegSpecResult` 双重 neutral 判定。
  开关：`IncrementalTypesetter::set_speculative` 或 `NTEX_THREADS>1`；**默认关闭 =
  顺序路径零差异**（回退开关）。
- **一致性回归锁**：`typeset/speculate_tests.rs` 7 例——neutral / 非 neutral（窗口终止）/
  taint / `\output` 例程 / 合并段 / 投机缓存与 `edit` 兼容 / 真实 `latex.fmt` 文档；
  三路输出（页面节点流 + 页号链 + 字体表）+ 转录逐位一致。
- **实测投机面**：plain 合成文档 49 段执行 / **24 段采纳**（≈50%）；统计打点见
  `IncrementalStats::adopted` / `spec_rejected`。

**待办（按价值排序）**：

1. ✅ **`\output` 例程边界（2026-11-02 收口）**：机制 = 投机 fork 实例在 token
   边界跳过输出例程注入（`Expander::defer_output_injection` 旗标，默认 false
   顺序路径零差异），fork 只收集节点；例程由主实例采纳后在断页边界照常注入——
   例程副作用从不在投机实例内发生。`spec_window_open` 删 `output_routine` 条件，
   真实 LaTeX 文档测试收紧为 `adopted > 0` 断言（7/7 绿）。display-math（`$$`）
   段静态预过滤转顺序执行（fork 自旧窗口态会经 file-hook 宏递归）。
   全录 `docs/archive/m6-output-routine-speculation-2026-11-02.md`。
2. **真并行（M6-3）**：rayon 工作池 + 结果槽。前置是 `Send` 化改造：
   - `NodeBuilder.boxes`：`Rc<Vec<...>>` → `Arc<Vec<...>>`；
   - `Fonts::Tfm(Rc<RefCell<Vec<FontMetrics>>>)` → `Arc<Mutex<...>>`（波及
     `typeset/sink.rs` 等全部 `borrow()` 调用点与 wasm/studio 的字体注册点）；
   - `Box<dyn Vfs>` / `Box<dyn FontLoader>` / `Box<dyn TokenSink>` 加 `Send` 约束
     （另有 7 个 VFS 实现 + wasm `SharedMemVfs` 需逐一核）。
   当前 M6-2 的窗口内各段是**依次**投机（每段仍独立从 S0 出发，行为与真并行等价），
   故可先落地正确性，再换执行器。
3. **窗口宽度自适应 / Amdahl 实测（M6-4/M6-5）**：按段贡献长度定 W、采纳率上报、
   `make` 基准管路 + "并行 vs 单线程逐位 diff"进 CI。
4. **taint 面收窄**：现对 `lastbox`/`unskip`/`unpenalty`/`unkern`/`last*`/marks/
   `insertpenalties` 全量 taint（保守）；可细化到"仅当读取落点在窗口边界时才 taint"。

### M7 `.fmt` v2 ⬜

三层 fmt（状态快照 / 预编译字节码 / 预计算索引）、部分求值、项目级 fmt、
mmap 只读 + 页级 COW。**暂缓理由已消解**：M2 吞吐已量化（1.01x，结构性），
不再是"先量化再冲"的阻塞点。验收：`latex.ltx` 加载 <200ms、ctex 300 页冷编 <10s。

### M8 渲染 / 输出 🟢（主体可用）

已落地：

- **正式 PDF 后端**：`ntex-pdf` 直出（DVI 解析 + PDF 1.4 写出 + Type1/PFB 嵌入）；
  与 dvipdfmx 渲染一致（墨水比 1.02~1.04，差异为字体提示/抗锯齿）。
- **渲染后端**：`ntex-backend` —— `Backend` trait + 软光栅 + **vello 0.10 GPU 路径**
  （wgpu 29 无头纹理回读、area 亚像素 AA），共享 prims 遍历可差分；自研 PNG 导出。
- **排版调试 overlay**（盒边界/glue/kern/断点，独立通道不影响正常渲染）。
- **实时预览工作台** `ntex-studio`（eframe/egui-wgpu 0.35 + vello 表面渲染、TeX 高亮、
  250ms 防抖、缩放/平移/翻页、LaTeX/plain 自动切换、Log 转录面板）。
  **依赖硬约束：eframe 0.35 ↔ vello 0.10 恰共用 wgpu 29**（升 0.36 会分裂）。
- **WASM 端**：`ntex-wasm` B/C 档（`compile_document` + `render_page` 软光栅、
  真字形轮廓、中文 OTF 度量+轮廓双侧注入、LaTeX 资产包 `NTEXBND1`）。
- **Tauri 壳**：`ntex-tauri` 纯壳工作台，排版与渲染全在前端 WASM 内；PDF 导出按需
  fetch PFB 注入。
- **字形通道编码覆盖**（2026-09-24）：OT1 + OML/OMS/OMX 之外补 **EC「TC」TS1**
  （`glyphs.rs::ts1_to_unicode`，槽位锚定 `ts1enc.def`；EC 四位数尺寸名归一到 LM
  光学尺寸档）——LaTeX 的 `\text…` 符号与 `\thanks` 脚注标记走这批字体
  （现场：`tcrm1000`/`tcrm0700` 此前落方框）。C 档资产包随之补 `tcrm/tcti/tcbx/
  tcss/tctt` 度量（`assets/tfm`），studio 认领表与工作台前端名单由
  `ui_font_manifest_matches_rust_claim` 钉住同源；残差见
  [docs/KNOWN-SIMPLIFICATIONS.md](docs/KNOWN-SIMPLIFICATIONS.md) §5。

剩余：

- [ ] **L2 字节兼容**：简单文档对照 pdfTeX 逐字节 diff（关时间戳/元数据随机性）——
  TRIP/ETRIP 的逐字节口径也归在此。
- [ ] **预览三端增量接线**：`IncrementalTypesetter` 暴露到 wasm（JS 绑定）/ studio / tauri；
  编辑只重排受影响段，预览刷新 <50ms。前置 = M5 阶段六副作用边界。
- [ ] vello web 后端（wasm 目前只走软光栅）。
- [ ] **SyncTeX 源码映射**（点击跳转 / 错误波浪线）；基础是 RFC-1 side-table 位置信息，
  与 M1-13 错误定位联动。
- [ ] wasm C 档剩余：`plain.fmt` 与数学回归、缩放字号（受 `ntex-core` 字体名扫描既有 bug 拖累）。

### M9 生态冲刺 🟡

**依赖链（严格顺序）**：LaTeX 战役 → ① 英文全链通 → ② 字体子系统（TTF/OTF + HarfBuzz）
→ ③ 输入层 UTF-8 → ④ CJK 原语面（对齐 XeTeX/LuaTeX）→ ⑤ ctex/xeCJK 兼容 →
⑥ 中文 300 页端到端验收。**阶段 A 未出口前不启动中文工作**（避免双线作战）。

已落地（中文刀 1–5）：

| 刀 | 内容 | 状态 |
|---|---|---|
| 1 | `\char` 上界按字体判定 + OTF 度量直映通道 | ✅ |
| 2 | `\utfinputmode`（misc 65）UTF-8 直写通路，默认 bytes 零改动 | ✅ |
| 3 | 宿主端端到端（Tauri/WASM）：内嵌 TFM 48 件 + OTF 度量缝 + 引擎级 UTF-8 开关 + `\fam\bffam` 误判修复 | ✅ |
| 5 | `\cjkbreakmode`（misc 66）CJK 字间断点 + 禁则；中西文交界断点 + `\lefthyphenmin`/`\righthyphenmin` | ✅（XeTeX 对照 oracle + `cmp` 逐字节零回归） |
| 4 | 中文粗体/斜体：FandolSong-Bold / FandolHei / FandolKai 三款全链路（OTF 度量 → Type0 嵌入 → CFF 子集化）；`\bfseries`→粗宋、`\itshape`→楷体由**宏包层伴随字体桥**承接（见 `samples/demo-cjk3.tex`） | ✅（引擎零改动；引擎级 family fallback 未做，见 KNOWN-SIMPLIFICATIONS §5） |

**宏包管理（`ntex-pkg`，2026-09-19 新建）**：边界见 §6.2 第 8/9 条。已落地**解析层 + 契约层 + 取料层 ①②**——
`tlpdb.rs`（TLPDB 状态机解析 + `by_basename`/`by_path` 反查 + TDS 优先级 + `RELOC/` 归一）、`resolve.rs`
（`\usepackage`/`\documentclass`→包解析 + 依赖闭包 BFS）、`lock.rs`（`ntex.lock` 确定性编解码 + 漂移 `diff`）、
`cache.rs`（内容寻址缓存布局 + 名字安全 + **真实 SHA-512 字节哈希**）、
`source.rs`（`PackageSource` trait + ① 本地 TeX Live 树源）、
`tlnet.rs`（② tlnet 镜像：URL 由 `revision` 钉死 + 下载后 SHA-512 校验 + 容器按 `runfiles` 裁剪）、
`vendor.rs`（闭包物化成 TDS 子树；四态逐字节比对，源缺失显式报错并阻塞收敛）、
CLI `ntex-pkg`（`index`/`provide`/`resolve`/`lock`/`check`/`local`/**`vendor`**/**`fetch`**）。
取料层 ③ CTAN / ④ 离线归档仍为**显式未实现插口**（不静默降级）。
验收：解析层真实 TLPDB + `kpsewhich` oracle 9/9；② 协议层离线假边缘全覆盖 + 真实镜像端到端（见待办项）。

剩余清单：

- [ ] ~~中文粗体/斜体（刀 4）~~ ✅（2026-10-01，见上表；遗留引擎级 family fallback 与 FandolHei-Bold，见 KNOWN-SIMPLIFICATIONS §5）；`\catcode` >255 赋值扩展（A5 全量收口）
- [ ] ~~CJK 标点挤压~~ ✅（M9 中文刀 6，2026-10-01：`\cjkbreakmode` 挤压面——行尾闭标点让半格/连续闭标点压半格/汉字邻接源内空格吞掉；zh-paper gap 方差 −95%、最大 5.86→0.62pt，见 KNOWN-SIMPLIFICATIONS §5；遗留行首开括号挤压与 PunctStyle 可配置）；HarfBuzz 整形与整形缓存、**CJK 整形捷径**（无复杂特性时跳过 HarfBuzz 直读 hmtx，目标 5~10x）
- [ ] ctex/xeCJK 宏兼容（从 xeCJK 最小子集起步）；OpenType fontspec 路径
- [ ] **ctexart mark 页眉泄漏（2026-11-03 WIP）**：已定位为 mark 扫描后把 token 列表压成 String、查询再重造普通字符；token 保真改动使 3 行 `ctex-mark` 零错且文本层与 xelatex 实测同构。`ctexart-zh` 仍被独立的 `\MakeUppercase`×CJK active UTF-8 展开失败阻断（6 错、无页），故未提交。诊断和原始输出见 [战报](docs/archive/ctexart-mark-leak-2026-11-03.md)。
- [ ] 宏包 CI 回归集：geometry / amsmath / hyperref / biblatex / tikz / ctex
- [x] **宏包管理·解析/契约层**（2026-09-19，`ntex-pkg` crate，§6.2 第 8/9 条落地）：
  TLPDB 解析 + 文件反查索引 + `\usepackage`/`\documentclass`→包解析 + 依赖闭包 +
  `ntex.lock` 确定性契约（包名 + revision + sha512）+ 内容寻址缓存 + 可插拔取料源链
  （① 本地 TeX Live 树已实现）。**解析层验收**：真实 TLPDB（2024basic，346 记录）+
  `kpsewhich` 路径 oracle **9/9 一致**；73 单测 + `make check` 全绿。简化登记见
  [docs/KNOWN-SIMPLIFICATIONS.md §9](docs/KNOWN-SIMPLIFICATIONS.md)。
- [x] **宏包管理·取料层 ② + 资产物化**（2026-09-19，同日第二刀）：
  `tlnet.rs`（② tlnet 镜像：`<仓库>/archive/<包>.r<rev>.tar.xz` 由 revision 钉死、按 TLPDB
  `containerchecksum` 做**真实 SHA-512 字节校验**、容器条目按 `runfiles` 裁剪 + `RELOC/`→`texmf-dist/`
  重定位）+ `vendor.rs`（闭包 → TDS 子树物化，四态 `Add`/`Differ`/`Identical`/`SourceMissing`
  逐字节比对，源缺失**显式报告并阻塞收敛**）+ `Vfs::create_dir_all`（宿主侧建目录能力，默认
  no-op 不破平坦后端）+ `tlpdb.rs::install_rel_path`（已安装树与缓存树共用一条路径映射）+
  `tds_rank` 修为**先归一后判档** + CLI `vendor` / `fetch`。
  **验收**：`make check` 全绿（ntex-pkg **92** 单测）；真实镜像端到端（阿里云 CTAN 镜像 + 真实
  TL2026 TLPDB 20.7MB）：`fetch infwarerr` → 1 容器 1 文件 8.2KB（SHA-512 通过）；`fetch
  --documentclass article` → `latex.r79618` 171 文件 2.7MB；`vendor --write --lock` → 目标树
  171 文件、复跑**一致 171 / 新增 0**（幂等）；`resolve --documentclass article` 选定稳定版
  `latex` 而非 `latex-base-dev`（`tds_rank` 修复在真实库生效）。刻意简化（宿主 `curl`/`tar`
  当边缘、无 GPG 验签、无断点续传、缓存布局两套）见
  [docs/KNOWN-SIMPLIFICATIONS.md §9](docs/KNOWN-SIMPLIFICATIONS.md)。
  **2026-09-25 补充**：`assets/tex-minimal` 对该闭包的缺口（新增 116 · 需刷新 7，当日曾登记
  为待产品决策）已按 `\documentclass{book}` 需求落盘补齐——`fetch --documentclass book`
  （同解析到 `latex.r79618`）→ `vendor --write --lock`，仓库根新增 `ntex.lock`（包 latex
  r79618），复跑幂等（一致 171 / 新增 0）；`book.cls` + `bk10|11|12.clo` 随闭包入库，
  `\documentclass{book}` + `\chapter` 文档经 `ntex-dvi` 端到端编译通过（1 页 DVI）。
- [ ] **宏包管理·取料与接线（余项）**：取料层 ③ CTAN / ④ 离线归档 + GPG detached 验签 +
  `\usepackage` 缺包即报（MiKTeX 式一条命令补）↔ 引擎接线，目标机零 TeX Live
- [ ] 引擎身份模拟（`\pdftexversion` 等）
- [ ] **MCP server / AI 工具链**（stdio JSON-RPC，复用 `Typesetter` 库接口 + `MemVfs`）：
  ① tex→PDF（已可起步）② 宏展开/诊断（随错误模型收尾）③ 会话式增量编译（依赖 M5）；
  安全基线 = RFC-3 副作用隔离。验收：`tex→PDF` 经 stdio 端到端可调用。

---

## 3. 北极星：Markdown 级编辑体验（2026-09-06 立项）

**产品总纲**：编辑 LaTeX 像 Markdown 一样简单和高性能。四个用户可感知指标：

| 指标 | Markdown 基线 | NTex 现状（更新至 2026-09-19） | 差距清单（条目引用） |
|---|---|---|---|
| ① 什么文档都能排 | 任意文本即开即排 | plain TeX 子集；`\documentclass` 未通 | LaTeX 战役（§0.1）；`\halign` 精化 / `\insert` / 数学矩阵（§5 P1） |
| ② 打开快（冷启动） | ~0ms | plain 毫秒级；latex.ltx 未加载，`.fmt` v1 不含字体表 | M7 `.fmt` v2（§2 M7）；字体按需备料 + 项目级缓存 |
| ③ 改字快（增量） | 全文重排无感（<16ms） | 改正文 7.9x / 改宏体 ~1.2x / LaTeX `\output` 文档 8x 级（release 8.1–8.7x，dev 11–12x；目标 100x）；预览端仍是 250ms 防抖全量重排 | M5 阶段六全部（§2 M5）；预览三端接线（§2 M8）；M6 并行 |
| ④ 出错不糊 + 零安装 | 语法错误不挡渲染；零环境依赖 | 单点错误终止全文档；目标机需 TeX Live 备料 | M1-13 错误恢复（§5 P0）；SyncTeX（§2 M8）；panic 审计；宏包管理（§2 M9） |

**关键路径**：

```
正确性闭环（指标①④）：LaTeX 战役 + M1-13 错误恢复
  → 增量可见（指标③）：预览三端接 IncrementalTypesetter + 随机编辑 fuzz 进 CI
  → 增量冲高 + 冷启动（指标②③）：M5 阶段六 → 100x；M7 .fmt v2 → <200ms
  → 放大 + 生态（指标②④）：M6 并行；M9（UTF-8/字体/宏包管理/MCP）
```

**验收画像**（四指标齐备即达成）：`\documentclass{article}` 文档打开 <200ms；
改 1 字重排 <50ms 且预览无感刷新；表格/脚注/数学/主流宏包文档全链可排；
任意错误不中断渲染且定位到源码行、目标机零 TeX Live。

---

## 4. 性能 backlog（2026-08-22 评审）

> 不引入新功能，属既定里程碑补课。

**P0 —— ✅ 全部完成**

- 工作区 `[profile.release]`：`lto = "thin"` / `codegen-units = 1` / `panic = "abort"`
  （已确认全库无 `catch_unwind`、无 `unsafe`）—— `80022b4`
- 字节码执行器走 u64 原始字（RFC-4 设计落地）：`Bytecode.code: Arc<[u64]>`，
  `fetch()` 按 `word >> 60` 分发，热路径零解包 —— `80022b4`

**P1 —— 部分完成**

- ✅ 热路径消分配（2026-08-23 / 09-03）：`process_token` 按引用 match（SlotAction 两阶段）、
  `InputFrame::MacroArg` 复用实参 Arc、单 token 回推内联槽（`InputFrame::One`）。
- ✅ 火焰图附带修复：`error_context` 行定位改 `line_starts` 二分（原 O(pos) 全文扫描 +
  整行 UTF-8 转换，长样张 O(n²)，是吞吐被压到 3.1 万 token/s 的主因）；诊断开关进程级
  缓存；看门狗检查由每步改每 64 步。**展开吞吐 +61%，469ms / 42.6 万调用/s 入库。**
- [ ] `call_macro` 实参 `Vec<TokenArray>` → SmallVec（需新依赖，预估收益 <5%）
- [ ] **panic 审计 + fuzz**：生产路径 unwrap/expect（input.rs 10 / ntex-format 15 /
  ntex-io 6 等）改 `Error`，与 M1-13 联动。
  fuzz 目标已建（`ntex-layout/tests/fuzz.rs`，quick 2k 轮入 CI、深 5k 轮 `--ignored`），
  **已修两处违约**（`\the\meaning`/`\the\jobname` 自递归栈溢出；垂直模式行内数学后 `\par`
  空列表 panic），深 fuzz 2 万轮零 panic。

**P2 —— 工程化闭环**

- ✅ CI 门禁（`.github/workflows/ci.yml`）：门禁 job（fmt + clippy `-D warnings` +
  `cargo test --workspace` 含 fuzz quick + stub 冒烟）+ 观测 job（`continue-on-error`，
  真引擎 TRIP/ETRIP/diff/bench + 深 fuzz）；全绿后去掉 `continue-on-error` 转硬门禁。
- [ ] `make bench` 补 `--release`（现为 debug + stub，数字无参考价值）
- [ ] nightly perf job：release 跑真驱动基准，对照入库基线，吞吐降 >15% 即失败
- [ ] token 级微基准引入 divan

**测试纪律提醒**：`[profile.release]` 开 `panic = "abort"` + `lto`，
**`cargo test --release` 会失败** —— 测试一律用默认 dev profile（CI 亦如此）。

---

## 5. 待办汇总

> 全仓唯一待办清单。技术债明细（文件:行）见
> [docs/KNOWN-SIMPLIFICATIONS.md](docs/KNOWN-SIMPLIFICATIONS.md)。

### P0 —— 战役关键路径

- [ ] **P0 刷新（2026-10-02）**：~~latex.ltx 88.4% 主墙根因~~ ✅ 已越（发行 fmt 全链可用，
      `\documentclass` 最小闭环已通，见 §0.1）；余 P0 重排：
- [ ] **`\read` 未开流恢复臂**（testpage 卡死点；pdfTeX 报错可恢复，现 fatal）
- [ ] **NFSS 长尾**：`\ifdim` size range 解析 / `try@simples`（sample2e
      `Missing number, treated as zero` ×2 同源）；
      `preload.ltx` l.47 `\DeclarePreloadSizes` / `\SetMathAlphabet` fontmath 链
      （initex 逐行口径下仍登记，发行 fmt 路径已绕过）
- [ ] **M1-13 错误恢复通用机制**：`back_input` / 插入恢复 token / `\errhelp` ——
      影响**所有报错原语**的"报错后继续"路径；TRIP 卡点根因；契约级（任意畸形输入不 panic）
      **🟡 首刀落地（0f271ee，2026-10-09）**：fetch() 向扫描语境暴露 Source EOF；
      定界参数 EOF → `File ended while scanning use of \<name>` + 插 `\par` +
      废弃坏宏调用 + 父输入继续；`Incomplete \iffalse` EOF 补 `\fi`。
      Transformer 实测 48957B 出页（基线 49245B）。
      **✅ 刀C（c0849ed，2026-10-10）**：`\errhelp` 消费链（interaction 门控 +
      组作用域）+ `\errmessage`/`\message` 实参展开吞错修复（undefined cs 在扫描位
      正常报错不断链）+ error_anchor 跨扫描污染修复（err1 场景 l.5→l.2，与 GT 同构）。
      ntex-core 508 绿含回归锁 2 把。余：`\write` 展开层静默丢弃独立评估、
      half_error_line 32 vs TL2026 50（预存常量分歧）、errorstopmode 停等。
- [ ] **amsmath 后续**：pmatrix `\left(`/`\right)` 垂直模式恢复分歧（NTex 报
      can't use in vertical mode 丢括号 vs GT Missing $ 保留括号——计数同构字形
      分歧，刀A 遗留①，2026-10-10 登记）；输入栈超限消息非 GT 逐字（fetch 护栏
      先于 call_macro 触发，刀A 遗留②）。amsmath 载入本体已 0 错（10b88fb 刀A：
      调用点 collapse_tail_conditionals_for_macro_call 偷走定界实参数据 `\fi`）。
- [ ] **ETRIP semantic diff 与错误块抽查**（旧基线 −3051/+2352）；TRIP semantic diff
      与 16 页逐字对齐已由 R17 降为长期观测，不再占主线门禁。
      **🟡 语义收口五连（刀J~N，2026-10-11）**：`\the parshape` 内部量臂 + TRIP pass2 fatal 三连（`b0913c6`）、
      `\end` 救济语义（`e207209`）、halign preamble 展开臂 `get_preamble_token`（`a331a66`）、
      `\message` 恢复边界（`5179b89`）、`\let` 别名原语两阶段执行语义（`f46432d`）
      → **TRIP endgame 打通**；semantic diff 数字待复测刷新。
- [ ] ~~`\documentclass` / article.cls → 结构宏 → 真 LaTeX 版面 PDF~~ ✅ 最小闭环已通
      （small2e 0 错 / transformer 18 页与基线一致，2026-10-02 主控实测）；
      余项转宏包生态闭包（§2 M9）

### P1 —— LaTeX 前置能力（撞上即做）

- [ ] `\halign`/`\valign` 精化剩余刀（刀 0 对拍仪器 / 刀 2 preamble 宏展开通路 + S3–S7；
      刀 1/3 已落：`\everycr` 两点注入、align_peek 入口复位、to/spread 摊派）
- [ ] `\insert` **体排版化**：第三十刀已让 insert 体参与断页计账（`\count/\dimen/\skip`
      三联寄存器）并可在输出例程中 `\unvbox\footins` 回流；plain `\footnote*{...}` 最小
      DVI 对拍 1 页通过。余：长脚注 split/holdover 与 `\insertpenalties`。
- [ ] 数学矩阵（`\matrix`/`\eqalign`）—— 勘察结论：无独立引擎战役，
      本体是宏层 + `\halign` 地基，引擎增量仅 `\vcenter` 数学包装验证 +
      `Improper \halign inside $$'s` 检查 + Align 产物盒交 `MathAtom::Box`
- [ ] **P1 长脚注余项**：`\vsplit` marks 拆分（`splitfirstmarks` 等现返回空）与
      `\insertpenalties`。**✅ split 基础面已通（刀B，1f26809，2026-10-10）**：
      长脚注超页样张 0 错 2 页、脚注落第 1 页底（PDF 文本层与 GT 同构）；
      真根因 = `\vfootnote` 通路两扫描缺陷（非 insert 拆分臂缺失——GT 在该
      样张下同样不走 split）。ntex-layout 266 绿。
- [ ] `\output` 例程消费判定改显式 `\shipout\box255`（现为 count 启发式）
- [ ] `\scriptfont` 接真实字体
- [ ] `\catcode` >255 赋值扩展（Unicode catcode 表，A5 全量）+ `\catcode"XXXX=13` 预读时序粘连
- [ ] `.fmt` 快照 misc 数组扩容的版本兼容（MISC_INTS 65→66→67 已两次扩容）

### P1 —— 工程

- [ ] panic 审计（见 §4 P1）
- [ ] 基准进 CI（`make bench --release`、nightly perf job、divan 微基准）
- [ ] M5 阶段六（7 项，见 §2 M5）
- [ ] 预览三端增量接线 + 随机编辑 fuzz 进 CI
- [ ] SyncTeX 源码映射

### P2 —— 未来里程碑

- [ ] M6 并行（`\output` 例程边界 → 真并行 `Send` 化，见 §2 M6）／ M7 `.fmt` v2 ／ M9 生态清单（见 §2 M9）

---

## 6. 关键决策与风险

### 6.1 已拍板

1. **Token = 8B tagged union**；源码位置走独立 side-table，不进 token。
2. **控制序列 token 只含 csid**，定义一律查 eqtb 槽
   （`Undefined / Macro{version,def} / Primitive / Register / RegisterIndex / Alias`）。
3. **宏体 = 连续不可变 TokenArray + 字节码双表示**；InternTable 线性化，csid = u32 下标，
   `.fmt` mmap 后零字符串查找。
4. **VM 保持纯 token 级**：排版事件经 `TokenSink` 单向流出，VM 不依赖布局 crate。
5. **副作用隔离**：`\write` 延迟到 shipout 边界提交，`\write18` 拒绝，读写流走 `ntex-io` VFS。
6. **输出端两段式**：临时 Helvetica 切片先行已下线，`ntex-pdf` 已改造为正式 DVI → PDF 后端。
7. **渲染后端选型 vello**（2026-09-05，原 Skia）：纯 Rust/wgpu 栈、WASM 同构、免 C++ 绑定。
8. **L1 优先于 L2 兼容**：先语义/折行一致（M4），字节级一致推迟到 M8。
9. **字节码成为默认执行路径**，解释器退为调试工具，双轨等价测试保留至 M7。
10. **CJK 口径**：`\char` 上界按当前字体判定；`\utfinputmode` 默认关（保 TRIP/ETRIP 字节口径）；
    `\cjkbreakmode` 默认关（禁用断点才改折行结果）。
11. **TRIP/ETRIP 逐字节口径降级**（2026-09-03）：验收改为 semantic diff 归零 + 错误块抽查，
    逐字节对齐记 M8 L2 观测项。

### 6.2 待拍板

1. **RFC-1 开放问题 Q2~Q4**：保留位用途 / 内部标记拆分类 / InternTable CoW 粒度。
2. **字节码 vs JIT**：JIT 作 M9 之后的可选加速，不进主线。
3. **RFC-2 是否成文**：不可变状态模型已由 M5 落地，独立 RFC 文档是否补。
4. **CJK 捷径的兼容边界**：跳过 HarfBuzz 的判定条件须保守（M9 单独评审）。
5. **ctex 兼容范围**：先 xeCJK 最小子集，不一步到位全量。
6. **数学输出**：先保 DVI/PDF 逐位一致，MathML 为可选（不阻塞主线）。
7. **MCP 工具形态优先级**：① 排版渲染 → ② 宏展开/诊断 → ③ 会话式增量编译。
8. **资产内置边界**（2026-09-19 讨论，**建议**待拍板——勿全量内置 TeX Live 体量宏包：
   TL2026 scheme-full 无文档 4312MB，现内置 823 条 ≈11.7MB）。建议分三层：
   **T0 引导层**静态内置（预算 ≤50MB，判据「没有它就排不出任何文档」）；
   **T1 精选层**按需落本地缓存（判据「引擎语义面已验证 **且** 已进宏包 CI 回归集」，**内置名单 ≡ 回归名单**）；
   **T2 全量可用层**从不内置（= M9 宏包管理 + M7 项目级 fmt）。必配项：缺包即报 + 一条命令补（MiKTeX 式）。
   离线段仅在离线/内网场景需要，且应为 opt-in 的 medium 级镜像包，非全量。
9. **按需补包的取料源边界**（同日讨论，**建议**待拍板——CTAN 只作回落源，不作接口）：
   对外契约 = 版本化仓库 + lock（包名 + revision + sha512），不等于直连 CTAN。
   **解析层只认 tlpdb**（CTAN 的 `FILES.byname` 无校验和 / 无依赖图 / 无版本号，不能作解析依据）。
   **取料层四源可插拔**：① 本地已有 TeX Live 树（零下载，搜索链已含）→ ② tlnet 镜像（SHA-512 + GPG 签名 +
   revision）→ ③ CTAN `install/**.tds.zip`（TDS 单包；回落场景：tlnet 不可达 / TL 未收录 / 需旧版本）→
   ④ 离线归档包（内网 opt-in）。**禁止**在 `\input`/`\usepackage` 失败时隐式自动联网
   （违反可复现性、安全与证据口径三条）。多镜像 + 离线回落是既有事实要求——本仓库已发生过
   「CTAN 主站与清华镜像被网络策略拦截」（见 assets/tex-minimal/README.md）。
   **落地进度（2026-09-19）**：① 与 ② 已实现（② 的 GPG 验签**未做**，只做 SHA-512 容器校验；
   且 `HostContainerIo` 把 HTTP/TLS/xz 交给宿主 `curl`/`tar`）→ 见 KNOWN-SIMPLIFICATIONS §9；
   ③ ④ 仍为显式未实现插口。

### 6.3 风险与关卡

| 风险 | 关卡（Gate） | 触发时动作 |
|---|---|---|
| TRIP 长期不绿 | M1 结束必须全绿 | 冻结新增功能，只修语义 |
| 字节码与解释器不一致 | M2 双轨 diff 测试 | 禁用字节码路径，回溯 IR 设计 |
| 增量缓存出错（副作用漏追踪） | M5 增量-vs-全量模糊 diff 常驻 CI | 修复依赖登记，不回退功能 |
| 并行破坏确定性 | M6 输出逐位 diff | 收窄并行边界（只并布局/整形） |
| ctex 兼容工作量失控 | M9 按 xeCJK 子集分阶段验收 | 缩减目标宏包范围，先保 ctex 常用 |
| 冷编基准不达标 | M7 验收 | 优先级：深 `.fmt` > CJK 捷径 > 多核 |
| 仪器失真误导定位 | 改诊断原语后必跑 `make instrument-check` | 见 docs/tooling-trust.md 九次事故登记 |

---

## 7. 溯源

| 归档文档（docs/archive/） | 内容 | 冻结日期 |
|---|---|---|
| `plan-full-2026-09-19.md` | 本文件重构前的全文（含各里程碑逐项实施步骤与战报） | 2026-09-19 |
| `ETRIP-primitives.md` | ETRIP 原语逐条状态（A/B/C 组 + M4 基线） | 2026-09-18 |
| `latex-feasibility.md` | LaTeX 战役活文档全文（A0 阻塞点 + A1.* 逐刀 ~30 节） | 2026-09-19 |
| `latex-feasibility-full-2026-09-11.md` | 更早的 §8–§37 逐刀记录全文 | 2026-09-11 |
| `latex-feasibility-relay28b.md` | 第二十八刀接力简报（IPN×256 根因） | 2026-09-06 |
| `expl3-real-scoreboard.md` | expl3 真实跑分与逐刀（第一~二十五刀） | 2026-09-19 |
| `expl3-lvt-scoreboard.md` | l3kernel 官方套件跑分与载入终点复测 | 2026-09-19 |
| `expl3-real-workload.md` | expl3 真实工作量评估（187 例分母辨析） | 2026-09-11 |
| `plain-format-survey.md` | 格式预载可行性勘察（G0–G3 记录） | 2026-09-11 |
| `output-routine-survey.md` | 输出例程勘察（刀 1–5 记录） | 2026-09-11 |
| `halign-survey.md` | `\halign`/数学矩阵战役前置勘察（含 S1–S7 刀序） | 2026-09-07 |
| `trip-missing-primitives.md` | TRIP 缺原语清单（124 → ~10） | 2026-08-28 |
| `primitive-correctness-checktable.md` | 原语语义正确性四层防线盘点 | 2026-09-05 |
| `corpus-probe-2026-09-19.md` | corpus 探针实录（2/8 PASS 原始记录） | 2026-09-19 |
| `REVIEW-2026-08-23.md` | 代码审查（A 正确性 / B 性能 / C 工程 / D 简化点 / F 路线图） | 2026-09-19 |
| `schema-dump.txt` | 早期方案摘要草稿（内容已并入 idea.md / README） | 2026-09-19 |
