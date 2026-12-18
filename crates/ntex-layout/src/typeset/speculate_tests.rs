// ---------- 测试分片：speculate_tests.rs（M6 投机并行回归锁） ----------
//
// 铁律（RFC-5 §1）：投机窗口路径与顺序路径的三路输出**逐位一致**——页面节点流、
// 页号链（`\count0..9` 快照）、字体表（`write_dvi` 的全部输入）。转录（侧信道）
// 也按段序 flush，一并比较。
//
// 测试矩阵对应 RFC-5 §7：
// - neutral 段（纯文本 / 公式 / 列表）→ 采纳路径；
// - 非 neutral 段（`\def` / 寄存器赋值 / `\setbox`）→ 窗口终止 + 主线程顺序执行；
// - taint 段（`\lastbox` / `\unskip` / marks）→ 静态黑名单 + 运行时兜底；
// - `\output` 例程文档 → 可采纳中性段，输出与顺序路径一致；
// - 合并段（编辑文本不以空行收尾）→ 跨段构造不投机；
// - 投机编译后的缓存必须与 M5 `edit` 兼容（增量编辑结果仍与全量一致）。

#[cfg(test)]
mod spec_tests {
    use crate::typeset::{CompileOutput, IncrementalTypesetter};

    /// 定位含 cmr10.tfm 的目录（与 `incremental_tests` 同款：NTEX_TFM_DIR 或
    /// `~/.ntex-fonts`；找不到则退化为 nullfont 零度量，一致性口径不变）。
    fn ensure_tfm_dir() {
        static TFM_DIR: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        if TFM_DIR.get().is_some() {
            return;
        }
        if std::env::var("NTEX_TFM_DIR")
            .ok()
            .is_some_and(|d| std::path::Path::new(&d).join("cmr10.tfm").exists())
        {
            let _ = TFM_DIR.set(());
            return;
        }
        let home = std::env::var("HOME").unwrap_or_default();
        let p = std::path::PathBuf::from(home).join(".ntex-fonts");
        if p.join("cmr10.tfm").exists() {
            std::env::set_var("NTEX_TFM_DIR", &p);
            let _ = TFM_DIR.set(());
            return;
        }
        // CI/无宿主 TeX 环境：回落到仓库自带 assets/tfm（与 ntex-font::find_tfm 同口径），
        // 否则字框退化成 nullfont 零度量、分页数翻转，增量测试整片假红。
        let repo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/tfm");
        if repo.join("cmr10.tfm").exists() {
            std::env::set_var("NTEX_TFM_DIR", &repo);
            let _ = TFM_DIR.set(());
        }
    }

    /// 有 cmr10 时的导言（真实度量 + 数学字体族）。
    fn font_preamble() -> String {
        ensure_tfm_dir();
        let dir = std::env::var("NTEX_TFM_DIR").unwrap_or_default();
        if !dir.is_empty() && std::path::Path::new(&dir).join("cmr10.tfm").exists() {
            "\\font\\tenrm=cmr10\n\\tenrm\n\\textfont0=\\tenrm \\scriptfont0=\\tenrm \
             \\scriptscriptfont0=\\tenrm\n"
                .to_string()
        } else {
            String::new()
        }
    }

    /// 词表（确定性填充文本）。
    const WORDS: [&str; 16] = [
        "speculative", "segment", "window", "adopt", "state", "neutral", "glue", "baseline",
        "assemble", "page", "break", "penalty", "box", "depth", "height", "width",
    ];

    /// 第 `i` 段正文（确定性伪随机组句）。
    fn body(i: usize) -> String {
        let mut s = String::new();
        for sent in 0..3 {
            for w in 0..9 {
                s.push_str(WORDS[(i * 5 + sent * 3 + w * 7) % WORDS.len()]);
                s.push(' ');
            }
            s.pop();
            s.push_str(". ");
        }
        s
    }

    /// 多页真实排版文档：正文段 + 行内公式 + 显示公式 + 列表段。
    fn build_doc(n_para: usize) -> String {
        let mut s = String::new();
        s.push_str("\\hsize 300pt\n\\vsize 320pt\n\\parindent 20pt\n");
        s.push_str(&font_preamble());
        s.push('\n');
        for i in 0..n_para {
            match i % 5 {
                2 => {
                    s.push_str(&body(i));
                    s.push_str(" Inline math $x_i + y_i = z_i$ ends here.\n\n");
                }
                4 => {
                    s.push_str(&body(i));
                    s.push_str("\n$${a \\over b} + x_i = y_i$$\n");
                    s.push_str(&body(i + 1));
                    s.push_str("\n\n");
                }
                3 => {
                    for k in 0..2 {
                        s.push_str(&format!(
                            "\\hangindent 20pt\\hangafter 1\\noindent --{} item {} {}\n\n",
                            WORDS[(i + k) % WORDS.len()],
                            i,
                            k
                        ));
                    }
                }
                _ => {
                    s.push_str(&body(i));
                    s.push_str("\n\n");
                }
            }
        }
        s
    }

    fn compile(source: &str, speculative: bool) -> (CompileOutput, String) {
        let (out, t, _) = compile_stats(source, speculative);
        (out, t)
    }

    /// 同 [`compile`]，另带投机面统计（`adopted`/`spec_rejected`；观测用）。
    fn compile_stats(
        source: &str,
        speculative: bool,
    ) -> (CompileOutput, String, crate::typeset::IncrementalStats) {
        let mut ts = IncrementalTypesetter::with_tfm_paginated();
        ts.set_speculative(speculative);
        let out = ts.compile(source).expect("compile 应成功");
        let t = ts.transcript().to_owned();
        let st = ts.stats();
        (out, t, st)
    }

    /// 三路输出 + 转录逐位一致断言。
    fn assert_same(a: &CompileOutput, at: &str, b: &CompileOutput, bt: &str, ctx: &str) {
        assert_eq!(a.pages.len(), b.pages.len(), "{ctx}: 页数不一致");
        for (i, (x, y)) in a.pages.iter().zip(b.pages.iter()).enumerate() {
            assert_eq!(
                format!("{x:?}"),
                format!("{y:?}"),
                "{ctx}: 第 {i} 页节点流不一致"
            );
        }
        assert_eq!(a.page_counts, b.page_counts, "{ctx}: 页号链不一致");
        assert_eq!(
            a.fonts.len(),
            b.fonts.len(),
            "{ctx}: 字体表规模不一致"
        );
        assert_eq!(at, bt, "{ctx}: 转录不一致");
    }

    /// 主用例：投机的全量编译与顺序编译逐位一致（neutral 段占绝大多数）。
    #[test]
    fn speculative_compile_matches_sequential() {
        let doc = build_doc(40);
        let (seq, seqt) = compile(&doc, false);
        let (spe, spet, st) = compile_stats(&doc, true);
        assert_same(&seq, &seqt, &spe, &spet, "投机 vs 顺序");
        assert!(!seq.pages.is_empty(), "应有页面产出");
        // 无 `\output` 例程的文档：投机面必须非空（实测量级：plain 合成文档
        // 49 段执行 / 24 段采纳，其余为 preamble 类非 neutral 段）。
        eprintln!("[spec] plain 文档投机统计 = {st:?}");
        assert!(
            st.adopted > 0,
            "无 \\output 例程时投机窗口应有被采纳的段：{st:?}"
        );
    }

    /// 投机采纳段内含引导符（嵌套在段落/行盒盒子里，顶层节点是 Box）：
    /// 采纳前必须把 fork 的 `leaders_seen` 合入主 builder，否则 ship 时
    /// `push_shipped` 跳过 `materialize_leaders`，页树残留 `Node::Leaders`。
    ///
    /// 用例形状约束（缺一即失锁）：
    /// - `\vsize 1200pt`：单页文档，页面只在作业末 ship——若段内 ship 触发，
    ///   该段因 `ship_seq`/`page_shipped` 副作用差被拒绝，改走顺序执行；
    /// - 每段单行：`last_par_line` 进入 `SideEffects` 判等，段行数须与窗口起点一致；
    /// - 首段 `warmup` 是「吸收 `last_par_line` 过渡」的牺牲段（必然被拒、顺序执行、
    ///   不含 leaders ⇒ 不置位标志），其后的引导符段才能真走采纳路径。
    ///
    /// 反事实：删掉 `adopt_spec_result` 里的 `b.leaders_seen |= spec_leaders`
    /// 后本锁红（顺序路径把 Leaders 物化成 Rules，投机路径页树残留 Leaders）。
    /// 早期版本用多页长段落，引导符段被拒后顺序 `append` 提前置位，删 OR 仍绿——
    /// `spec_rejected ≤ 1` 断言防该退化重演。
    #[test]
    fn speculative_adopts_leaders_flag_from_fork() {
        use crate::node::Node;
        fn contains_leaders(nodes: &[Node]) -> bool {
            nodes.iter().any(|n| match n {
                Node::Leaders { .. } => true,
                Node::Box(b) => contains_leaders(&b.children),
                _ => false,
            })
        }
        fn count_rules(nodes: &[Node]) -> usize {
            nodes
                .iter()
                .map(|n| match n {
                    Node::Rule { .. } => 1,
                    Node::Box(b) => count_rules(&b.children),
                    _ => 0,
                })
                .sum()
        }
        let mut doc = String::new();
        doc.push_str("\\hsize 1000pt\n\\vsize 1200pt\n\\parindent 0pt\n");
        doc.push_str(&font_preamble());
        doc.push('\n');
        doc.push_str("warmup paragraph endsx\n\n");
        doc.push_str(
            "hello \\hbox to 50pt{\\leaders\\hrule width 10pt height 1pt\\hfill} worldx\n\n",
        );
        doc.push_str("another plain paragraphx\n\n");
        let (seq, seqt) = compile(&doc, false);
        let (spe, spet, st) = compile_stats(&doc, true);
        assert_same(&seq, &seqt, &spe, &spet, "引导符投机 vs 顺序");
        assert!(st.adopted >= 2, "引导符段与后续正文段应被采纳：{st:?}");
        assert!(
            st.spec_rejected <= 1,
            "仅 warmup 可被拒；引导符段若被拒则顺序回退会提前置位标志使锁失义：{st:?}"
        );
        assert!(
            seq.pages.iter().all(|p| !contains_leaders(&p.children)),
            "顺序路径页树不得残留未物化 Leaders"
        );
        assert!(
            spe.pages.iter().all(|p| !contains_leaders(&p.children)),
            "投机路径页树不得残留未物化 Leaders（fork leaders_seen 须合入主 builder）"
        );
        assert!(
            spe.pages
                .iter()
                .map(|p| count_rules(&p.children))
                .sum::<usize>()
                > 0,
            "页树应含引导符重复产出的规则线"
        );
    }

    /// 非 neutral 段（宏定义 / 寄存器赋值 / `\setbox`）：窗口终止 + 主线程顺序执行。
    #[test]
    fn speculative_matches_with_non_neutral_segments() {
        let mut doc = String::from("\\hsize 300pt\n\\vsize 320pt\n\\parindent 20pt\n");
        doc.push_str(&font_preamble());
        doc.push('\n');
        for i in 0..12 {
            doc.push_str(&body(i));
            doc.push_str("\n\n");
            match i % 4 {
                0 => doc.push_str(&format!("\\def\\tag{}{{T{} }}\\tag{}\n\n", i, i, i)),
                1 => doc.push_str(&format!("\\count5={}\n\n", i * 3)),
                2 => doc.push_str("\\setbox0=\\hbox{scratch box}\n\n"),
                _ => doc.push_str("\\skip2=6pt plus 2pt\n\n"),
            }
        }
        let (seq, seqt) = compile(&doc, false);
        let (spe, spet) = compile(&doc, true);
        assert_same(&seq, &seqt, &spe, &spet, "非 neutral 段");
    }

    /// taint 段（装配状态读取）：静态黑名单预过滤 + 运行时 taint 兜底。
    #[test]
    fn speculative_matches_with_taint_segments() {
        let mut doc = String::from("\\hsize 300pt\n\\vsize 320pt\n\\parindent 20pt\n");
        doc.push_str(&font_preamble());
        doc.push('\n');
        for i in 0..10 {
            doc.push_str(&body(i));
            doc.push_str("\n\n");
            match i % 3 {
                0 => doc.push_str("\\setbox0=\\lastbox\n\n"),
                1 => doc.push_str("\\par\\unskip\n\n"),
                _ => doc.push_str("\\vskip 4pt minus 1pt\n\n"),
            }
        }
        let (seq, seqt) = compile(&doc, false);
        let (spe, spet) = compile(&doc, true);
        assert_same(&seq, &seqt, &spe, &spet, "taint 段");
    }

    /// `\output` 例程文档：采纳中性段后输出仍与顺序一致。
    #[test]
    fn speculative_matches_with_output_routine() {
        let mut doc = String::from(
            "\\hsize 300pt\n\\vsize 200pt\n\\parindent 0pt\n\\count0=1\n\
             \\output={\\shipout\\box255\\advance\\count0 by 1}\n",
        );
        doc.push_str(&font_preamble());
        doc.push('\n');
        for i in 0..14 {
            doc.push_str(&body(i));
            doc.push_str("\n\n");
        }
        let (seq, seqt) = compile(&doc, false);
        let (spe, spet) = compile(&doc, true);
        assert_same(&seq, &seqt, &spe, &spet, "\\output 例程");
    }

    /// 合并段（段尾无空行）：跨段构造不投机，窗口在该段终止。
    #[test]
    fn speculative_matches_with_merged_segments() {
        let mut doc = String::from("\\hsize 300pt\n\\vsize 300pt\n\\parindent 10pt\n");
        doc.push_str(&font_preamble());
        doc.push('\n');
        // 交替：正常段 + "与下段合并"的段（结尾无空行 → 段落跨段闭合）
        for i in 0..10 {
            doc.push_str(&body(i));
            if i % 3 == 1 {
                // 无空行结尾：本段与下一段并入同一段落
                doc.push('\n');
            } else {
                doc.push_str("\n\n");
            }
        }
        doc.push('\n');
        let (seq, seqt) = compile(&doc, false);
        let (spe, spet) = compile(&doc, true);
        assert_same(&seq, &seqt, &spe, &spet, "合并段");
    }

    /// 投机采纳必须拒绝「材料之后改页构建参数」段（第二十刀 Codex review P1）。
    ///
    /// 段内先产出可丢弃顶部胶水（记录进主列表）、再在局部组内改 `\topskip`
    /// 并产出首盒、组尾恢复：段前后状态双中性，旧代码会把 fork 节点流在主线程
    /// 按段前 `\topskip=10pt` 重新注入 → 页首胶水 9pt；顺序路径在组内贡献时
    /// 读到 30pt → 29pt。`adoptable()` 拒绝该标记后窗口终止、主线程顺序执行。
    /// 反事实：去掉 `adoptable()` 的 `!self.param_after_material` → 本测试红。
    #[test]
    fn speculative_rejects_group_topskip_after_material() {
        let mut doc = String::from("\\hsize100pt\\vsize1000pt\\topskip10pt\\parindent0pt\n");
        doc.push_str(&font_preamble());
        doc.push('\n');
        doc.push_str(
            "\\vskip 0pt {\\topskip30pt \\hbox{\\vrule width1pt height1pt depth0pt}}\\par\n\n",
        );
        doc.push_str("\\hbox{\\vrule width1pt height1pt depth0pt}\\par\n");
        let (seq, seqt) = compile(&doc, false);
        let (spe, spet) = compile(&doc, true);
        assert_same(&seq, &seqt, &spe, &spet, "材料后组内改 \\topskip");
        match seq.pages[0].children.first() {
            Some(crate::node::Node::Glue { width, .. }) => assert_eq!(
                *width, 1900544,
                "顺序路径页 0 首胶水应为组内 \\topskip−盒高＝29pt（GT 实测 29.0）"
            ),
            other => panic!("页 0 首节点应为页首胶水，实际 {other:?}"),
        }
    }

    /// 投机编译建立的段缓存必须与 M5 增量路径兼容：`edit` 后仍与全量一致。
    ///
    /// 这是"投机采纳段的缓存与顺序 `execute_segment` 同构"的直接回归锁
    /// （speculate.rs 的 `adopt_spec_result` 注释）——若缓存里的节点流漏了补插
    /// 的段首胶水、或 `entry_ctx` 记错，本测试会红。
    #[test]
    fn speculative_caches_support_incremental_edit() {
        let doc = build_doc(24);
        let mut spe = IncrementalTypesetter::with_tfm_paginated();
        spe.set_speculative(true);
        let base = spe.compile(&doc).expect("投机 compile");
        assert!(!base.pages.is_empty());

        // 用管线自己的分段（含段尾空行归属），改写中间一段。
        let segs = spe.segments().to_vec();
        assert!(segs.len() > 4, "文档段数不足");
        let idx = segs.len() / 2;
        let new_seg = format!(
            "{} EDITED-TAIL-MARKER extra words changing the line breaking of this segment.",
            segs[idx]
        );
        let mut edited_segs = segs.clone();
        edited_segs[idx] = new_seg.clone();
        let edited_doc = edited_segs.concat();

        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let want = full.compile(&edited_doc).expect("编辑后全量");

        let got = spe.edit(idx, &new_seg).expect("增量 edit");
        assert_eq!(
            format!("{:?}", want.pages),
            format!("{:?}", got.pages),
            "投机缓存 + edit 的页面节点流"
        );
        assert_eq!(want.page_counts, got.page_counts, "页号链");
        assert_eq!(want.fonts.len(), got.fonts.len(), "字体表规模");
    }

    /// 真实 LaTeX 文档（发行 `latex.fmt` + TeX 树资产）下的投机一致性：
    /// `\documentclass{article}` + 多章节 + 多段正文 + 显示公式。
    ///
    /// 导言、章节与正文宏段走顺序路径；独立竖直间距段可采纳。
    /// 大间距覆盖更频繁的断页场景，锁定输出例程的采纳时机。
    #[test]
    fn speculative_matches_on_real_latex_document() {
        let Some((root, state)) = latex_assets() else {
            return;
        };
        let mut src = String::from("\\documentclass{article}\n\\begin{document}\n");
        for i in 0..12 {
            src.push_str("\\vskip 120pt\n\n");
            src.push_str(&format!("\\section{{Section {i}}}\n\n"));
            src.push_str(&body(i));
            src.push_str("\n\n");
            if i % 3 == 1 {
                src.push_str("$$\\int_0^1 x^2 \\,dx = \\frac{1}{3}$$\n\n");
            }
        }
        src.push_str("\\end{document}\n");

        let mut seq = latex_inc(&root, state.clone());
        let a = seq.compile(&src).expect("顺序 LaTeX 编译");
        let mut spe = latex_inc(&root, state);
        spe.set_speculative(true);
        let b = spe.compile(&src).expect("投机 LaTeX 编译");

        assert!(!a.pages.is_empty(), "LaTeX 文档应产出页面");
        assert_eq!(a.pages.len(), b.pages.len(), "页数");
        for (i, (x, y)) in a.pages.iter().zip(b.pages.iter()).enumerate() {
            assert_eq!(format!("{x:?}"), format!("{y:?}"), "第 {i} 页节点流");
        }
        assert_eq!(a.page_counts, b.page_counts, "页号链");
        assert_eq!(a.fonts.len(), b.fonts.len(), "字体表规模");
        assert_eq!(format!("{:?}", a.fonts), format!("{:?}", b.fonts), "字体表");
        assert_eq!(seq.transcript(), spe.transcript(), "转录");
        eprintln!("[spec] LaTeX 文档投机统计 = {:?}", spe.stats());
        assert!(spe.stats().adopted > 0, "LaTeX 文档应有投机采纳段");
    }

    /// 载入发行 LaTeX 资产（`assets/fmt/latex.fmt` + `assets/tex-minimal/tex`）；
    /// 缺失返回 `None`（与 `incremental_tests::latex_assets` 同口径）。
    fn latex_assets() -> Option<(std::path::PathBuf, ntex_core::expand::FmtState)> {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let fmt_path = root.join("fmt/latex.fmt");
        if !fmt_path.is_file() || !root.join("tex-minimal/tex").is_dir() {
            eprintln!("跳过：发行资产不在 {}", root.display());
            return None;
        }
        let bytes = std::fs::read(&fmt_path).expect("读 latex.fmt");
        let state = ntex_format::load(&mut &bytes[..]).expect("解码 latex.fmt");
        Some((root, state))
    }

    /// LaTeX 口径的增量器（UTF-8 直写 + fmt 导入 + 发行 TeX 树搜索链）。
    fn latex_inc(
        root: &std::path::Path,
        state: ntex_core::expand::FmtState,
    ) -> IncrementalTypesetter {
        let mut ts = IncrementalTypesetter::with_tfm_paginated();
        ts.set_utf8_input(true);
        ts.set_vfs(latex_vfs(root));
        ts.import_state(state);
        ts
    }

    /// 发行 TeX 树 → VFS（搜索链最小版）。
    fn latex_vfs(root: &std::path::Path) -> Box<dyn ntex_io::Vfs> {
        let tex = root.join("tex-minimal/tex");
        let mut vfs = ntex_io::SearchPathVfs::new(Box::new(ntex_io::LocalVfs));
        vfs.push_path(tex.to_string_lossy().into_owned());
        vfs.push_path(tex.join("latex/base").to_string_lossy().into_owned());
        for sub in ["latex", "generic"] {
            let Ok(rd) = std::fs::read_dir(tex.join(sub)) else {
                continue;
            };
            for entry in rd.flatten() {
                if entry.path().is_dir() {
                    vfs.push_path(entry.path().to_string_lossy().into_owned());
                }
            }
        }
        Box::new(vfs)
    }
    /// fork 录制时未用的类，在窗口内前段被采纳后变成已用，采纳时须再验。
    #[test]
    fn speculative_late_insert_regs_use_live_classes() {
        use crate::typeset::{sink_builder, speculate_segment, StateSnapshot};
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.compile("\\count200=1000 \\dimen201=1pt\\skip202=1pt\n\n")
            .unwrap();
        let state = StateSnapshot::capture(&inc.expander);
        let builder = sink_builder(&mut inc.expander).clone();
        let side = builder.side_effects();
        let result = speculate_segment(
            &inc.expander,
            &builder,
            &state,
            &side,
            &inc.fonts,
            "{\\count200=2000 \\dimen201=2pt\\skip202=2pt\\vskip0pt}\n\n",
        );
        // 三类赋值在材料前；只有组尾恢复才构成 late 证据。
        assert_eq!(
            result.late_insert_regs,
            [200, 201, 202].into_iter().collect()
        );
        assert!(!result.param_after_material);
        assert!(result.adoptable(&builder.page_state.used_insert_classes));
        for class in [200, 201, 202] {
            let live = [class].into_iter().collect();
            assert!(!result.adoptable(&live), "活类 {class} 应拒绝投机采纳");
        }
        assert!(result.adoptable(&[203].into_iter().collect()));
    }
}
