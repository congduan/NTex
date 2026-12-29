//! `ntex-dvi <input.tex> [output.dvi] [--input-path <dir>]... [--quiet]`：
//! 排版（TFM 模式）并写出 DVI（M3-5）。
//!
//! 输入为纯 TeX 源码；`\font\cs=<名字>` 加载 TFM（cmr10 等），
//! `\shipout<hbox|vbox>` 产出页面。输出供 dvipdfmx/xdvi 等驱动渲染。
//!
//! `--input-path <dir>`（可重复，先加先试）：`\input` 文件解析的搜索路径
//! （TEXINPUTS 语义最小子集，格式预载 G1）。缺省只有 cwd。
//! plain 格式预载（格式预载 G2(a)）：默认开——启动时先跑内嵌 plain.tex
//! （等价源首行 `\input plain`），`\input plain`/`\input hyphen` 在本地
//! 文件落空时改读内嵌资源（无 TinyTeX 树也能跑 plain 文档）。
//! `--no-plain`：关掉预载（回 INITEX 裸表；内嵌文件兜底仍在）。
//! `--quiet`：关掉 stderr 转录（`\message`/`\show`/`\write16`/错误恢复文本，
//! 格式预载 G0）。默认开——静默是当前最大的测量陷阱（plain-format-survey §2.4）。
//! `--interaction <mode>` / `--interaction=<mode>`：设置 TeX 交互模式
//! （batchmode/nonstopmode/scrollmode/errorstopmode）。
//! `--utf8`：源码按 UTF-8 解码（`\utfinputmode=1`，xelatex 口径）；
//! `--cjk-fallback` 隐含开启（bytes 模式下多字节序列到不了 >0xFF 的回落判据）。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ntex_io::Vfs;
use ntex_layout::EngineIdentity;
use ntex_pkg::resolve::{self, RequireKind};
use ntex_pkg::source::{LocalTexLiveSource, ResolveOutcome, SourceChain};
use ntex_pkg::tlpdb::TlPdb;
use ntex_pkg::vendor::{self, FileState};

#[derive(Debug)]
struct AssetTfmSource {
    roots: Vec<PathBuf>,
}

impl ntex_layout::TfmSource for AssetTfmSource {
    fn tfm_bytes(&mut self, name: &str) -> Option<Vec<u8>> {
        let file = format!("{name}.tfm");
        // 直查各 root；未命中再扫一层子目录（assets/tfm/ec 等 T1 字体族目录）
        for root in &self.roots {
            let direct = root.join(&file);
            if direct.exists() {
                return fs::read(direct).ok();
            }
        }
        for root in &self.roots {
            let Ok(rd) = fs::read_dir(root) else {
                continue;
            };
            for entry in rd.flatten() {
                if entry.path().is_dir() {
                    let p = entry.path().join(&file);
                    if p.exists() {
                        return fs::read(p).ok();
                    }
                }
            }
        }
        None
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mut positional: Vec<&String> = Vec::new();
    let mut input_paths: Vec<String> = Vec::new();
    let mut identity = EngineIdentity::PdfTeX;
    let mut quiet = false;
    let mut no_plain = false;
    let mut dump_fmt: Option<String> = None;
    let mut load_fmt: Option<String> = None;
    let mut generate_fmt: Option<String> = None;
    let mut auto_pkg = false;
    let mut pkg_tlpdb: Option<String> = None;
    let mut pkg_root: Option<String> = None;
    let mut pkg_vendor_dir: Option<String> = None;
    let mut interaction_mode: Option<i64> = None;
    // CJK 字体回落名（如 FandolSong-Regular）：码位 >0xFF 的字符走它，
    // 与 wasm 前端 set_fallback_font 同一引擎通路（182a113）。
    let mut cjk_fallback: Option<String> = None;
    // UTF-8 输入解码（\utfinputmode=1）：xelatex 口径的源码编码。--cjk-fallback
    // 隐含开启（见下面设置点的注释）；--utf8 可单独显式给。
    let mut utf8 = false;
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--quiet" => quiet = true,
            "--no-plain" => no_plain = true,
            "--utf8" => utf8 = true,
            "--auto-pkg" => auto_pkg = true,
            "--no-pkg" => auto_pkg = false,
            "--interaction" => match it.next() {
                Some(mode) => match parse_interaction_mode(mode) {
                    Some(v) => interaction_mode = Some(v),
                    None => {
                        eprintln!("未知 interaction 模式：{mode}");
                        return ExitCode::from(2);
                    }
                },
                None => {
                    eprintln!("--interaction 需要一个模式参数（batchmode/nonstopmode/scrollmode/errorstopmode）");
                    return ExitCode::from(2);
                }
            },
            "--cjk-fallback" => match it.next() {
                Some(p) => cjk_fallback = Some(p.clone()),
                None => {
                    eprintln!("--cjk-fallback 需要一个字体名参数（如 FandolSong-Regular）");
                    return ExitCode::from(2);
                }
            },
            "--dump" => match it.next() {
                Some(p) => dump_fmt = Some(p.clone()),
                None => {
                    eprintln!("--dump 需要一个 .fmt 输出路径参数");
                    return ExitCode::from(2);
                }
            },
            "--engine" => match it.next().map(String::as_str) {
                Some("xetex") => identity = EngineIdentity::XeTeX,
                Some("pdftex") => identity = EngineIdentity::PdfTeX,
                _ => {
                    eprintln!("--engine 需要 pdftex 或 xetex");
                    return ExitCode::from(2);
                }
            },
            "--generate-fmt" => match it.next() {
                Some(p) => generate_fmt = Some(p.clone()),
                None => {
                    eprintln!("--generate-fmt 需要一个 .fmt 输出路径参数");
                    return ExitCode::from(2);
                }
            },
            "--fmt" => match it.next() {
                Some(p) => load_fmt = Some(p.clone()),
                None => {
                    eprintln!("--fmt 需要一个 .fmt 输入路径参数");
                    return ExitCode::from(2);
                }
            },
            "--input-path" => match it.next() {
                Some(p) => input_paths.push(p.clone()),
                None => {
                    eprintln!("--input-path 需要一个目录参数");
                    return ExitCode::from(2);
                }
            },
            "--pkg-tlpdb" => match it.next() {
                Some(p) => pkg_tlpdb = Some(p.clone()),
                None => {
                    eprintln!("--pkg-tlpdb 需要一个 texlive.tlpdb 路径参数");
                    return ExitCode::from(2);
                }
            },
            "--pkg-root" => match it.next() {
                Some(p) => pkg_root = Some(p.clone()),
                None => {
                    eprintln!("--pkg-root 需要一个 TeX Live 树根路径参数");
                    return ExitCode::from(2);
                }
            },
            "--pkg-vendor-dir" => match it.next() {
                Some(p) => pkg_vendor_dir = Some(p.clone()),
                None => {
                    eprintln!("--pkg-vendor-dir 需要一个目标目录参数");
                    return ExitCode::from(2);
                }
            },
            other if other.starts_with("--interaction=") => {
                let mode = other.trim_start_matches("--interaction=");
                match parse_interaction_mode(mode) {
                    Some(v) => interaction_mode = Some(v),
                    None => {
                        eprintln!("未知 interaction 模式：{mode}");
                        return ExitCode::from(2);
                    }
                }
            }
            other if other.starts_with('-') => {
                eprintln!("未知参数：{other}");
                return ExitCode::from(2);
            }
            _ => positional.push(a),
        }
    }
    if generate_fmt.is_some() {
        if !positional.is_empty() {
            eprintln!("--generate-fmt 不接受输入文件参数");
            return ExitCode::from(2);
        }
        return generate_latex_fmt(
            generate_fmt.as_deref().unwrap_or_default(),
            &input_paths,
            quiet,
            identity,
        );
    }
    if positional.is_empty() || positional.len() > 2 {
        eprintln!("{}", usage());
        return ExitCode::from(2);
    }
    let input = positional[0];
    let output = positional
        .get(1)
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("{}.dvi", input.trim_end_matches(".tex")));
    let text = match fs::read_to_string(input) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("读取 {input} 失败：{e}");
            return ExitCode::FAILURE;
        }
    };
    if !auto_pkg && (pkg_tlpdb.is_some() || pkg_root.is_some() || pkg_vendor_dir.is_some()) {
        auto_pkg = true;
    }
    if auto_pkg && generate_fmt.is_some() {
        eprintln!("--auto-pkg 不用于 --generate-fmt");
        return ExitCode::from(2);
    }
    if auto_pkg && pkg_tlpdb.is_none() {
        pkg_tlpdb = discover_pkg_tlpdb();
    }
    if auto_pkg && pkg_root.is_none() {
        pkg_root = discover_pkg_root(pkg_tlpdb.as_deref());
    }

    let mut ts = ntex_layout::typeset::Typesetter::with_tfm_identity(identity);
    ts.set_strict_eof_stop(true);
    let job_name = PathBuf::from(input)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("texput")
        .to_string();
    ts.set_job_name(job_name);
    install_distribution_tfm_source();
    // A1：原生 UTF-8 绕过 CJKutf8 字节宏；ctex 作业缺省启用随行 Fandol
    // 回落字体，避免原生中文 token 因当前 CM 字体缺字而被丢弃。
    if utf8 && cjk_fallback.is_none() && ctex_needs_dvi_output(&text) {
        cjk_fallback = Some("FandolSong-Regular".to_owned());
    }
    if let Some(name) = &cjk_fallback {
        ts.set_fallback_font(Some(name.clone()));
    }
    if no_plain {
        // `--no-plain` 语义 = 纯 iniTeX 起点（无预载格式）：catcode 表换用
        // tex.web §1273 INITEX 初表（`{`=12、NUL=9 …）。此前只跳过预载而
        // 保留 plain 表，与 pdfTeX `-ini` 不对齐（`\the\catcode0` 应为 9
        // 却是 12），导致 init 语义域的对拍失真——见 scripts/instrument-check.py。
        ts = ts.initex();
    }
    // M7 fmt 快路径第一步：`--fmt x.fmt` 载入预存格式（expl3/latex.ltx 全量
    // 状态毫秒级恢复，载入不再每次 62s）。fmt 优先于 plain 预载——两者互斥
    // （fmt 已含目标格式全量状态，再叠 plain 会污染）。
    if let Some(fmt_path) = &load_fmt {
        let resolved = match resolve_format_path(fmt_path) {
            Some(p) => p,
            None => {
                eprintln!("找不到格式文件 {fmt_path}（已查 cwd、可执行文件同目录和 assets/fmt）");
                return ExitCode::FAILURE;
            }
        };
        let data = match fs::read(&resolved) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("读取 {} 失败：{e}", resolved.display());
                return ExitCode::FAILURE;
            }
        };
        let state = match ntex_format::load(&mut &data[..]) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("解析 {} 失败：{e}", resolved.display());
                return ExitCode::FAILURE;
            }
        };
        ts.import_state(state);
        // 显式 `--fmt latex.fmt` 与下面的自动分支同口径：断字表（PatternTrie）
        // 住排版器跨不进 `.fmt` 快照，缺补种则 `\language=0` 无表、全文档不断词。
        // 仅 LaTeX fmt 需要；plain/TRIP 系 fmt 保持零影响。
        if resolved
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| matches!(name, "latex.fmt" | "latex-xetex.fmt"))
        {
            ts.set_preload_hyphen(true);
        }
    }
    let auto_pkg_dirs = if auto_pkg {
        match prepare_auto_packages(
            &text,
            &input_paths,
            pkg_tlpdb.as_deref(),
            pkg_root.as_deref(),
            pkg_vendor_dir.as_deref(),
            quiet,
        ) {
            Ok(dirs) => dirs,
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        None
    };
    if let Some(dirs) = &auto_pkg_dirs {
        for dir in dirs.iter().rev() {
            input_paths.insert(0, dir.clone());
        }
    }
    {
        // 第二十四刀：发行版默认搜索链。显式 --input-path 仍排最前；
        // 随后接便携 tex/、用户扩展、TEXINPUTS、入仓 tex-minimal、TinyTeX
        // 探测路径，最后再由 ntex-io 的 kpsewhich 层兜底。
        ts.set_vfs(default_vfs(&input_paths));
        ts.use_embedded_format();
    }
    let _keep_auto_pkg_dirs_alive = auto_pkg_dirs;
    if no_plain && load_fmt.is_none() {
        // --no-plain 且未显式给 fmt：纯 iniTeX 起点，不注入任何格式。
    } else if load_fmt.is_none() {
        // 格式自动检测（M9 中文刀 6，与 ntex-tauri ui/main.js::applyMode 同口径）：
        // 源含 \documentclass / \usepackage / \begin{document} 任一特征 →
        // LaTeX（载入 assets/fmt/latex.fmt）；否则 plain 预载（G2(a)，
        // 等价源首行 `\input plain`）。显式 --fmt 始终优先；--no-plain
        // 无特征时保持 plain 语义受控关闭。
        if looks_like_latex(&text) {
            let selected = if identity == EngineIdentity::XeTeX
                || ntex_layout::typeset::requires_xetex(&text)
            {
                resolve_format_path("latex-xetex.fmt").or_else(|| resolve_format_path("latex.fmt"))
            } else {
                resolve_format_path("latex.fmt")
            };
            if let Some(fmt_path) = selected {
                match fs::read(&fmt_path) {
                    Ok(data) => match ntex_format::load(&mut &data[..]) {
                        Ok(mut state) => {
                            if !quiet {
                                eprintln!("[auto] 检测到 LaTeX 特征，载入 {}", fmt_path.display());
                            }
                            // pdflatex 语义（图片管线 Step A）：pdflatex 在 fmt 生成期
                            // 已置 \pdfoutput=1（misc 63，下标见 ntex-core
                            // free::int_param_index），graphics.cfg 据此选 pdftex.def，
                            // 图的自然尺寸走 `\pdfximage` 引擎通路。NTex 的 fmt 由
                            // latex.ltx 生成、无法在其 \dump 前注入（expl3 backend
                            // 会跟着翻成 pdftex 而 NTex 无 l3backend-pdftex.def），
                            // 故在 fmt 载入后、用户源前补种子。plain/iniTeX 作业
                            // 不经过此分支，\pdfoutput 默认 0 的 pdfTeX 原义不变。
                            // NTex 实际仍输出 DVI：该参数只作驱动选择信号。
                            // ctex 的 Fandol fontset 在 pdfTeX PDF 模式显式报
                            // unavailable；DVI 模式则以 CJKutf8 + zhmap 出字。
                            // 本 CLI 始终写 DVI，故对 ctex 选其 DVI 字体分支。
                            let pdf_output = !ctex_needs_dvi_output(&text);
                            state.params.misc[63] = i64::from(pdf_output);
                            ts.import_state(state);
                            // 0e0b01d 后 Typesetter 侧 pdf_output_default 默认关，
                            // apply_layout_defaults 会用镜像默认覆盖 import 的
                            // misc[63]=1 → graphics.cfg 选回 dvips.def，PNG 判
                            // 「找不到」。显式同步上面的驱动选择信号；源内
                            // \pdfoutput 赋值仍可写覆盖。
                            ts.set_pdf_output(pdf_output);
                            // 真 latex.fmt 在格式生成期载入断字表（lthyphen.dtx）；
                            // NTex 的 .fmt 只序列化 core 侧状态，断字表（PatternTrie）
                            // 住排版器跨不进快照 → fmt 恢复后 \language=0 无表、
                            // 全文档不断词（窄版心一行溢出 35pt、Overfull 26 处）。
                            // 与上面的 \pdfoutput 种子同理在 fmt 载入后补：排版入口
                            // 在用户源前先跑内嵌 hyphen.tex（US patterns + 例外词表）。
                            ts.set_preload_hyphen(true);
                            // 表格宏包层（booktabs/multirow 最小语义）暂不接通：
                            // pC1 探针显示 \toprule/\midrule/\specialrule/\multirow
                            // 的 \noalign 同构版能进，但「表格最后一行 \\ 之后的
                            // 行界」上 \bottomrule 的 \noalign 前缀仍把行界 \cr
                            // 判定带偏（Misplaced \noalign / Misplaced \crcr），
                            // 空操作版又在 \specialrule 后一行触发 Too many }'s
                            // ——对齐「行界处先展开后判 noalign」的时序还差一站，
                            // 属 align 状态机活，见 resources/booktabs-compat.tex
                            // 头注释。接通前先不预载，避免带病改版面。
                            // ts.set_preload_compat(true);
                        }
                        Err(e) => {
                            eprintln!("[auto] 解析 {} 失败：{e}（回退 plain）", fmt_path.display());
                            ts.set_preload_plain(true);
                        }
                    },
                    Err(e) => {
                        eprintln!("[auto] 读取 {} 失败：{e}（回退 plain）", fmt_path.display());
                        ts.set_preload_plain(true);
                    }
                }
            } else {
                if !quiet {
                    eprintln!("[auto] 检测到 LaTeX 特征但找不到 latex.fmt（回退 plain）");
                }
                ts.set_preload_plain(true);
            }
        } else {
            ts.set_preload_plain(true);
        }
    }
    // P0 中文默认路径：CLI 作业的 UTF-8 解码默认。bytes 模式下源码按单字节切
    // token，多字节序列永远到不了 CJK 回落判据（该判据只接管码位 >0xFF 的字
    // 符）→ `--cjk-fallback` 形同虚设、中文作业逐字节 "Missing character: There
    // is no ^^e5"。故回落字体一给就隐含 UTF-8（xelatex 口径），`--utf8` 亦可
    // 单独显式给。走 set_misc_int（宿主级默认值）而非源前拼行：用户源逐字节不
    // 动、行号即事实，且源内显式 `\utfinputmode=0` 仍可关（后写覆盖先写）。
    //
    // 同一批中文作业还差折行：`\cjkbreakmode` 引擎默认 0（tex.web 原义：汉字
    // 之间无胶水无断点），不开则中文段落整段单行 Overfull 出页（x 到 619pt
    // > 612pt 页宽）。全角标点（，。、：）在断点集里已有行首禁则 + 其后可断
    // （linebreak.rs CJK_NO_BREAK_BEFORE / is_cjk_punct），缺的只是开关——
    // 与 UTF-8 同判据打开，源内 `\cjkbreakmode=0` 仍可关。
    if cjk_fallback.is_some() || utf8 {
        ts.set_utf8_input(true);
        ts.set_cjk_break_mode(true);
    }
    // 宿主旗标在格式导入之后生效：.fmt 保存的是构建时的模式，不能覆盖
    // 本次作业的 --interaction。用户源里的显式赋值仍在其后，可再覆盖初值。
    if let Some(mode) = interaction_mode {
        ts.set_interaction_mode(mode);
    }
    let outcome = ts.typeset_dvi(&text);
    // G0：转录透传。成功/失败两条路都取（失败时 finish 未走，转录仍在 sink）。
    let transcript = ts.take_transcript();
    if !quiet && !transcript.is_empty() {
        let mut t = transcript;
        if !t.ends_with('\n') {
            t.push('\n');
        }
        eprint!("{t}");
    }
    // M7 fmt 快路径：`--dump x.fmt` 把（含 `\dump` 后的）全量状态存盘。
    // 语义对齐 tex.web：`\dump` 只在 INITEX 合法；这里宽松处理——若引擎报
    // dumped=false 则拒绝保存（防止把半载状态当格式分发）。
    if let Some(fmt_path) = &dump_fmt {
        if !ts.dumped() {
            eprintln!("--dump：源未执行 \\dump（或非 \\dump 收尾），拒绝保存不完整格式");
            return ExitCode::FAILURE;
        }
        let state = ts.export_state();
        let mut buf = Vec::new();
        if let Err(e) = ntex_format::save(&mut buf, &state) {
            eprintln!("序列化 {fmt_path} 失败：{e}");
            return ExitCode::FAILURE;
        }
        match fs::write(fmt_path, &buf) {
            Ok(()) => println!("已写出 {fmt_path}（{} 字节，格式快照）", buf.len()),
            Err(e) => {
                eprintln!("写出 {fmt_path} 失败：{e}");
                return ExitCode::FAILURE;
            }
        }
    }
    let (pages, fonts) = match outcome {
        Ok(v) => v,
        Err(e) => {
            eprintln!("排版失败：{e}");
            return ExitCode::FAILURE;
        }
    };
    if pages.is_empty() {
        eprintln!("未产出页面（源码缺少 \\shipout）");
        return ExitCode::FAILURE;
    }
    let dvi = ntex_dvi::write_dvi_with_counts(&pages, ts.shipped_page_counts(), &fonts);
    match fs::write(&output, &dvi) {
        Ok(()) => {
            println!(
                "已写出 {output}（{} 字节，{} 页，{} 字体）",
                dvi.len(),
                pages.len(),
                fonts.len()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("写出失败：{e}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> &'static str {
    "用法：ntex-dvi <input.tex> [output.dvi] [--fmt <latex.fmt>] [--input-path <dir>]... [--auto-pkg] [--pkg-tlpdb <texlive.tlpdb>] [--pkg-root <TL根>] [--interaction <mode>] [--no-plain] [--cjk-fallback <字体名>] [--utf8] [--quiet]\n\
     或：ntex-dvi --generate-fmt <output.fmt> [--input-path <dir>]... [--quiet]"
}

fn parse_interaction_mode(mode: &str) -> Option<i64> {
    Some(match mode {
        "batchmode" | "batch" | "0" => 0,
        "nonstopmode" | "nonstop" | "1" => 1,
        "scrollmode" | "scroll" | "2" => 2,
        "errorstopmode" | "errorstop" | "3" => 3,
        _ => return None,
    })
}

fn prepare_auto_packages(
    src: &str,
    input_paths: &[String],
    tlpdb_path: Option<&str>,
    tl_root: Option<&str>,
    vendor_dir: Option<&str>,
    quiet: bool,
) -> Result<Option<Vec<String>>, String> {
    let requests = scan_package_requests(src);
    if requests.is_empty() {
        return Ok(None);
    }

    let mut probe_vfs = default_vfs(input_paths);
    let missing: Vec<(String, RequireKind)> = requests
        .into_iter()
        .filter(|(name, kind)| request_is_missing(probe_vfs.as_mut(), name, *kind))
        .collect();
    if missing.is_empty() {
        return Ok(None);
    }

    let tlpdb_path = tlpdb_path.ok_or_else(|| {
        "自动取料失败：找不到 texlive.tlpdb 索引；请先运行 `ntex-pkg index`，或传入 --pkg-tlpdb <texlive.tlpdb> 与 --pkg-root <TL根>".to_owned()
    })?;
    let tl_root = tl_root.ok_or_else(|| {
        "自动取料失败：找不到本地 TeX Live 树根；请传入 --pkg-root <TL根>，或设置 NTEX_PKG_ROOT"
            .to_owned()
    })?;

    let tlpdb_text = fs::read_to_string(tlpdb_path).map_err(|e| {
        format!("自动取料失败：读取 TLPDB `{tlpdb_path}` 失败：{e}；请先运行 `ntex-pkg index`")
    })?;
    let db = TlPdb::parse(&tlpdb_text)
        .map_err(|e| format!("自动取料失败：解析 TLPDB `{tlpdb_path}` 失败：{e}"))?;
    let closure = resolve::closure_for_requires(&db, &missing, host_arch())
        .map_err(|e| format!("自动取料失败：{e}"))?;
    if !closure.unresolved.is_empty() {
        let names: Vec<&str> = closure.unresolved.iter().map(|u| u.dep.as_str()).collect();
        return Err(format!("自动取料失败：依赖未解析：{}", names.join(", ")));
    }

    let target = vendor_dir
        .map(PathBuf::from)
        .unwrap_or_else(default_auto_pkg_vendor_dir);
    let target_s = target.to_string_lossy().into_owned();
    let source = LocalTexLiveSource::new(tl_root.to_owned());
    let mut local_vfs = ntex_io::LocalVfs;
    let mut chain = SourceChain::new();
    chain.push(Box::new(source.clone()));
    for pkg_name in &closure.packages {
        let pkg = db.get(pkg_name).ok_or_else(|| {
            format!("自动取料失败：闭包包 `{pkg_name}` 不在 TLPDB 中，索引可能已损坏")
        })?;
        match chain
            .resolve(pkg, &mut local_vfs)
            .map_err(|e| format!("自动取料失败：{e}"))?
        {
            ResolveOutcome::LocalComplete(_) => {}
            ResolveOutcome::LocalPartial(status) => {
                return Err(format!(
                    "自动取料失败：本地 TeX Live 树缺少包 `{pkg_name}` 的运行面文件：{}",
                    status.missing.join(", ")
                ));
            }
            ResolveOutcome::Unavailable { .. } | ResolveOutcome::Container { .. } => {
                return Err(format!("自动取料失败：所有取料源都未提供包 `{pkg_name}`"));
            }
        }
    }

    let plan = vendor::plan(&db, &closure, &source, &target_s, &mut local_vfs)
        .map_err(|e| format!("自动取料失败：{e}"))?;
    if !plan.source_missing().is_empty() {
        let names: Vec<&str> = plan
            .source_missing()
            .iter()
            .map(|f| f.package.as_str())
            .collect();
        return Err(format!(
            "自动取料失败：本地 TeX Live 树缺少宏包文件（{}）",
            names.join(", ")
        ));
    }
    let report = vendor::apply(&plan, &target_s, &mut local_vfs)
        .map_err(|e| format!("自动取料失败：{e}"))?;
    if !quiet {
        eprintln!(
            "[auto-pkg] 已物化 {} 个包、{} 个文件到 {}",
            plan.packages.len(),
            report.written_files + report.skipped_identical,
            target.display()
        );
    }

    let dirs = package_search_dirs(&plan, &target_s);
    Ok((!dirs.is_empty()).then_some(dirs))
}

fn request_is_missing(vfs: &mut dyn Vfs, name: &str, kind: RequireKind) -> bool {
    candidate_files(name, kind)
        .iter()
        .all(|file| !matches!(vfs.read(file), Ok(Some(_))))
}

fn candidate_files(name: &str, kind: RequireKind) -> Vec<String> {
    match kind {
        RequireKind::UsePackage => vec![
            format!("{name}.sty"),
            format!("{name}.ltx"),
            format!("{name}.tex"),
        ],
        RequireKind::DocumentClass => vec![format!("{name}.cls")],
        RequireKind::Input => {
            if Path::new(name).extension().is_some() {
                vec![name.to_owned()]
            } else {
                vec![format!("{name}.tex")]
            }
        }
        RequireKind::FontDef | RequireKind::Raw => vec![name.to_owned()],
    }
}

fn scan_package_requests(src: &str) -> Vec<(String, RequireKind)> {
    let mut out = Vec::new();
    let clean = strip_tex_comments(src);
    let patterns = [
        ("\\usepackage", RequireKind::UsePackage, true),
        ("\\RequirePackage", RequireKind::UsePackage, true),
        ("\\documentclass", RequireKind::DocumentClass, false),
        ("\\input", RequireKind::Input, false),
        ("\\include", RequireKind::Input, false),
    ];
    for (needle, kind, comma_list) in patterns {
        let mut rest = clean.as_str();
        while let Some(pos) = rest.find(needle) {
            rest = &rest[pos + needle.len()..];
            // TeX control words consume all following letters.  In particular,
            // \includegraphics must not be interpreted as \include.
            if rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '@') {
                continue;
            }
            let Some((arg, tail)) = scan_latex_argument(rest) else {
                continue;
            };
            rest = tail;
            if comma_list {
                for item in arg.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    out.push((item.to_owned(), kind));
                }
            } else if !arg.trim().is_empty() {
                out.push((arg.trim().to_owned(), kind));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn ctex_needs_dvi_output(src: &str) -> bool {
    scan_package_requests(src).iter().any(|(name, kind)| {
        (*kind == RequireKind::DocumentClass
            && matches!(
                name.as_str(),
                "ctexart" | "ctexrep" | "ctexbook" | "ctexbeamer"
            ))
            || (*kind == RequireKind::UsePackage && name == "ctex")
    })
}

fn scan_latex_argument(mut s: &str) -> Option<(String, &str)> {
    s = s.trim_start();
    while s.starts_with('[') {
        let end = s.find(']')?;
        s = s[end + 1..].trim_start();
    }
    if let Some(rest) = s.strip_prefix('{') {
        let end = rest.find('}')?;
        return Some((rest[..end].to_owned(), &rest[end + 1..]));
    }
    let end = s
        .find(|c: char| c.is_whitespace() || c == '\\')
        .unwrap_or(s.len());
    (end > 0).then(|| (s[..end].to_owned(), &s[end..]))
}

fn strip_tex_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for line in src.lines() {
        let mut escaped = false;
        for ch in line.chars() {
            if ch == '%' && !escaped {
                break;
            }
            out.push(ch);
            escaped = ch == '\\' && !escaped;
            if ch != '\\' {
                escaped = false;
            }
        }
        out.push('\n');
    }
    out
}

fn package_search_dirs(plan: &vendor::VendorPlan, target: &str) -> Vec<String> {
    let mut dirs = Vec::new();
    for f in &plan.files {
        if !matches!(
            f.state,
            FileState::Add | FileState::Differ | FileState::Identical
        ) {
            continue;
        }
        let full = PathBuf::from(target).join(&f.rel_path);
        let Some(parent) = full.parent() else {
            continue;
        };
        let dir = parent.to_string_lossy().into_owned();
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

fn default_auto_pkg_vendor_dir() -> PathBuf {
    std::env::temp_dir().join(format!("ntex-auto-pkg-{}", std::process::id()))
}

fn discover_pkg_tlpdb() -> Option<String> {
    if let Ok(path) = std::env::var("NTEX_PKG_TLPDB") {
        if Path::new(&path).exists() {
            return Some(path);
        }
    }
    discover_pkg_root(None).and_then(|root| {
        let p = PathBuf::from(root).join("tlpkg/texlive.tlpdb");
        p.exists().then(|| p.to_string_lossy().into_owned())
    })
}

fn discover_pkg_root(tlpdb_path: Option<&str>) -> Option<String> {
    if let Ok(root) = std::env::var("NTEX_PKG_ROOT") {
        if Path::new(&root).join("tlpkg/texlive.tlpdb").exists() {
            return Some(root);
        }
    }
    if let Some(path) = tlpdb_path {
        let p = Path::new(path);
        if p.file_name().and_then(|s| s.to_str()) == Some("texlive.tlpdb") {
            if let Some(root) = p.parent().and_then(Path::parent) {
                return Some(root.to_string_lossy().into_owned());
            }
        }
    }
    let mut candidates = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(PathBuf::from(home).join(".TinyTeX"));
    }
    if let Ok(rd) = fs::read_dir("/usr/local/texlive") {
        for entry in rd.flatten() {
            candidates.push(entry.path());
        }
    }
    candidates.sort();
    candidates.into_iter().rev().find_map(|root| {
        root.join("tlpkg/texlive.tlpdb")
            .exists()
            .then(|| root.to_string_lossy().into_owned())
    })
}

fn host_arch() -> &'static str {
    "universal-darwin"
}

fn default_vfs(input_paths: &[String]) -> Box<dyn ntex_io::Vfs> {
    let mut vfs = ntex_io::SearchPathVfs::new(Box::new(ntex_io::LocalVfs));
    let mut paths = Vec::new();
    paths.extend(input_paths.iter().map(PathBuf::from));

    if let Some(exe_dir) = executable_dir() {
        add_tex_tree_paths(&mut paths, exe_dir.join("tex"));
    }
    if let Ok(home) = std::env::var("HOME") {
        add_tex_tree_paths(&mut paths, PathBuf::from(home).join(".ntex/tex"));
    }
    if let Ok(texinputs) = std::env::var("TEXINPUTS") {
        for p in texinputs.split(':').filter(|p| !p.is_empty()) {
            paths.push(PathBuf::from(p));
        }
    }
    if let Some(root) = bundled_tex_root() {
        add_tex_tree_paths(&mut paths, root);
    }
    if let Ok(home) = std::env::var("HOME") {
        let tiny = PathBuf::from(home).join(".TinyTeX/texmf-dist/tex");
        add_tex_tree_paths(&mut paths, tiny);
    }

    for p in paths {
        vfs.push_path(p.to_string_lossy().into_owned());
    }
    Box::new(ntex_io::KpsewhichVfs::new(Box::new(vfs)))
}

fn add_tex_tree_paths(out: &mut Vec<PathBuf>, root: PathBuf) {
    out.push(root.clone());
    out.push(root.join("latex/base"));
    let level1 = children_dirs_sorted(&root.join("latex"))
        .chain(children_dirs_sorted(&root.join("generic")));
    let mut level2 = Vec::new();
    for dir in level1 {
        out.push(dir.clone());
        // 两层深（TDS 包内子目录）：pgfplots 的 `sys/pgfplotssysgeneric.code.tex`、
        // ctex 的 `fontset/`、beamer 的翻译树等都住 depth-2。先收齐再排到一层
        // 全部之后，保证已有 depth-1 解析优先级完全不变（同名文件冲突集实测
        // 仅 10 对、全在一层路径内，2026-10-21）。
        level2.extend(children_dirs_sorted(&dir));
    }
    out.extend(level2);
}

fn children_dirs_sorted(dir: &Path) -> impl Iterator<Item = PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v.into_iter()
}

fn executable_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
}

fn install_distribution_tfm_source() {
    let mut roots = Vec::new();
    if let Some(exe_dir) = executable_dir() {
        roots.push(exe_dir.join("tfm"));
    }
    if let Ok(home) = std::env::var("HOME") {
        roots.push(PathBuf::from(home).join(".ntex/tfm"));
    }
    if let Some(root) = bundled_tfm_root() {
        roots.push(root);
    }
    ntex_layout::set_tfm_source(Box::new(AssetTfmSource { roots }));
}

fn bundled_tex_root() -> Option<PathBuf> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/tex-minimal/tex");
    root.exists().then_some(root)
}

fn bundled_tfm_root() -> Option<PathBuf> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/tfm");
    root.exists().then_some(root)
}

fn bundled_fmt_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/fmt");
    dir.exists().then_some(dir)
}

/// LaTeX 源特征检测（M9 中文刀 6）：**实现已上移到
/// `ntex_layout::typeset::looks_like_latex`**（与 ntex-studio 工作台共用同一
/// 份实现，避免两处口径漂移——JS 侧 `ntex-tauri/ui/main.js::looksLikeLatex`
/// 是容器边界外的同口径副本）。检测前剥行注释，与 `applyMode` 同规则。
fn looks_like_latex(src: &str) -> bool {
    ntex_layout::typeset::looks_like_latex(src)
}

fn resolve_format_path(name: &str) -> Option<PathBuf> {
    let p = PathBuf::from(name);
    if p.exists() {
        return Some(p);
    }
    let mut dirs = Vec::new();
    if let Some(exe_dir) = executable_dir() {
        dirs.push(exe_dir.clone());
        dirs.push(exe_dir.join("fmt"));
    }
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(home).join(".ntex/fmt"));
    }
    if let Some(dir) = bundled_fmt_dir() {
        dirs.push(dir);
    }
    dirs.into_iter().map(|d| d.join(name)).find(|p| p.exists())
}

fn generate_latex_fmt(
    output: &str,
    input_paths: &[String],
    quiet: bool,
    identity: EngineIdentity,
) -> ExitCode {
    let Some(init_path) = resolve_format_path("ltxinit.tex") else {
        eprintln!("找不到 ltxinit.tex（已查 cwd、可执行文件同目录和 assets/fmt）");
        return ExitCode::FAILURE;
    };
    let source = match fs::read_to_string(&init_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("读取 {} 失败：{e}", init_path.display());
            return ExitCode::FAILURE;
        }
    };
    let mut ts = ntex_layout::typeset::Typesetter::with_tfm_identity(identity).initex();
    install_distribution_tfm_source();
    ts.set_vfs(default_vfs(input_paths));
    ts.use_embedded_format();
    let outcome = ts.typeset_dvi(&source);
    let transcript = ts.take_transcript();
    if !quiet && !transcript.is_empty() {
        let mut t = transcript;
        if !t.ends_with('\n') {
            t.push('\n');
        }
        eprint!("{t}");
    }
    if let Err(e) = outcome {
        if !ts.dumped() {
            eprintln!("生成 fmt 失败：{e}");
            return ExitCode::FAILURE;
        }
    }
    if !ts.dumped() {
        eprintln!("生成 fmt 失败：ltxinit.tex 未执行 \\dump");
        return ExitCode::FAILURE;
    }
    let state = ts.export_state();
    let mut buf = Vec::new();
    if let Err(e) = ntex_format::save(&mut buf, &state) {
        eprintln!("序列化 {output} 失败：{e}");
        return ExitCode::FAILURE;
    }
    match fs::write(output, &buf) {
        Ok(()) => {
            println!("已写出 {output}（{} 字节，格式快照）", buf.len());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("写出 {output} 失败：{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod auto_pkg_scan_tests {
    use super::*;

    #[test]
    fn includegraphics_is_not_an_include_request() {
        let requests = scan_package_requests(
            "\\includegraphics[width=.5\\textwidth]{Figures/plot.png}\n\\include{chapter}\n",
        );
        assert_eq!(requests, vec![("chapter".to_owned(), RequireKind::Input)]);
    }

    #[test]
    fn ctex_classes_select_dvi_fontset_branch() {
        assert!(ctex_needs_dvi_output("\\documentclass{ctexart}"));
        assert!(ctex_needs_dvi_output("\\documentclass[UTF8]{ctexrep}"));
        assert!(ctex_needs_dvi_output("\\documentclass{ctexbeamer}"));
        assert!(ctex_needs_dvi_output("\\usepackage{geometry,ctex}"));
        assert!(!ctex_needs_dvi_output(
            "% \\documentclass{ctexart}\n\\documentclass{article}"
        ));
    }

    #[test]
    fn ctex_fontset_none_currently_still_selects_dvi_branch() {
        // GT probe: /tmp/ntex-test-hardening-gt/ctex-fontset-none.log.
        // Narrow known regression: the quick scan sees the class name but does
        // not interpret fontset=none, so it still chooses the DVI branch.
        assert!(ctex_needs_dvi_output(
            r"\documentclass[fontset=none]{ctexart}"
        ));
    }

    #[test]
    #[ignore = "quick scan does not follow top-level input; fix in a separate blade"]
    fn ctex_class_in_top_level_input_should_select_dvi_branch() {
        // GT probe: /tmp/ntex-test-hardening-gt/ctex-wrapper.log.
        // Today scan_package_requests only sees Input(body), so this desired
        // assertion is kept ignored until recursive scanning is implemented.
        let wrapper = r"\input{body}";
        let body = r"\documentclass{ctexart}";
        assert!(scan_package_requests(wrapper).contains(&("body".to_owned(), RequireKind::Input)));
        assert!(ctex_needs_dvi_output(body));
        assert!(ctex_needs_dvi_output(wrapper));
    }
}

#[cfg(test)]
mod graphics_cfg_tests {
    use std::path::PathBuf;

    fn graphics_cfg() -> String {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/tex-minimal/tex/latex/graphics-cfg/graphics.cfg");
        std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("读取 {} 失败：{e}", path.display()))
    }

    #[test]
    fn graphics_cfg_pins_pdftex_driver_without_pdfoutput_probe() {
        let cfg = graphics_cfg();
        assert!(cfg.contains("\\def\\Gin@driver{pdftex.def}"));
        assert!(cfg.contains("\\ExecuteOptions{pdftex}"));
        // ctex 的 misc[63]=0（Fandol DVI 字体臂）不得再把图片驱动带回
        // dvips.def：驱动选择与 \pdfoutput 判定解耦。
        assert!(
            !cfg.contains("\\ifnum\\pdfoutput"),
            "graphics.cfg 不得再按 \\pdfoutput 选驱动"
        );
        // 资产写盘纪律：不得出现双反斜杠毒（\\endinput 等）。
        assert!(!cfg.contains("\\\\"), "graphics.cfg 含双反斜杠");
    }

    #[test]
    fn graphics_cfg_neutralizes_injected_driver_options() {
        let cfg = graphics_cfg();
        // ctexbackend.cfg 把 dvipdfmx 塞进 \@classoptionslist，会在
        // \ProcessOptions 里覆盖 \Gin@driver；这些选项必须被重声明为空操作。
        for opt in ["dvips", "dvipdfmx", "xetex", "luatex"] {
            assert!(
                cfg.contains(&format!("\\DeclareOption{{{opt}}}{{}}")),
                "缺少 {opt} 驱动选项空操作"
            );
        }
    }
}
