# NTex 最小 TeX 发行闭包

本目录是第二十四刀加入的自包含发行资产，目标是在新机器只安装 NTex、没有
TinyTeX/TeX Live/kpsewhich 的情况下，仍能跑通常见 `\documentclass{article}` /
`\documentclass{book}`（含 `\chapter`，2026-09-25 起）文档。

## 来源

- TeX 树来源：TinyTeX TeX Live 2026，路径为 `~/.TinyTeX/texmf-dist/tex/`。
- 基础闭包来源：`/tmp/ntex-minimal/tex/latex/base/`，由主控按
  `/tmp/clean-{a,c,d,f}.log` 的逐文件 not-found 链推导。
- 字体度量：`assets/tfm/`，**2026-09-18 由 48 件补齐到 643 件（≈1.5MB，含 `ec/`
  子目录）**——原来那 48 件只够 plain 默认字体块，`\documentclass{article}` 拉起的
  `cmbx12`/`cmr17`/`cmti12` 等 LaTeX 字号族全部 not-found。48 件那批同时内嵌在
  `crates/ntex-wasm/fonts/`（wasm 内嵌副本，见 `crates/ntex-wasm/README.md`）。
- 分发 fmt：`assets/fmt/latex.fmt`（6,502,563 字节，2026-09-18 由
  `cargo run -p ntex-dvi -- --generate-fmt` **真生成**）；
  `assets/fmt/ltxinit.tex` 是进阶用户重新 dump 的输入。

> **警告（2026-09-18 踩过）——fmt 只能真生成，不许"改文件头"。**
> `ntex-format` 的 codec 版本号只是文件头里一个整数，改它能骗过读取时的版本检查，
> 但体内的字节布局（InternTable / eqtb 槽 / TokenArray 偏移）已经变了，载入时
> 必然 `failed to fill whole buffer`。仓库里曾有过一个这样"转换"来的 `latex.fmt`
> （由 `/tmp/fp11/latex6-v2.fmt` 改头而来），后果是 Tauri 工作台 LaTeX 通道整体
> 报废、只能回落 plain 子集，表现为"LaTeX 源码被当成正文排版"。引擎语义或
> `ntex-format` codec 变更后，一律按文末「更新方法」重新生成。

## 内容

基础闭包**由 `ntex-pkg vendor` 按依赖闭包全量物化**（不再手抄）。2026-09-25 起闭包
以 TL 包 `latex`（`latex.r79618`，171 个运行面文件）为锚，`book.cls`/`bk10|11|12.clo`
随闭包一并入库；精确文件清单与版本由仓库根 [`ntex.lock`](../../ntex.lock) 钉死，
逐文件名单随时可用下面命令重生成：

```bash
find tex/latex/base -type f | sort
```

常用 article 文档补齐目录：

```text
tex/latex/tools/
tex/latex/graphics/
tex/latex/xcolor/
tex/latex/url/
tex/latex/geometry/
tex/latex/l3kernel/
tex/latex/booktabs/       ← 2026-10-03 新增：三线表（booktabs.sty）
tex/latex/multirow/       ← 2026-10-03 新增：跨行单元格（multirow.sty）
tex/latex/misc/          ← 2026-09-18 新增：lingmacros.sty + tree-dvips.sty
tex/generic/iftex/
tex/generic/infwarerr/
tex/generic/ltxcmds/
tex/generic/pdftexcmds/
tex/generic/atbegshi/
```

`tex/latex/misc/` 的两个宏包服务于语言学示例文档（如仓库 `samples/latex-sample2e-slim.tex` 的
`\enumsentence`/`\shortex`/`\node`），取自 CTAN
`/macros/latex209/contrib/trees/tree-dvips`（阿里云镜像；CTAN 主站与清华镜像
被本机网络策略拦截时改走它）。tree-dvips 是 LaTeX209 风格、依赖 dvips
`\special` 画树线——ntex 引擎把 `\special` 当 whatsit 节点吞掉，故树形连线
不可视、文本结构完好。

当前 TeX 运行树共 3,996 个文件、53.6MB；TFM 度量仍为 643 件、约 1.5MB
（`assets/tfm/` 顶层 78 件 + `ec/` 子目录 565 件）。入包时按**主名去重**
（`tex/latex/base/` 与 `tex/latex/l3kernel/` 有同名副本如 `expl3-code.tex`，wasm 侧
`MemVfs` 按键覆盖），入包精确条数随闭包演进而变，以打包端实测为准。
完整文件清单可用：

```bash
find assets/tex-minimal -type f | sort
```

### blindtext 运行资产

`tex/latex/blindtext/blindtext.sty` 来自 TeX Live tlnet 的 `blindtext.r77682`
（上游 [CTAN blindtext](https://ctan.org/pkg/blindtext)，LPPL），保持上游文件原样。
容器 SHA-512 与 revision 已由 `ntex-pkg fetch` 校验，并写入根 `ntex.lock`；
运行依赖 `xspace.sty` 已包含于 `tex/latex/tools/`。补件流程：

```bash
ntex-pkg fetch <tlpdb> https://mirrors.aliyun.com/CTAN/systems/texlive/tlnet /tmp/tl-cache blindtext
ntex-pkg vendor <tlpdb> /tmp/tl-cache assets/tex-minimal --write blindtext
```

最小格式的 `tex/latex/base/hyphen.cfg` 加载 US English 断字表，并声明
`\languagename=english` 与 `\l@english=0`，使查询默认语言的宏包可直接使用。
这两项属于格式初始化；修改后需真实重生成 `assets/fmt/latex.fmt`。

### 常用宏文件集

默认入口在 [`default-packages.json`](default-packages.json)：27 个宏包入口及
`beamer` / `ctexart` / `standalone` 三个文档类。覆盖 amsthm、mathtools、siunitx、
enumitem、fancyhdr、titlesec、setspace、parskip、float、caption/subcaption、
makecell、tabularray、hyperref、cleveref、natbib、biblatex、listings、fancyvrb、
minted、TikZ/PGFPlots、ctex、xeCJK、babel、fontspec、unicode-math。

取料仍由 `ntex-pkg` 的 TLPDB 解析和 SHA-512 校验完成。根 `ntex.lock` 固定上游
容器身份（包括完整 TeX Live 依赖图），[`runtime-assets.tsv`](runtime-assets.tsv)
固定实际发行路径及 SHA-256；[`runtime-licenses.tsv`](runtime-licenses.tsv)
记录上游包许可标识与 CTAN 来源。上游文件头保持原样。

发行范围是依赖闭包的 `tex/**` 运行树，排除 `*-dev` 开发格式，不分发外部引擎、
原生安装程序及字体集合。既有字体资产与 `latex.fmt` 继续使用原版本；15 个既有
l3kernel/backend 文件与本次上游不同，以 `preserved` 策略保留并同时登记两份哈希；
`tex/latex/graphics-cfg/graphics.cfg` 是发行定制（NTex 固定 `pdftex.def`、中和
ctexbackend 注入的 dvipdfmx，commit `fdee2cb`），同样以 `preserved` 登记
（`source_sha256` = 上游原件、`shipped_sha256` = 发行件）。其他文件为 `upstream`，
与已校验容器中的内容一致。不要直接 vendor 覆盖发行树。

校验及恢复：

```bash
make assets-check
# 如已从精确版本的容器 vendor 出暂存树，按清单恢复（校验完成才写入）：
python3 scripts/check-default-tex-assets.py --restore-from /tmp/vendor-tree
# 实际 Tauri 打包也应覆盖清单中的全部入口：
target/debug/ntex-tauri --dump-bundle /tmp/latex.bundle
python3 scripts/check-default-tex-assets.py --bundle /tmp/latex.bundle
```

首次取料/暂存时，把 manifest 的 `packages` 作为 ntex-pkg 的包参数，把
`documentclasses` 逐个转换成 `--documentclass NAME`；`fetch` 后对同一组需求运行
`vendor --write` 到独立暂存目录。TLPDB 必须与 manifest 中的 SHA-256 对应，锁文件
也须通过 `ntex-pkg check`，随后以已记录的文件清单恢复发行树。

**资产覆盖与引擎兼容分开验收**：文件已随包不表示引擎已支持外部程序或全部宏语义。
30 项最小 WASM 加载/出页的实测分类见
[兼容性记录](../../docs/archive/default-tex-assets-2026-10-20.md)。

## 默认搜索链

`ntex-dvi` 默认按以下顺序查找 `\input` 文件：

```text
1. cwd
2. --input-path 显式目录
3. 可执行文件同目录 tex/
4. ~/.ntex/tex/
5. TEXINPUTS
6. 仓库/发行包 assets/tex-minimal/tex/
7. ~/.TinyTeX/texmf-dist/tex/
8. kpsewhich
```

发行包形态推荐把本目录的 `tex/` 复制到 `ntex-dvi` 可执行文件同目录；开发树运行时会
自动探测仓库内的 `assets/tex-minimal/tex/`。

## 更新方法

### 首选：由依赖闭包推导（`ntex-pkg vendor`，2026-09-19 起）

上面那份「常用 article 文档补齐目录」是**手抄**维护的产物。手抄的失效模式不是抄错，
而是**不知道漏了什么**——真实事故：`graphics-def`（`pdftex.def` 驱动）与 `graphics-cfg`
（`graphics.cfg`/`color.cfg`）不在 `tex/latex/graphics/` 下，于是资产"看起来齐全"，
实际 `\usepackage{graphicx}` 拿不到驱动文件。

`ntex-pkg` 把「资产内容」定义成 **种子名单 → 依赖闭包 → 逐文件落地**，缺口**可见**
（源树缺文件报 `SourceMissing`，不静默跳过）：

```bash
# ① 取料：真实镜像 → 一棵可当 TL 树根用的缓存树（每个容器按 TLPDB 的 SHA-512 校验）
ntex-pkg fetch <tlpdb> https://mirrors.aliyun.com/CTAN/systems/texlive/tlnet \
  /tmp/tl-cache --documentclass article

# ② 物化：先看差异（dry-run，只读），确认后加 --write
ntex-pkg vendor <tlpdb> /tmp/tl-cache assets/tex-minimal --documentclass article
ntex-pkg vendor <tlpdb> /tmp/tl-cache assets/tex-minimal --documentclass article \
  --write --lock ntex.lock

# ③ 复跑应报「一致 N / 新增 0」（幂等）；非零即为版本漂移或漏项
```

`<tlpdb>` 用与镜像同代的 `tlpkg/texlive.tlpdb`（`fetch` 会把它一起写进缓存树）。
若本机已装 TeX Live，可跳过 ① 直接把 `~/.TinyTeX` 当 `<TL 树根>` 喂给 `vendor`。
**本机网络备注**：CTAN 主站与清华镜像被策略拦截（403），走阿里云镜像可用。

> **缺口处置（2026-09-25 已补齐）**：2026-09-19 曾登记「以真实 `latex.r79618` 闭包为源
> 做 dry-run 得 一致 48 · 需刷新 7 · 新增 116（1.8MB），是否补齐待产品决策」。2026-09-25
> 因 `\documentclass{book}` 需求正式落盘：`fetch --documentclass book`（同样解析到
> `latex.r79618`）→ `vendor --write --lock ntex.lock`，复跑**一致 171 / 新增 0**（幂等），
> `ntex-pkg check` 对同代 TLPDB 报「锁与当前 TLPDB 一致」。
> 另：`tex/latex/misc/` 的 `lingmacros.sty`/`tree-dvips.sty` 取自 CTAN LaTeX209 目录，
> **不在 TLPDB 闭包内**，`vendor` 无法推导，须手工保留。

### 备用：手工 `cp`（`ntex-pkg` 不可用时的降级路径）

```bash
rm -rf assets/tex-minimal/tex
mkdir -p assets/tex-minimal/tex/latex assets/tex-minimal/tex/generic
cp -R /tmp/ntex-minimal/tex/latex/base assets/tex-minimal/tex/latex/
cp -R ~/.TinyTeX/texmf-dist/tex/latex/{tools,graphics,xcolor,url,geometry,l3kernel} \
  assets/tex-minimal/tex/latex/
cp -R ~/.TinyTeX/texmf-dist/tex/generic/{iftex,infwarerr,ltxcmds,pdftexcmds,atbegshi} \
  assets/tex-minimal/tex/generic/
cp crates/ntex-wasm/fonts/*.tfm assets/tfm/
```

> 注意 `~/.TinyTeX/texmf-dist/…` 这类路径只在**已安装树**上成立；tlnet 库的路径带
> `RELOC/` 前缀，映射规则见 `crates/ntex-pkg/src/tlpdb.rs::install_rel_path`。

引擎语义或 `ntex-format` codec 变更后，必须重新生成 fmt：

```bash
cargo run -p ntex-dvi -- --generate-fmt /tmp/latex.fmt
cp /tmp/latex.fmt assets/fmt/latex.fmt
```
