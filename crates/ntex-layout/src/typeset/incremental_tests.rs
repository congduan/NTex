// ---------- 测试分片：incremental_tests.rs（M5 阶段三：端到端增量排版） ----------
//
// 铁律：编辑 1 段后的增量 DVI 与全量 DVI **逐位一致**。比较口径三重：
// 1. 管线增量 `edit` == 现有全量路径 `Typesetter::typeset_dvi`（字节级口径见 ntex-dvi 测试）；
// 2. 管线增量 `edit` == 管线全新 `compile`（编辑后文档）；
// 3. 管线 `compile` == 现有全量路径（管线自身未偏离引擎语义）。
// 文档为真实排版（TFM 度量 + 行内/显示公式 + 列表 + 多页断页）。

#[cfg(test)]
mod incremental_tests {
    use crate::typeset::{DepFlags, IncrementalTypesetter, Typesetter};
    use std::time::Instant;

    /// 定位含 cmr10.tfm 的目录：NTEX_TFM_DIR 已指到即用；否则试 ~/.ntex-fonts。
    /// 找不到时不覆盖环境（文档退化为 nullfont 全零度量，逐位一致仍成立）。
    fn ensure_tfm_dir() {
        // 并行测试竞态防护（2026-09-12）：set_var 在多线程下是数据竞争
        //（Rust 2024 起标 unsafe）——13 例增量测试并行偶发 0 页即此因
        //（NTEX_TFM_DIR 被并发写坏 → 字体度量退化 → 分页数翻转）。
        // OnceLock 只初始化一次；首次成功后再无 set_var 调用。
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

    /// cmr10 可用时的导言（真实度量 + 数学字体族）；不可用时返回空串
    /// （字符用 nullfont 全零度量，管线/全量同样退化，比较口径不变）。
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

    /// 词表（真实排版的填充文本；确定性）。
    const WORDS: [&str; 24] = [
        "the", "engine", "keeps", "checkpoint", "each", "paragraph", "boundary", "editing",
        "segment", "only", "retypesets", "affected", "lines", "reassembles", "pages", "glue",
        "penalty", "breakpoint", "boxes", "baseline", "measure", "width", "height", "depth",
    ];

    /// 第 `i` 段正文（确定性伪随机组句；`revise` 注入标记词）。
    fn body(i: usize, revise: bool) -> String {
        let mut s = String::new();
        for sent in 0..4 {
            for w in 0..10 {
                let word = WORDS[(i * 7 + sent * 3 + w * 5) % WORDS.len()];
                s.push_str(word);
                s.push(' ');
            }
            if revise && sent == 1 {
                s.push_str("REVISED ");
            }
            s.pop();
            s.push_str(". ");
        }
        s
    }

    /// 生成多页真实排版文档：`n_para` 个正文段，穿插行内公式/显示公式/列表。
    fn build_doc(n_para: usize) -> String {
        let mut s = String::new();
        s.push_str("\\hsize 300pt\n\\vsize 320pt\n\\parindent 20pt\n");
        s.push_str(&font_preamble());
        s.push_str("\\def\\topic#1{\\par\\vskip 6pt\\noindent #1\\par}\n");
        s.push('\n');
        for i in 0..n_para {
            match i % 7 {
                // 列表段：3 个条目（hangindent 条目排版）
                3 => {
                    for k in 0..3 {
                        s.push_str(&format!(
                            "\\hangindent 20pt\\hangafter 1\\noindent --{} item {} {}\n\n",
                            WORDS[(i + k) % WORDS.len()],
                            i,
                            k
                        ));
                    }
                }
                // 显示公式段：公式独立成行（上下间距 + 公式盒参与断页）
                5 => {
                    s.push_str(&body(i, false));
                    s.push_str("\n$${a \\over b} + x_i = y_i$$\n");
                    s.push_str(&body(i + 1, false));
                    s.push_str("\n\n");
                }
                // 行内公式段
                2 => {
                    s.push_str(&body(i, false));
                    s.push_str(" Inline math $x_i + y_i = z_i$ ends here.\n\n");
                }
                _ => {
                    s.push_str(&body(i, false));
                    s.push_str("\n\n");
                }
            }
            if i % 9 == 0 {
                s.push_str(&format!("\\topic{{Section {}}}\n\n", i / 9));
            }
        }
        s
    }

    /// 参考输出：页面列表 + 字体表——`write_dvi(pages, fonts)` 的全部输入，
    /// 二者一致 ⇒ DVI 字节一致（确定性纯函数）。字节级铁律另由 ntex-dvi 的
    /// `tests/incremental_dvi.rs` 直接比较 DVI 字节（dev 依赖环使本模块不能
    /// 链接 ntex-dvi：lib 会被构建两次、类型不互通）。
    type Doc = (
        Vec<std::rc::Rc<crate::node::BoxNode>>,
        Vec<ntex_font::FontMetrics>,
    );

    /// 节点层逐位一致断言。
    fn assert_doc_eq(out: &super::CompileOutput, reference: &Doc, ctx: String) {
        assert_eq!(
            &out.pages, &reference.0,
            "{ctx}: 页面列表不一致（增量 != 全量）"
        );
        assert_eq!(&out.fonts, &reference.1, "{ctx}: 字体表不一致");
    }

    /// 现有全量路径（`Typesetter::typeset_dvi`）。
    fn full_path(src: &str) -> Doc {
        let mut ts = Typesetter::with_tfm_paginated();
        let (pages, fonts) = ts.typeset_dvi(src).expect("全量排版");
        assert!(pages.len() >= 2, "文档应产出 2 页以上，实际 {} 页", pages.len());
        (pages, fonts)
    }

    /// 管线全量 `compile`。
    fn pipeline_compile(src: &str) -> (IncrementalTypesetter, Doc) {
        let mut it = IncrementalTypesetter::with_tfm_paginated();
        let out = it.compile(src).expect("管线编译");
        assert!(
            out.pages.len() >= 2,
            "文档应产出 2 页以上，实际 {}",
            out.pages.len()
        );
        (it, (out.pages, out.fonts))
    }

    #[test]
    fn leaders_seen_stays_true_across_restore_full() {
        let mut b = super::NodeBuilder::with_pagination(mirror_builder().fonts, true);
        b.append(Node::Box(BoxNode::new_hbox(Vec::new())));
        assert!(!b.leaders_seen);
        let boundary = super::LayoutBoundary::capture(&mut b);
        b.append(Node::Leaders {
            kind: LeadersKind::Leaders,
            inner: Box::new(Node::Rule {
                width: 10,
                height: 1,
                depth: 0,
            }),
            width: 10,
            stretch: 0,
            shrink: 0,
            stretch_order: Default::default(),
            shrink_order: Default::default(),
        });
        assert!(b.leaders_seen);
        boundary.restore_full(&mut b);
        assert!(b.leaders_seen, "整体回滚不得清除血缘引导符标志");
    }

    #[test]
    fn insert_accumulate_no_insert_keeps_children_shared() {
        let mut b = mirror_builder();
        let p = BoxNode::new_vbox(vec![
            Node::Box(BoxNode::new_hbox(Vec::new())),
            Node::Glue {
                name: None,
                width: 0,
                stretch: 0,
                shrink: 0,
                stretch_order: Default::default(),
                shrink_order: Default::default(),
            },
        ]);
        let before = p.children.clone();
        let p2 = b.insert_accumulate(p.clone());
        assert!(std::rc::Rc::ptr_eq(&before, &p2.children));
        assert_eq!(p2, p);
    }

    /// 测试用残留检查：递归面**宽于**生产 `has_leaders`（后者只下降 `Node::Box`）——
    /// 另外下降 `Ins.body` / `Adjust.body` / `Discretionary{pre,post,replace}`，
    /// 故意让断言比生产物化范围更严（若这些子节点里残留 Leaders，锁先红而不是放水）。
    fn contains_leaders(nodes: &[Node]) -> bool {
        nodes.iter().any(|n| match n {
            Node::Leaders { .. } => true,
            Node::Box(b) | Node::Ins { body: b, .. } | Node::Adjust { body: b } => {
                contains_leaders(&b.children)
            }
            Node::Discretionary { pre, post, replace } => {
                contains_leaders(pre) || contains_leaders(post) || contains_leaders(replace)
            }
            _ => false,
        })
    }

    #[test]
    fn leaders_materialized_even_after_reuse_injection() {
        let mut doc = String::from("\\hsize 100pt\\vsize 40pt\\parindent 0pt\n");
        doc.push_str(&font_preamble());
        doc.push_str("\n\n");
        for i in 0..24 {
            if i % 2 == 0 {
                doc.push_str("\\hbox to 50pt{\\leaders\\hrule height 1pt\\hfill}\\vskip 10pt\n\n");
            } else {
                doc.push_str("\\hbox{ordinary}\\vskip 10pt\n\n");
            }
        }
        let (mut it, base) = pipeline_compile(&doc);
        assert!(base.0.iter().all(|p| !contains_leaders(&p.children)));
        assert!(super::sink_builder(&mut it.expander).leaders_seen);
        assert!(it
            .cache
            .iter()
            .flatten()
            .any(|c| contains_leaders(&c.contrib)));
        let segments = it.segments().to_vec();
        let leaders_seg = segments
            .iter()
            .position(|s| s.contains("leaders"))
            .expect("存在引导符段");
        let k = segments
            .iter()
            .position(|s| s.contains("ordinary"))
            .unwrap();
        let replacement = segments[k].replace("ordinary", "revised");
        let out = it.edit(k, &replacement).expect("编辑普通段");
        let edited = replace_segment(&doc, &segments, k, &replacement);
        let (mut fresh, reference) = pipeline_compile(&edited);
        assert_doc_eq(&out, &reference, "引导符缓存重注入".to_string());
        assert_doc_eq(&out, &full_path(&edited), "引导符全量路径".to_string());
        assert_eq!(
            super::sink_builder(&mut it.expander).shipped_page_counts(),
            super::sink_builder(&mut fresh.expander).shipped_page_counts()
        );
        assert!(it.stats().reused > 0, "必须实际重注入缓存段");
        assert_eq!(
            it.last_rejects()[leaders_seg],
            None,
            "含引导符的缓存段应走复用（不应被拒绝重算）"
        );
        assert!(
            it.cache[leaders_seg]
                .as_ref()
                .is_some_and(|c| contains_leaders(&c.contrib)),
            "含引导符的缓存段复用后缓存贡献应仍含引导符"
        );
        assert!(out.pages.iter().all(|p| !contains_leaders(&p.children)));
        assert!(super::sink_builder(&mut it.expander).leaders_seen);
    }

    /// 段 `k` 在文档中的字节区间（各段拼接与原文逐字节一致——segmentize 不变式）。
    fn segment_span(segments: &[String], k: usize) -> std::ops::Range<usize> {
        let mut start = 0;
        for (i, s) in segments.iter().enumerate() {
            if i == k {
                return start..start + s.len();
            }
            start += s.len();
        }
        panic!("段下标 {k} 越界（共 {} 段）", segments.len());
    }

    /// 把文档第 `k` 段替换为 `new_text`（编辑后参考文档）。
    fn replace_segment(doc: &str, segments: &[String], k: usize, new_text: &str) -> String {
        let span = segment_span(segments, k);
        let mut out = String::with_capacity(doc.len());
        out.push_str(&doc[..span.start]);
        out.push_str(new_text);
        out.push_str(&doc[span.end..]);
        out
    }

    /// 按段下标**降序**在原文上替换多段（先换靠后的段不动靠前段的偏移；管线
    /// 段列表保持固定切分，故以原文段界为基准的降序替换即参考文档）。
    fn replace_segments(doc: &str, segments: &[String], edits: &[(usize, String)]) -> String {
        let mut ordered: Vec<(usize, &String)> = edits.iter().map(|(k, t)| (*k, t)).collect();
        ordered.sort_by_key(|a| std::cmp::Reverse(a.0));
        let mut current = doc.to_string();
        for (k, t) in ordered {
            current = replace_segment(&current, segments, k, t);
        }
        current
    }

    /// 编辑第 `k` 段（改正文措辞，状态中性）：三重口径逐位一致 + 复用发生。
    fn assert_edit_matches_full(n_para: usize, k: usize) {
        let doc = build_doc(n_para);
        let (mut it, dvi0) = pipeline_compile(&doc);
        assert_eq!(
            dvi0,
            full_path(&doc),
            "口径 3：管线全量 != 引擎全量（{n_para} 段文档）"
        );
        let segments = it.segments().to_vec();
        let seg_count = segments.len();
        // 编辑后文本：同段长度的正文 + REVISED 标记（状态中性，页面断点可能后移）
        let new_text = format!("{}\n", body(k, true));
        let out = it.edit(k, &new_text).expect("编辑合法段");
        let doc_edited = replace_segment(&doc, &segments, k, &new_text);
        assert_doc_eq(
            &out,
            &full_path(&doc_edited),
            format!("口径 1：增量 != 全量（编辑第 {k}/{seg_count} 段）"),
        );
        let (_, dvi_full) = pipeline_compile(&doc_edited);
        assert_doc_eq(
            &out,
            &dvi_full,
            format!("口径 2：增量 != 管线全量（编辑第 {k}/{seg_count} 段）"),
        );
        assert!(
            it.stats().reused > 0,
            "改正文编辑应复用其后各段缓存（实际 reused={}）",
            it.stats().reused
        );
    }

    #[test]
    fn pipeline_compile_matches_full_path() {
        let doc = build_doc(30);
        let (_, dvi) = pipeline_compile(&doc);
        assert_eq!(dvi, full_path(&doc), "口径 3：管线全量 != 引擎全量");
    }

    #[test]
    fn edit_first_macro_section_matches_full() {
        // 首段（导言/宏定义段）：改 \hsize —— 状态偏差，其后保守全量重排，
        // 但仍须与全量逐位一致。段 0 是整个导言（\hsize/\font/\def 连成一段），
        // 编辑须保留字体与 \topic 定义、只改 \hsize——删掉它们文档退化为
        // nullfont，全量参考本身不足 2 页，断言口径失效。
        let doc = build_doc(24);
        let (mut it, _) = pipeline_compile(&doc);
        let segments = it.segments().to_vec();
        let original_preamble = segments[0].clone();
        let new_preamble = original_preamble.replace("\\hsize 300pt", "\\hsize 280pt");
        assert_ne!(new_preamble, original_preamble, "导言应含 \\hsize 300pt 待改");
        let out = it.edit(0, &new_preamble).expect("编辑段 0");
        let doc_edited = replace_segment(&doc, &segments, 0, &new_preamble);
        assert_doc_eq(&out, &full_path(&doc_edited), "首段宏定义编辑：增量 != 全量".to_string());
    }

    #[test]
    fn edit_first_body_paragraph_matches_full() {
        assert_edit_matches_full(30, 2);
    }

    #[test]
    fn edit_middle_paragraph_matches_full() {
        assert_edit_matches_full(30, 12);
    }

    #[test]
    fn edit_last_paragraph_matches_full() {
        let doc = build_doc(30);
        let (mut it, _) = pipeline_compile(&doc);
        let segments = it.segments().to_vec();
        let last = segments.len() - 1;
        let new_text = format!("{}\n", body(last, true));
        let out = it.edit(last, &new_text).expect("编辑末段");
        let doc_edited = replace_segment(&doc, &segments, last, &new_text);
        assert_doc_eq(&out, &full_path(&doc_edited), "末段编辑：增量 != 全量".to_string());
    }

    /// M5 阶段六第四刀回归锁：已 shipout 页面以**共享句柄**交付，不是深拷贝。
    ///
    /// 两条断言分别锁住两种退化：
    /// - 交付后仍有第二份引用（builder 侧 shipped 与 `CompileOutput` 同源分配）；
    /// - 编辑后未被回滚截断覆盖的前缀页与上一轮输出**指针相同**（复用路径上
    ///   没有重新分配整页树）。
    #[test]
    fn shipped_pages_shared_not_deep_copied() {
        let doc = build_doc(60);
        let mut it = IncrementalTypesetter::with_tfm_paginated();
        let first = it.compile(&doc).expect("管线编译");
        assert!(first.pages.len() >= 2, "文档应产出多页");
        for (i, p) in first.pages.iter().enumerate() {
            assert!(
                std::rc::Rc::strong_count(p) >= 2,
                "第 {i} 页应是共享句柄（builder 与输出同源），实得引用计数 {}",
                std::rc::Rc::strong_count(p)
            );
        }

        let segments = it.segments().to_vec();
        let mid = segments.len() / 2;
        let new_text = format!("{}\n", body(mid, true));
        assert_ne!(new_text, segments[mid], "中段替换文本应与原文不同");
        let out = it.edit(mid, &new_text).expect("编辑中段");

        let shared = first
            .pages
            .iter()
            .zip(out.pages.iter())
            .filter(|(a, b)| std::rc::Rc::ptr_eq(a, b))
            .count();
        assert!(
            shared > 0,
            "编辑后未复用任何共享页（前缀页应共享同一分配）"
        );

        // 共享不影响语义：仍与全量逐位一致。
        let doc_edited = replace_segment(&doc, &segments, mid, &new_text);
        assert_doc_eq(
            &out,
            &full_path(&doc_edited),
            "共享页：增量 != 全量".to_string(),
        );
    }

    #[test]
    fn edit_math_and_list_paragraphs_match_full() {
        // 含公式/列表的段（build_doc 里 i%7 == 2/3/5 的段）逐个编辑并还原
        let doc = build_doc(30);
        let (mut it, _) = pipeline_compile(&doc);
        let segments = it.segments().to_vec();
        let mut checked = 0;
        for k in 0..segments.len() {
            let seg = segments[k].clone();
            let is_math = seg.contains('$');
            let is_list = seg.contains("\\hangindent");
            if !is_math && !is_list {
                continue;
            }
            let new_text = if is_list {
                format!(
                    "\\hangindent 20pt\\hangafter 1\\noindent --{} item {} 9\n",
                    WORDS[k % WORDS.len()],
                    k
                )
            } else {
                format!("{} Revised math $p_q + r_s = t_u$ here.\n", body(k, true))
            };
            let out = it.edit(k, &new_text).expect("编辑公式/列表段");
            let doc_edited = replace_segment(&doc, &segments, k, &new_text);
            assert_doc_eq(
                &out,
                &full_path(&doc_edited),
                format!("公式/列表段编辑（段 {k}）：增量 != 全量"),
            );
            // 还原回基线文本：应回到基线（复用链反转方向后再用的检验）
            let back = it.edit(k, &seg).expect("还原段");
            assert_doc_eq(&back, &full_path(&doc), format!("还原后应回到基线（段 {k}）"));
            checked += 1;
        }
        assert!(checked >= 3, "应至少覆盖 3 个公式/列表段，实际 {checked}");
    }

    /// 共享贡献经历两轮复用注入后，缓存仍可重放且与全量逐节点/字体一致。
    #[test]
    fn shared_children_survive_two_reuse_injections() {
        let doc = build_doc(26);
        let (mut it, _) = pipeline_compile(&doc);
        let segments = it.segments().to_vec();
        let mut edits = Vec::new();
        for k in [4, 5] {
            let new_text = format!("{}\n", body(k + 100, true));
            let out = it.edit(k, &new_text).expect("共享贡献连续编辑");
            assert!(it.stats().reused > 0, "两轮均须实际复用贡献");
            edits.push((k, new_text));
            let current = replace_segments(&doc, &segments, &edits);
            assert_doc_eq(&out, &full_path(&current), format!("共享贡献第 {k} 段编辑"));
            let (_, fresh) = pipeline_compile(&current);
            assert_doc_eq(&out, &fresh, "共享贡献与全新管线一致".into());
        }
    }

    #[test]
    fn consecutive_edits_match_full() {
        let doc = build_doc(26);
        let (mut it, _) = pipeline_compile(&doc);
        let segments = it.segments().to_vec();
        // 累积编辑的参考文档 = 原文按**原始段界**替换各被编辑段后的拼接（管线段
        // 列表保持固定切分、只换段文本，故逐段拼接即参考文档）。不能对逐次编辑的
        // `current` 串按原始段 span 顺序替换——前一次替换改变段长后，后续段的字节
        // 偏移已漂移，顺序替换会写到错位处、污染参考。
        let mut edits: Vec<(usize, String)> = Vec::new();
        for k in [4usize, 5, 6, 11, 3, 20] {
            if k >= segments.len() {
                continue;
            }
            let new_text = format!("{}\n", body(k + 100, true));
            let out = it.edit(k, &new_text).expect("连续编辑");
            edits.push((k, new_text));
            // 从原文重建：被编辑段 span 互不相交，按段下标**降序**替换即可（先换
            // 靠后的段不动靠前段的偏移）。注意不能 `iter().rev()`——那是反转编辑
            // 顺序（编辑可非单调，如 4,5,6,11,3），须按段下标排序降序。
            let mut current = doc.clone();
            let mut ordered: Vec<(usize, &String)> = edits.iter().map(|(k, t)| (*k, t)).collect();
            ordered.sort_by_key(|a| std::cmp::Reverse(a.0));
            for (kk, tt) in ordered {
                current = replace_segment(&current, &segments, kk, tt);
            }
            assert_doc_eq(
                &out,
                &full_path(&current),
                format!("连续编辑第 {k} 段后：增量 != 全量"),
            );
        }
    }

    #[test]
    fn repeated_same_edit_is_stable() {
        let doc = build_doc(18);
        let (mut it, dvi0) = pipeline_compile(&doc);
        let segments = it.segments().to_vec();
        let k = 3;
        let original = segments[k].clone();
        let new_text = format!("{}\n", body(k, true));
        let doc_edited = replace_segment(&doc, &segments, k, &new_text);
        let dvi_edited_full = full_path(&doc_edited);
        for round in 0..3 {
            let out = it.edit(k, &new_text).expect("重复编辑");
            assert_doc_eq(&out, &dvi_edited_full, format!("第 {round} 轮重复编辑偏离全量"));
        }
        // 还原回原文：应回到基线
        let back = it.edit(k, &original).expect("还原段");
        assert_doc_eq(&back, &dvi0, "还原后应回到基线".to_string());
    }

    #[test]
    fn errors_do_not_panic_and_pipeline_stays_usable() {
        let doc = build_doc(12);
        let (mut it, _) = pipeline_compile(&doc);
        let segments = it.segments().to_vec();
        // 越界 / 未编译：报错不 panic
        assert!(it.edit(999, "x").is_err(), "越界编辑应报错");
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        assert!(fresh.edit(0, "x").is_err(), "未编译编辑应报错");
        // 错误段（双重上标 $x_i^2^3$ 的数学错误）→ 报错，管线随后仍可继续编辑。
        // 注：\undefinedcs 在本引擎是软错误（写转录、当 \relax 继续，不终止），
        // \font 指向不存在的字体也是软错误（引擎延迟加载/加载失败不终止）——
        // 不能作为"执行报错"样本；让 run() 返回 Err 的是扫描级错误（如双重上标）。
        let broken = "This paragraph has $x_i^2^3$ inside.\n".to_string();
        if it.edit(5, &broken).is_err() {
            let good = format!("{}\n", body(5, true));
            let out = it.edit(5, &good).expect("错误恢复后可继续编辑");
            let doc_edited = replace_segment(&doc, &segments, 5, &good);
            assert_doc_eq(&out, &full_path(&doc_edited), "错误恢复后：增量 != 全量".to_string());
        } else {
            panic!("双重上标应使该段执行报错");
        }
    }

    /// M5 阶段五基准（#[ignore]：release 下运行）——
    /// `cargo test --release -p ntex-layout --lib bench_edit_paragraph_vs_full -- --ignored --nocapture`
    ///
    /// 多页真实排版文档，两类编辑各测一轮（增量 vs 全量耗时与加速比、复用段数）：
    /// - 场景 A（改正文 1 段）：状态中性路径，阶段三已覆盖，作对照；
    /// - 场景 B（改宏体段）：阶段三在状态偏差下其后各段**整体重排**（复用 0、
    ///   耗时 ≈ 全量），阶段四依赖判定后仅引用该宏的段重排——提升即阶段四交付；
    ///   阶段五再把判定链开销压到墙钟转正（增量 < 全量）。
    ///
    /// 实测（release，120 段文档 / 2GB VM，2026-09-03）：
    /// - 阶段四：A 全量 56 ms / 增量 201 ms（0.3x，复用 107/169）；B 全量 33 ms /
    ///   增量 164 ms（0.2x，复用 60/121）——判定链每段整份状态拷贝支配。
    /// - 阶段五：A 全量 58 ms / **增量 13.6 ms（4.3x）**，复用 111/169（执行 2）；
    ///   B 全量 35 ms / **增量 30.3 ms（1.1x）**，复用 60/121（执行 61）。
    ///
    /// 阶段五的削减点：盒子寄存器文件 `Rc` 共享 + 写时复制（32768 槽不再随
    /// 边界克隆/副作用对齐/闸比较每段复制）、链偏差跨段携带（逐段全量扫描 →
    /// 执行段后一次）、段边界两档化（每段只留副作用字段快照，回滚点按 1/8 密度）。
    /// B 的剩余大头是执行段本身的排版 + post expand 检查点捕获（见模块头
    /// "仍存边界"）。
    #[test]
    #[ignore]
    fn bench_edit_paragraph_vs_full() {
        let n_para = 120;

        // ---- 场景 A：改正文 1 段（状态中性） --------------------------------
        {
            let doc = build_doc(n_para);
            let mid = n_para / 2;
            let (probe, _) = pipeline_compile(&doc);
            let segments = probe.segments().to_vec();
            let new_text = format!("{}\n", body(mid, true));
            let doc_edited = replace_segment(&doc, &segments, mid, &new_text);
            // 基线：编辑后文档全新排版（现有全量路径）
            let t = Instant::now();
            let reference = {
                let mut ts = Typesetter::with_tfm_paginated();
                let (pages, fonts) = ts.typeset_dvi(&doc_edited).expect("全量排版");
                (pages, fonts)
            };
            let full = t.elapsed();
            // 增量：编译基线文档 → 编辑中段 → 增量重生
            let (mut it, _) = pipeline_compile(&doc);
            let seg_count = it.segments().len();
            if std::env::var_os("NTEX_INCR_PROFILE").is_some() {
                super::incr_phase_reset();
            }
            let t = Instant::now();
            let out = it.edit(mid, &new_text).expect("增量编辑");
            let inc = t.elapsed();
            if std::env::var_os("NTEX_INCR_PROFILE").is_some() {
                super::incr_phase_report();
            }
            assert_eq!(&out.pages, &reference.0, "基准口径 A：增量 != 全量（页面）");
            assert_eq!(&out.fonts, &reference.1, "基准口径 A：增量 != 全量（字体表）");
            let n_pages = out.pages.len();
            let ratio = full.as_secs_f64() / inc.as_secs_f64().max(1e-9);
            println!("── 场景 A 改正文 1 段（{seg_count} 段 / {n_pages} 页）───────────────");
            println!("全量：{:>9.2} ms", full.as_secs_f64() * 1e3);
            println!(
                "增量：{:>9.2} ms  加速 {:>6.1}x  复用 {}/{}（执行 {}）",
                inc.as_secs_f64() * 1e3,
                ratio,
                it.stats().reused,
                seg_count,
                it.stats().executed
            );
        }

        // ---- 场景 B：改宏体段（依赖判定：仅引用段重排） ----------------------
        {
            let macro_doc = build_macro_doc(n_para);
            let (probe, _) = pipeline_compile(&macro_doc);
            let segments = probe.segments().to_vec();
            let new_preamble = segments[0].replace(GREET_VARIANTS[0], GREET_VARIANTS[1]);
            assert_ne!(new_preamble, segments[0], "导言应含 \\greet 宏体待改");
            let doc_edited = replace_segment(&macro_doc, &segments, 0, &new_preamble);
            let t = Instant::now();
            let reference = {
                let mut ts = Typesetter::with_tfm_paginated();
                let (pages, fonts) = ts.typeset_dvi(&doc_edited).expect("全量排版");
                (pages, fonts)
            };
            let full = t.elapsed();
            let (mut it, _) = pipeline_compile(&macro_doc);
            let seg_count = it.segments().len();
            let profile = std::env::var_os("NTEX_INCR_PROFILE").is_some();
            if profile {
                super::incr_phase_reset();
            }
            let t = Instant::now();
            let out = it.edit(0, &new_preamble).expect("增量编辑宏体段");
            let inc = t.elapsed();
            if profile {
                super::incr_phase_report();
            }
            assert_eq!(&out.pages, &reference.0, "基准口径 B：增量 != 全量（页面）");
            assert_eq!(&out.fonts, &reference.1, "基准口径 B：增量 != 全量（字体表）");
            let n_pages = out.pages.len();
            let ratio = full.as_secs_f64() / inc.as_secs_f64().max(1e-9);
            let rejected = it.last_rejects().iter().filter(|r| r.is_some()).count();
            println!("── 场景 B 改宏体段（{seg_count} 段 / {n_pages} 页）─────────────────");
            println!("全量：{:>9.2} ms", full.as_secs_f64() * 1e3);
            println!(
                "增量：{:>9.2} ms  加速 {:>6.1}x  复用 {}/{}（执行 {}，其中依赖失效重排 {}）",
                inc.as_secs_f64() * 1e3,
                ratio,
                it.stats().reused,
                seg_count,
                it.stats().executed,
                rejected
            );
            println!(
                "阶段三对照：改宏体 = 状态偏差 → 其后各段整体重排（复用 0 / 执行 {}、耗时 ≈ 全量 \
                 {:.2} ms）；阶段四依赖判定后仅读闭包触及被改宏槽的段重排（{} 段）。",
                seg_count - 1,
                full.as_secs_f64() * 1e3,
                rejected
            );
            println!(
                "剩余开销（见模块头\"仍存边界\"）：执行段的排版本身 + post expand \
                 检查点捕获、注入节点的页面装配重跑。"
            );
        }
        println!("──────────────────────────────────────────────────");
    }


    // ---------- M5 阶段四：排版层依赖判定（宏体编辑省重排） ----------

    /// `\greet` 宏体的两个版本（等长：改宏体尽量不动段内折行形状，把重排归因
    /// 收敛到依赖判定本身）。
    const GREET_VARIANTS: [&str; 2] = [
        "Hello world from the greet macro.",
        "Greetings from the revised macro.",
    ];
    /// `\outer` 宏体的两个版本（宏引宏：`\outer` 体内引用 `\greet`）。
    const OUTER_VARIANTS: [&str; 2] = ["outer wraps it", "outer winds it"];

    /// 宏体编辑场景文档：导言（宏定义段）+ 引用段（`\greet` / `\outer`）+
    /// 纯正文段，多页真实排版。改宏体 = eqtb 宏槽偏差（阶段三收益归零的场景），
    /// 是依赖判定的目标场景。
    fn build_macro_doc(n_para: usize) -> String {
        let mut s = String::new();
        s.push_str("\\hsize 300pt\n\\vsize 320pt\n\\parindent 20pt\n");
        s.push_str(&font_preamble());
        s.push_str(&format!("\\def\\greet{{{}}}\n", GREET_VARIANTS[0]));
        s.push_str(&format!(
            "\\def\\outer{{\\greet\\ {}\\ \\greet}}\n",
            OUTER_VARIANTS[0]
        ));
        s.push('\n');
        for i in 0..n_para {
            match i % 4 {
                0 => s.push_str("\\greet\\ This paragraph uses the greet macro.\n\n"),
                1 => s.push_str("\\outer\\ This paragraph uses the outer macro.\n\n"),
                _ => {
                    s.push_str(&body(i, false));
                    s.push_str("\n\n");
                }
            }
        }
        s
    }

    /// 改宏体段（状态偏差）：引用该宏的段**必**被判依赖失效重排；未引用的纯
    /// 正文段复用缓存节点流；三重口径逐位一致。
    #[test]
    fn edit_macro_body_retypesets_only_referencing_segments() {
        let doc = build_macro_doc(24);
        let (mut it, dvi0) = pipeline_compile(&doc);
        assert_eq!(dvi0, full_path(&doc), "口径 3：管线全量 != 引擎全量");
        let segments = it.segments().to_vec();
        let pre = segments[0].clone();
        let new_preamble = pre.replace(GREET_VARIANTS[0], GREET_VARIANTS[1]);
        assert_ne!(new_preamble, pre, "导言应含 \\greet 宏体待改");
        let out = it.edit(0, &new_preamble).expect("编辑宏体段");
        let doc_edited = replace_segment(&doc, &segments, 0, &new_preamble);
        assert_doc_eq(
            &out,
            &full_path(&doc_edited),
            "口径 1：增量 != 全量（改 \\greet 宏体）".to_string(),
        );
        let (_, dvi_full) = pipeline_compile(&doc_edited);
        assert_doc_eq(
            &out,
            &dvi_full,
            "口径 2：增量 != 管线全量（改 \\greet 宏体）".to_string(),
        );

        // 双口径：引用段依赖失效（读闭包触及被改宏槽，判定必拒）；未引用正文段
        // 至少一个复用（stats + last_rejects 两口径互证）。
        let rejects = it.last_rejects();
        let mut cited = 0;
        let mut body_reused = 0;
        for (k, seg) in segments.iter().enumerate() {
            if seg.contains("\\def") {
                continue;
            }
            if seg.contains("\\greet") {
                cited += 1;
                assert!(
                    rejects[k].is_some(),
                    "引用 \\greet 的段 {k} 应被判重排（实际 {:?}）",
                    rejects[k]
                );
            } else if !seg.contains("\\outer") && rejects[k].is_none() {
                body_reused += 1;
            }
        }
        assert!(cited >= 2, "引用 \\greet 的段样本不足（{cited}）");
        assert!(body_reused > 0, "未引用正文段应复用缓存（reused={}）", it.stats().reused);
    }

    /// 嵌套宏（宏引宏）依赖闭包：改 `\outer` 宏体 → 闭包含 `\outer` 的段重排；
    /// 只引用 `\greet` 的段**不得**因 `\outer` 变化被判依赖失效（允许因排版
    /// 上下文漂移自愈重排——拒绝原因只能是上下文类，不许误报依赖）。
    #[test]
    fn edit_nested_macro_invalidates_only_closure_dependents() {
        let doc = build_macro_doc(24);
        let (mut it, _) = pipeline_compile(&doc);
        let segments = it.segments().to_vec();
        let pre = segments[0].clone();
        let new_preamble = pre.replace(OUTER_VARIANTS[0], OUTER_VARIANTS[1]);
        assert_ne!(new_preamble, pre, "导言应含 \\outer 宏体待改");
        let out = it.edit(0, &new_preamble).expect("编辑嵌套宏体段");
        let doc_edited = replace_segment(&doc, &segments, 0, &new_preamble);
        assert_doc_eq(
            &out,
            &full_path(&doc_edited),
            "嵌套宏体编辑：增量 != 全量".to_string(),
        );
        let rejects = it.last_rejects();
        let mut outer_users = 0;
        let mut greet_only = 0;
        for (k, seg) in segments.iter().enumerate() {
            if seg.contains("\\def") {
                continue;
            }
            if seg.contains("\\outer") {
                outer_users += 1;
                assert!(
                    rejects[k].is_some(),
                    "引用 \\outer 的段 {k} 应被判重排（实际 {:?}）",
                    rejects[k]
                );
            } else if seg.contains("\\greet") {
                greet_only += 1;
                if let Some(r) = rejects[k] {
                    assert!(
                        !r.contains("读依赖闭包"),
                        "只引用 \\greet 的段 {k} 不得因 \\outer 变化被判依赖失效（{r}）"
                    );
                }
            }
        }
        assert!(outer_users >= 2 && greet_only >= 2, "样本不足（{outer_users}/{greet_only}）");
    }

    /// 宏体编辑 + 连续编辑（含编辑"被复用过的正文段"）：偏差路径复用后段边界
    /// 已刷成活状态，后续 `edit` 的回滚点必须是新状态——否则回滚丢掉宏体新值、
    /// 文档退回旧宏输出（阶段四回归锁定）。
    #[test]
    fn macro_edit_then_edit_reused_segment_matches_full() {
        // 逐段复核链偏差锚定（review P0）：本用例横跨多代缓存，是接缝最密的
        // 场景——开启后每个判定前都会全量对拍「携带偏差 == 对本段 record_exp
        // 的实差」，参照漂移立即红。
        super::incr_strict_link(true);
        let doc = build_macro_doc(24);
        let (mut it, dvi0) = pipeline_compile(&doc);
        assert_eq!(dvi0, full_path(&doc), "口径 3：管线全量 != 引擎全量");
        let segments = it.segments().to_vec();
        let preamble = segments[0].clone();
        let greet_new = preamble.replace(GREET_VARIANTS[0], GREET_VARIANTS[1]);
        // ① 改 \greet 宏体（偏差路径；其后正文段走依赖判定复用）
        let out1 = it.edit(0, &greet_new).expect("编辑宏体段");
        let doc1 = replace_segment(&doc, &segments, 0, &greet_new);
        assert_doc_eq(&out1, &full_path(&doc1), "① 改宏体：增量 != 全量".to_string());
        // ② 编辑一个被复用过的纯正文段（回滚点 = 偏差路径刷新过的边界）
        let k = segments
            .iter()
            .position(|s| {
                !s.contains("\\def") && !s.contains("\\greet") && !s.contains("\\outer")
            })
            .expect("存在纯正文段");
        let new_text = format!("{}\n", body(k, true));
        let out2 = it.edit(k, &new_text).expect("编辑被复用过的正文段");
        let doc2 =
            replace_segments(&doc, &segments, &[(0, greet_new.clone()), (k, new_text.clone())]);
        assert_doc_eq(
            &out2,
            &full_path(&doc2),
            "② 再编辑正文段：增量 != 全量（宏体新值须保留）".to_string(),
        );
        // ③ 还原宏体：应回到"基线 + ② 的正文编辑"
        let out3 = it.edit(0, &preamble).expect("还原宏体段");
        let doc3 = replace_segments(&doc, &segments, &[(0, preamble.clone()), (k, new_text.clone())]);
        assert_doc_eq(&out3, &full_path(&doc3), "③ 还原宏体：增量 != 全量".to_string());
        // ④ 代际接缝回归锁（review P0 同款）：宏体新值已活在重放链上，
        // 回滚点之后的段必须先执行一次（把该段缓存刷成新代），再幂等重编该段
        // （入口链偏差相对新代为空）——此后 9..15 的中性段按同步态复用，若把
        // 它们缓存的**旧代** `record_post` 当活状态写进边界 16 的回滚点，下轮
        // 从 16 回滚就丢掉宏体新值。
        //
        // **每步都与全新实例全量编译对拍**（Codex review P1）：只锁终态时，
        // 中间某步若已把增量器带进错误代际、而最后一步恰好把它冲掉，锁会假绿。
        // 参考文档始终按「原文 + 以原文段界为基准的编辑表」重建（`replace_segments`
        // 的 span 按原文段长算，逐次链式替换会错位）。
        let mut applied: Vec<(usize, String)> = vec![(0, preamble.clone()), (k, new_text.clone())];
        let step = |it: &mut IncrementalTypesetter,
                    edit: usize,
                    text: &str,
                    applied: &mut Vec<(usize, String)>,
                    what: &str|
         -> usize {
            let out = it.edit(edit, text).expect(what);
            applied.retain(|(i, _)| *i != edit);
            applied.push((edit, text.to_owned()));
            assert_doc_eq(
                &out,
                &full_path(&replace_segments(&doc, &segments, applied)),
                format!("④ {what}：增量 != 全量"),
            );
            it.stats().delta_realigns
        };
        // 参照对齐机制锁（review P0）：这两步活跃在「新代缓存 + 旧代缓存」交界，
        // 若不按 `record_exp` 身份重锚偏差（沿用旧参照），此处 `delta_realigns`
        // = 0 —— 去掉循环顶部的身份校验即红。
        let n = step(&mut it, k, &segments[k].clone(), &mut applied, "回退正文编辑");
        assert!(n > 0, "跨代重放应触发链偏差重锚，实际 {n}");
        let n = step(&mut it, 0, &greet_new, &mut applied, "恢复宏体新值");
        assert!(n > 0, "跨代重放应触发链偏差重锚，实际 {n}");
        let b8 = format!("{}\n", body(8, true));
        step(&mut it, 8, &b8, &mut applied, "执行边界 8 段（刷新缓存代）");
        step(&mut it, 8, &b8, &mut applied, "幂等重编边界 8 段（入口偏差为空）");
        let k2 = 20;
        let new2 = format!("{}\n", body(k2, true));
        step(
            &mut it,
            k2,
            &new2,
            &mut applied,
            "编辑回滚点之后的段（宏体新值须保留）",
        );
        super::incr_strict_link(false);
    }

    /// 连续宏体编辑：改 `\greet` → 改 `\outer` → 还原，每步与全量逐位一致
    /// （偏差通道与同步通道在同一管线上交替使用）。
    #[test]
    fn consecutive_macro_edits_match_full() {
        let doc = build_macro_doc(20);
        let (mut it, _) = pipeline_compile(&doc);
        let segments = it.segments().to_vec();
        let preamble = segments[0].clone();
        let edits: Vec<(usize, String)> = vec![
            (
                0,
                preamble.replace(GREET_VARIANTS[0], GREET_VARIANTS[1]),
            ),
            (
                0,
                preamble.replace(OUTER_VARIANTS[0], OUTER_VARIANTS[1]),
            ),
            (
                0,
                preamble
                    .replace(GREET_VARIANTS[0], GREET_VARIANTS[1])
                    .replace(OUTER_VARIANTS[0], OUTER_VARIANTS[1]),
            ),
        ];
        let mut applied: Vec<(usize, String)> = Vec::new();
        for (round, (k, text)) in edits.into_iter().enumerate() {
            let out = it.edit(k, &text).expect("连续宏体编辑");
            applied.push((k, text));
            let current = replace_segments(&doc, &segments, &applied);
            assert_doc_eq(
                &out,
                &full_path(&current),
                format!("连续宏体编辑第 {round} 步：增量 != 全量"),
            );
        }
        // 还原全部 → 基线
        let out = it.edit(0, &preamble).expect("还原宏体段");
        assert_doc_eq(&out, &full_path(&doc), "还原后应回到基线".to_string());
    }

    #[test]
    fn dbg_first_diff() {
        let doc = build_doc(6);
        let mut ts = Typesetter::with_tfm_paginated();
        let (fp, _) = ts.typeset_dvi(&doc).expect("全量");
        let mut it = IncrementalTypesetter::with_tfm_paginated();
        let out = it.compile(&doc).expect("管线");
        println!("pages: full={} pipe={}", fp.len(), out.pages.len());
        for (pi, (a, b)) in fp.iter().zip(out.pages.iter()).enumerate() {
            if a == b {
                continue;
            }
            println!("page {pi} differs: dims a=({} {} {}) b=({} {} {})",
                a.width, a.height, a.depth, b.width, b.height, b.depth);
            let ca = sig_list(&a.children, 3);
            let cb = sig_list(&b.children, 3);
            println!("  counts {} vs {}", ca.len(), cb.len());
            for i in 0..ca.len().max(cb.len()) {
                let x = ca.get(i).map(String::as_str).unwrap_or("<none>");
                let y = cb.get(i).map(String::as_str).unwrap_or("<none>");
                if x != y {
                    println!("  first diff at child {i}:\n    full={x}\n    pipe={y}");
                    return;
                }
            }
            return;
        }
    }

    fn sig_list(list: &[crate::node::Node], depth: usize) -> Vec<String> {
        list.iter().enumerate().map(|(i, n)| sig_node(i, n, depth)).collect()
    }

    fn sig_node(i: usize, n: &crate::node::Node, depth: usize) -> String {
        use crate::node::Node::*;
        let head = match n {
            Box(b) => format!("{i}:Box({},{} {},{})", b.width, b.height, b.depth, b.shift),
            Rule { width, height, depth } => format!("{i}:Rule({width},{height},{depth})"),
            Char { charcode, width, .. } => format!("{i}:Char({} {})", charcode, width),
            Ligature { charcode, .. } => format!("{i}:Lig({charcode})"),
            Glue { width, stretch, shrink, stretch_order, .. } => {
                format!("{i}:Glue({width}+{stretch}/{shrink}@{stretch_order})")
            }
            Kern { width } => format!("{i}:Kern({width})"),
            Penalty { penalty } => format!("{i}:Pen({penalty})"),
            Mark { class, text, .. } => format!("{i}:Mark({class:?},{text})"),
            other => format!("{i}:{other:?}"),
        };
        if let Box(b) = n {
            if depth > 0 && !b.children.is_empty() {
                let kids = sig_list(&b.children, depth - 1).join(" | ");
                return format!("{head} [{kids}]");
            }
        }
        head
    }
    // ---------- R1b 前置钉子：SideEffects 镜像 roundtrip ----------
    //
    // side_effects() 的**字段完整性**由编译器保证（SideEffects 结构体字面量
    // 缺字段即编译错）；restore_side_effects 的**遗漏 / 串线**（写了错的来源
    // 字段、或干脆漏写一个字段）编译器抓不到，只能运行时断言。本测试把全部
    // 镜像字段涂成 A 值 → 捕获 → 涂成 B 值 → 恢复，逐字段断言回到 A 值。
    // 铁律：SideEffects 字段增减时，A/B 两组涂值与断言同步增减。

    use crate::node::{BoxNode, FontId, LeadersKind, Node};
    use crate::hyphen::PatternTrie;
    use ntex_core::Glue;

    fn mirror_builder() -> super::NodeBuilder {
        super::NodeBuilder::new(super::Fonts::Fn {
            metrics: |_, _| (0, 0, 0),
            space: |_| Glue::ZERO,
        })
    }

    /// 镜像字段涂成 A 值（全部非默认、彼此可辨）。
    fn paint_a(b: &mut super::NodeBuilder) {
        b.box_state.pending_box = Some(super::PendingBox::VTop);
        b.box_state.pending_kind = Some(super::GroupKind::Output);
        b.box_state.pending_shift = Some(11);
        b.box_state.pending_hshift = Some(33);
        b.box_state.pending_leaders = Some(LeadersKind::Xleaders);
        b.box_state.leaders_box = Some((LeadersKind::Leaders, Node::Kern { width: 7 }));
        b.params = super::Params { parindent: 101, ..Default::default() };
        b.penalty_arrays = [vec![1], vec![2], vec![3], vec![4]];
        b.param_stack = vec![
            super::Params { parindent: 201, ..Default::default() },
            super::Params { parindent: 202, ..Default::default() },
        ];
        b.sfcodes = [0; 256];
        b.sfcodes[b'a' as usize] = 3000;
        b.sfcodes[b'b' as usize] = 3001;
        b.font_stack = vec![FontId(1)];
        b.space_factor = 1001;
        b.noindent_next = true;
        b.align_stack = vec![(super::AlignDir::Halign, super::AlignCtx {
            tabskips: vec![Glue::ZERO],
            stream: vec![],
            cur_cells: vec![],
            cur_col: 1,
            cell_box_saves: None,
            cell_group_depth: 0,
            to: Some(5),
            spread: None,
        })];
        b.last_par_line = 55;
        b.font_cs_names = vec![None, Some("tenrm".into())];
        b.current_font = FontId(3);
        b.page_state.shipout_next = true;
        b.page_state.ship_seq = 5;
        b.page_state.page_counts = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        b.box_state.boxes = std::rc::Rc::new(vec![Some(BoxNode::new_hbox(vec![])), None, None, None]);
        b.box_state.box_saves = vec![(0, 1, None)];
        b.page_state.output_defined = true;
        b.page_state.pending_pages = [BoxNode::new_vbox(vec![])].into();
        b.page_state.write_flush_pending = true;
        b.page_state.page_shipped = true;
        b.math_state.math_style = super::MathStyle::Script;
        b.math_state.pending_script = Some(true);
        b.math_state.sqrt_pending = true;
        b.math_state.radical_pending = Some(7);
        b.math_state.class_pending = Some(super::MathClass::Bin);
        b.math_state.accent_pending = true;
        b.math_state.underline_pending = true;
        b.math_state.overline_pending = true;
        b.math_state.nonscript_pending = true;
        b.math_state.math_fonts = vec![[Some(FontId(1)); 3]; 16];
        b.patterns = PatternTrie::parse(b"ab1c");
        b.hyph_exceptions = vec![(b"abc".to_vec(), vec![0, 2])];
        b.box_state.setbox_target = Some(4);
        b.box_state.setbox_global = true;
        b.box_state.pending_box_spec = Some((Some(10), None));
        b.math_state.predisplay_size = 77;
        b.math_state.after_display = true;
        b.math_state.muskip_params = [
            Glue { width: 196608, ..Glue::ZERO },
            Glue { width: 262144, ..Glue::ZERO },
            Glue { width: 327680, ..Glue::ZERO },
        ];
        b.math_state.muskip_is_mu = [true, false, true];
        b.page_state.marks_top = [(1, "top-a".to_string())].into_iter().collect();
        b.page_state.marks_first = [(1, "first-a".to_string())].into_iter().collect();
        b.page_state.marks_bot = [(1, "bot-a".to_string())].into_iter().collect();
        b.page_state.marks_split_top = [(2, "stop-a".to_string())].into_iter().collect();
        b.page_state.marks_split_first = [(2, "sfirst-a".to_string())].into_iter().collect();
        b.page_state.marks_split_bot = [(2, "sbot-a".to_string())].into_iter().collect();
        b.box_state.lastbox_hold = Some(BoxNode::new_hbox(vec![]));
    }

    /// 镜像字段涂成 B 值（与 A 值逐一不同）。
    fn paint_b(b: &mut super::NodeBuilder) {
        b.box_state.pending_box = Some(super::PendingBox::HBox);
        b.box_state.pending_kind = Some(super::GroupKind::Align);
        b.box_state.pending_shift = Some(-22);
        b.box_state.pending_hshift = Some(-44);
        b.box_state.pending_leaders = Some(LeadersKind::Cleaders);
        b.box_state.leaders_box = Some((LeadersKind::Cleaders, Node::Kern { width: 9 }));
        b.params = super::Params { parindent: 102, ..Default::default() };
        b.penalty_arrays = [vec![11], vec![12], vec![13], vec![14]];
        b.param_stack = vec![super::Params { parindent: 203, ..Default::default() }];
        b.sfcodes = [0; 256];
        b.sfcodes[b'a' as usize] = 4000;
        b.sfcodes[b'b' as usize] = 4001;
        b.font_stack = vec![FontId(1), FontId(2)];
        b.space_factor = 2002;
        b.noindent_next = false;
        b.align_stack = vec![(super::AlignDir::Valign, super::AlignCtx {
            tabskips: vec![],
            stream: vec![],
            cur_cells: vec![],
            cur_col: 2,
            cell_box_saves: None,
            cell_group_depth: 0,
            to: None,
            spread: None,
        })];
        b.last_par_line = 66;
        b.font_cs_names = vec![Some("trip".into())];
        b.current_font = FontId(4);
        b.page_state.shipout_next = false;
        b.page_state.ship_seq = 6;
        b.page_state.page_counts = [10, 9, 8, 7, 6, 5, 4, 3, 2, 1];
        b.box_state.boxes = std::rc::Rc::new(vec![None; 6]);
        b.box_state.box_saves = vec![(0, 1, None), (1, 2, None)];
        b.page_state.output_defined = false;
        b.page_state.pending_pages = [BoxNode::new_vbox(vec![]), BoxNode::new_vbox(vec![])].into();
        b.page_state.write_flush_pending = false;
        b.page_state.page_shipped = false;
        b.math_state.math_style = super::MathStyle::ScriptScript;
        b.math_state.pending_script = Some(false);
        b.math_state.sqrt_pending = false;
        b.math_state.radical_pending = Some(8);
        b.math_state.class_pending = Some(super::MathClass::Rel);
        b.math_state.accent_pending = false;
        b.math_state.underline_pending = false;
        b.math_state.overline_pending = false;
        b.math_state.nonscript_pending = false;
        b.math_state.math_fonts = vec![[Some(FontId(2)); 3]; 16];
        b.patterns = PatternTrie::parse(b"xy2z");
        b.hyph_exceptions = vec![(b"xy".to_vec(), vec![1])];
        b.box_state.setbox_target = Some(5);
        b.box_state.setbox_global = false;
        b.box_state.pending_box_spec = Some((None, Some(20)));
        b.math_state.predisplay_size = 88;
        b.math_state.after_display = false;
        b.math_state.muskip_params = [
            Glue { width: 1, ..Glue::ZERO },
            Glue { width: 2, ..Glue::ZERO },
            Glue { width: 3, ..Glue::ZERO },
        ];
        b.math_state.muskip_is_mu = [false, true, false];
        b.page_state.marks_top = [(1, "top-b".to_string())].into_iter().collect();
        b.page_state.marks_first = [(1, "first-b".to_string())].into_iter().collect();
        b.page_state.marks_bot = [(1, "bot-b".to_string())].into_iter().collect();
        b.page_state.marks_split_top = [(2, "stop-b".to_string())].into_iter().collect();
        b.page_state.marks_split_first = [(2, "sfirst-b".to_string())].into_iter().collect();
        b.page_state.marks_split_bot = [(2, "sbot-b".to_string())].into_iter().collect();
        b.box_state.lastbox_hold = Some(BoxNode::new_vbox(vec![]));
    }

    /// 捕获 → 涂异 → 恢复：52 个镜像字段逐位复原（缺一即败）。
    #[test]
    fn side_effects_roundtrip_restores_every_field() {
        let mut b = mirror_builder();
        paint_a(&mut b);
        let se = b.side_effects();
        paint_b(&mut b);
        b.restore_side_effects(&se, true);

        // 盒封装待定
        assert_eq!(b.box_state.pending_box, Some(super::PendingBox::VTop));
        assert_eq!(b.box_state.pending_kind, Some(super::GroupKind::Output));
        assert_eq!(b.box_state.pending_shift, Some(11));
        assert_eq!(b.box_state.pending_hshift, Some(33));
        assert_eq!(b.box_state.pending_leaders, Some(LeadersKind::Xleaders));
        assert_eq!(
            b.box_state.leaders_box,
            Some((LeadersKind::Leaders, Node::Kern { width: 7 }))
        );
        // 参数 / 字体镜像
        assert_eq!(b.params.parindent, 101);
        assert_eq!(b.penalty_arrays, [vec![1], vec![2], vec![3], vec![4]]);
        assert_eq!(b.param_stack.len(), 2);
        assert_eq!(b.param_stack[1].parindent, 202);
        assert_eq!(b.sfcodes[b'a' as usize], 3000);
        assert_eq!(b.sfcodes[b'b' as usize], 3001);
        assert_eq!(b.font_stack, vec![FontId(1)]);
        assert_eq!(b.space_factor, 1001);
        assert!(b.noindent_next);
        assert_eq!(b.align_stack.len(), 1);
        assert_eq!(b.align_stack[0].0, super::AlignDir::Halign);
        assert_eq!(b.align_stack[0].1.cur_col, 1);
        assert_eq!(b.last_par_line, 55);
        assert_eq!(b.font_cs_names, vec![None, Some("tenrm".to_string())]);
        assert_eq!(b.current_font, FontId(3));
        // 页面 / shipout
        assert!(b.page_state.shipout_next);
        assert_eq!(b.page_state.ship_seq, 5);
        assert_eq!(b.page_state.page_counts, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        assert_eq!(b.box_state.boxes.len(), 4);
        assert!(b.box_state.boxes[0].is_some());
        assert_eq!(b.box_state.box_saves.len(), 1);
        assert!(b.page_state.output_defined);
        assert_eq!(b.page_state.pending_pages.len(), 1);
        assert!(b.page_state.write_flush_pending);
        assert!(b.page_state.page_shipped);
        // 数学
        assert_eq!(b.math_state.math_style, super::MathStyle::Script);
        assert_eq!(b.math_state.pending_script, Some(true));
        assert!(b.math_state.sqrt_pending);
        assert_eq!(b.math_state.radical_pending, Some(7));
        assert_eq!(b.math_state.class_pending, Some(super::MathClass::Bin));
        assert!(b.math_state.accent_pending);
        assert!(b.math_state.underline_pending);
        assert!(b.math_state.overline_pending);
        assert!(b.math_state.nonscript_pending);
        assert_eq!(b.math_state.math_fonts[0], [Some(FontId(1)); 3]);
        assert!(!b.patterns.is_empty());
        // 内容级锁（review 建议）：count 都是 1 区分不开 A/B，直接比 trie。
        assert_eq!(b.patterns, PatternTrie::parse(b"ab1c"));
        assert_eq!(b.hyph_exceptions, vec![(b"abc".to_vec(), vec![0, 2])]);
        assert_eq!(b.box_state.setbox_target, Some(4));
        assert!(b.box_state.setbox_global);
        assert_eq!(b.box_state.pending_box_spec, Some((Some(10), None)));
        assert_eq!(b.math_state.predisplay_size, 77);
        assert!(b.math_state.after_display);
        assert_eq!(b.math_state.muskip_params[0].width, 196608);
        assert_eq!(b.math_state.muskip_params[2].width, 327680);
        assert_eq!(b.math_state.muskip_is_mu, [true, false, true]);
        // marks
        assert_eq!(b.page_state.marks_top.get(&1).map(String::as_str), Some("top-a"));
        assert_eq!(b.page_state.marks_first.get(&1).map(String::as_str), Some("first-a"));
        assert_eq!(b.page_state.marks_bot.get(&1).map(String::as_str), Some("bot-a"));
        assert_eq!(b.page_state.marks_split_top.get(&2).map(String::as_str), Some("stop-a"));
        assert_eq!(b.page_state.marks_split_first.get(&2).map(String::as_str), Some("sfirst-a"));
        assert_eq!(b.page_state.marks_split_bot.get(&2).map(String::as_str), Some("sbot-a"));
        assert!(b.box_state.lastbox_hold.is_some());
        assert_eq!(b.box_state.lastbox_hold.as_ref().map(|x| x.kind), b.box_state.boxes[0].as_ref().map(|x| x.kind));

        // 全结构一致（BoxFile 走指针相等快路径：restore 后共享同一 Rc）
        assert_eq!(b.side_effects(), se);
    }

    /// 长驻增量器连续 `compile` 两份作业：第二份不得因上一份 `\end` 残留的
    /// `ended` 标志而空转——`run` 主循环见 `ended` 立即停（tex.web final_cleanup），
    /// 第二份文档的段全部被跳过 → **恒 0 页**（2026-09-19 现场：ntex-studio 每次
    /// 编辑重编译都会走 `compile`，预览会突然空白）。
    ///
    /// 注意本文件其它用例的文档**不带 `\end`**（靠输入耗尽收尾），故此前未覆盖
    /// 这条路径；studio 的样张（`samples/demo.tex` 等）与真实 LaTeX 源码都以
    /// `\end` 结尾。
    #[test]
    fn recompile_on_same_engine_after_end_is_not_empty() {
        ensure_tfm_dir();
        let src = format!(
            "\\hsize 300pt\n\\vsize 200pt\n{}A paragraph long enough to occupy a line or two \
             of the page.\n\\par\n\\end\n",
            font_preamble()
        );
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        let first = inc.compile(&src).expect("首次编译");
        assert!(!first.pages.is_empty(), "首次编译应有页面");
        let second = inc.compile(&src).expect("二次编译（同一实例）");
        assert_eq!(
            second.pages.len(),
            first.pages.len(),
            "二次编译页数应与首次一致（`\\end` 残留会让主循环空转 → 0 页）"
        );
        // 三次也稳（`ended` 复位是幂等的，且段缓存/边界重建不影响结果）。
        let third = inc.compile(&src).expect("三次编译");
        assert_eq!(third.pages.len(), first.pages.len(), "三次编译页数应稳定");
    }

    /// C 档 LaTeX（2026-09-19，ntex-studio 对齐 Tauri）：`import_state`
    /// （发行 `assets/fmt/latex.fmt`）+ TeX 文件搜索链（发行 `tex-minimal` 树）
    /// 让增量器按 LaTeX 口径排版——**0 页曾是接通前的现场**（`\documentclass`
    /// 未定义、静默排空）。
    ///
    /// 资产缺失即跳过：本用例验证的是"增量器 × fmt 状态"的组合，不是资产分发
    /// 本身（分发由 ntex-tauri 的资产包与 `ntex-dvi --fmt` 覆盖）。
    #[test]
    fn latex_fmt_compile_produces_pages() {
        let Some((root, state)) = latex_assets() else {
            return;
        };
        let src = "\\documentclass{article}\n\\begin{document}\n\\section{Hello}\n\
                   A paragraph of body text.\n\\end{document}\n";
        let mut inc = latex_inc(&root, state);
        let out = inc.compile(src).expect("LaTeX 口径编译（fmt + TeX 树）");
        assert!(
            !out.pages.is_empty(),
            "LaTeX 文档应产出页面（0 页 = 实际按 plain 子集排了：\\documentclass 未定义）"
        );
        // 字体表应含 LaTeX 字体块（cmr10 + 12pt 族的 cmbx12/cmr17 等之一）。
        let names: Vec<&str> = out.fonts.iter().map(|f| f.name.as_str()).collect();
        assert!(
            names.iter().any(|n| n.starts_with("cmr") || n.starts_with("cmbx")),
            "LaTeX 文档应装载 CM 家族字体，实际：{names:?}"
        );
    }

    /// **LaTeX fmt 的断字表补种（2026-10-13 回归锁）**：`.fmt` 只序列化 core
    /// 侧状态，断字表（`PatternTrie`）住排版器跨不进快照 → 恢复后
    /// `\language=0` 无表、长词不断（`facilisissem` 一行溢出右边界、Overfull）。
    /// [`IncrementalTypesetter::set_preload_hyphen`] 在首段前补种内嵌
    /// `hyphen.tex` 后应断词、溢出消失。**A/B 对照**（同源同资产，唯一变量是
    /// 补种开关）——去掉补种（A 段断言）即红。
    #[test]
    fn latex_fmt_hyphen_preload_breaks_long_word() {
        let Some((root, state)) = latex_assets() else {
            return;
        };
        let src = "\\documentclass{book}\n\\begin{document}\n\
                   \\section{Second Section}\n\
                   Lorem ipsum dolor sit amet, consectetuer adipiscing elit.\n\
                   Etiam lobortis facilisissem. Nullam nec mi et neque pharetra sollicitudin.\n\
                   \\end{document}\n";
        // A：不补种断字表 —— 词内不得凭空插入 discretionary；final_pass
        // 可在词间以极差成本收束，因此不能再把 Overfull 当作唯一观测。
        let mut off = latex_inc(&root, state.clone());
        let _ = off.compile(src).expect("A 口径编译（无断字表）");
        let log_off = off.transcript().to_owned();
        assert!(
            !log_off.contains("Undefined control sequence"),
            "A 口径应正常完成：\n{log_off}"
        );
        // B：补种断字表 —— 应断词，溢出消失。
        let mut on = latex_inc(&root, state);
        on.set_preload_hyphen(true);
        let _ = on.compile(src).expect("B 口径编译（补种断字表）");
        let log_on = on.transcript().to_owned();
        assert!(
            !log_on.contains("Overfull \\hbox"),
            "B 口径（补种断字表）不应再有 Overfull：\n{log_on}"
        );
    }

    /// **fmt 状态下的增量 `edit` 回归锁**（2026-11-05 解禁）。
    ///
    /// 历史：`import_state(latex.fmt)` 后 `edit(k, ..)` 曾报
    /// `InvalidInput { message: "VFS 读取 失败：\0article.cls（定义 \@filef@und
    /// 的替换文本时）" }` —— 重放把 LaTeX 的 `\@filef@und` 替换文本还原成含
    /// NUL 前缀的形态。该 VFS 缺陷已随 fmt/回滚链修复消解（本轮复测 0 错）。
    ///
    /// 当前语义：LaTeX 文档观测到 `\output` 例程时，注入路径**保守地全量重排**
    /// （`reused=0, executed=2`）——增量结果与全新实例全量编译逐位一致。`\output`
    /// 例程的增量回放仍在设计（见 docs/archive 第十二刀战报），故本锁只断言
    /// 「保守路径逐位一致」，不锁复用率。
    #[test]
    fn latex_fmt_import_and_incremental_edit() {
        let Some((root, state)) = latex_assets() else {
            return;
        };
        let src = "\\documentclass{article}\n\\begin{document}\n\\section{Hello}\n\
                   First paragraph here.\n\nSecond paragraph here.\n\\end{document}\n";
        let mut inc = latex_inc(&root, state.clone());
        let out = inc.compile(src).expect("LaTeX 口径编译（fmt + TeX 树）");
        assert!(!out.pages.is_empty(), "LaTeX 文档应产出页面");

        // 改一段正文 → 增量编辑须与全新实例的全量编译节点级一致。
        let segs = inc.segments().to_vec();
        let k = segs
            .iter()
            .position(|s| s.contains("Second paragraph here."))
            .expect("段列表应含目标段");
        let new_text = segs[k].replace(
            "Second paragraph here.",
            "Second paragraph edited into a longer sentence.",
        );
        let edited = replace_segment(src, &segs, k, &new_text);
        let inv = inc.edit(k, &new_text).expect("增量编辑（fmt 状态）");

        let mut fresh = latex_inc(&root, state);
        let reference = fresh.compile(&edited).expect("参考全量编译");
        let reference: Doc = (reference.pages, reference.fonts);
        assert_doc_eq(&inv, &reference, "LaTeX fmt 增量 edit".to_owned());
    }

    /// **LaTeX `\output` 文档的段复用（M5 阶段六第十三刀回归锁）**：
    /// 定义了 `\output` 的文档（`latex.fmt` 恒定义）此前**一律保守全量重排**；
    /// 现在「值状态中性 + 排版副作用中性」的同步段可复用——注入缓存节点流后按
    /// 全量语义执行输出例程。锁两件事：①编辑两轮后增量结果与全新实例全量编译
    /// **节点级逐位一致**（含字体表）；②复用的确是尾段（不是退化成全量）。
    #[test]
    fn latex_output_routine_reuses_neutral_segments() {
        let Some((root, state)) = latex_assets() else {
            return;
        };
        let mut src = String::from("\\documentclass{article}\n\\begin{document}\n");
        for i in 0..34 {
            src.push_str(&format!(
                "Paragraph {i} carries enough ordinary body text to fill several lines and \
                 exercise page breaking in the measure.\n\n"
            ));
        }
        src.push_str("\\end{document}\n");
        let mut inc = latex_inc(&root, state.clone());
        let out = inc.compile(&src).expect("LaTeX 口径编译");
        assert!(out.pages.len() >= 2, "文档应跨页，实际 {} 页", out.pages.len());

        // 第一轮：编辑一段早期正文（加长），断页位置前移——复用段注入时点火
        // 输出例程，例程副作用按本轮页面内容重建。
        let segs = inc.segments().to_vec();
        let k = segs
            .iter()
            .position(|s| s.contains("Paragraph 2 carries"))
            .expect("段列表应含 Paragraph 2");
        let new_text = segs[k].replace(
            "carries enough ordinary body text",
            "now carries a considerably longer stretch of ordinary body text with extra words",
        );
        let mut edited = replace_segment(&src, &segs, k, &new_text);
        let inv = inc.edit(k, &new_text).expect("增量编辑（\\output 文档）");
        let mut fresh = latex_inc(&root, state.clone());
        let reference = fresh.compile(&edited).expect("参考全量编译");
        assert_doc_eq(
            &inv,
            &(reference.pages, reference.fonts),
            "LaTeX \\output 增量（第一轮）".to_owned(),
        );
        let reused_after_first = inc.stats().reused;
        assert!(
            reused_after_first >= 5,
            "尾段应复用（\\output 路径放行中性同步段），实际复用 {reused_after_first}"
        );
        // **M5 阶段六第十五刀回归锁**：复用段注入缓存节点流只动 builder、不动
        // expander——例程**没点火**时活 expand 状态与入口逐位相同，链偏差保持
        // 入口值即可，不得再付一次全量状态扫描（`ChainDelta::capture` 实测
        // ~1ms/次）。去修复（每复用段无条件 capture）时此数 ≈ 1 + 复用段数。
        let caps = inc.stats().delta_captures;
        assert!(
            caps <= 6,
            "无点火的同步复用段不应重扫链偏差（实际 {caps} 次捕获 / 复用 \
             {reused_after_first} 段）"
        );

        // 第二轮：再改另一段（回滚到更早的回滚点重放）——锁 OutputSynced 边界
        // 的快照/链偏差不会把上一轮例程副作用带歪。
        let segs = inc.segments().to_vec();
        let k2 = segs
            .iter()
            .position(|s| s.contains("Paragraph 20 carries"))
            .expect("段列表应含 Paragraph 20");
        let new2 = segs[k2].replace("Paragraph 20 carries", "Paragraph 20 additionally carries");
        edited = replace_segment(&edited, &segs, k2, &new2);
        let inv2 = inc.edit(k2, &new2).expect("增量编辑（第二轮）");
        let mut fresh2 = latex_inc(&root, state);
        let reference2 = fresh2.compile(&edited).expect("参考全量编译（第二轮）");
        assert_doc_eq(
            &inv2,
            &(reference2.pages, reference2.fonts),
            "LaTeX \\\\output 增量（第二轮）".to_owned(),
        );
    }

    /// **段内断页回退（M5 阶段六第十三刀回归锁）**：编辑把断点前移后，复用段的
    /// 缓存节点流可能在注入**中途**填满页面——该段剩余节点是在例程未执行的状态
    /// 下录制的，与全量语义（先跑例程再吐后续 token）分叉。锁：回退到段前 builder
    /// 并改走执行路径（`restarts >= 1`），且最终结果仍与全新全量编译逐位一致。
    #[test]
    fn latex_output_routine_mid_segment_break_falls_back() {
        let Some((root, state)) = latex_assets() else {
            return;
        };
        // 段高不齐（每段 1~3 句）→ 早期加长把断点推进到某复用段中途。
        let mut src = String::from("\\documentclass{article}\n\\begin{document}\n");
        for i in 0..48 {
            let reps = 1 + i % 3;
            src.push_str(&format!("Paragraph {i} "));
            for _ in 0..reps {
                src.push_str("carries ordinary body text that wraps across the measure. ");
            }
            src.push_str("\n\n");
        }
        src.push_str("\\end{document}\n");
        let mut inc = latex_inc(&root, state.clone());
        let out = inc.compile(&src).expect("LaTeX 口径编译");
        assert!(out.pages.len() >= 2, "文档应跨页，实际 {} 页", out.pages.len());

        let segs = inc.segments().to_vec();
        let k = segs
            .iter()
            .position(|s| s.contains("Paragraph 2 "))
            .expect("段列表应含 Paragraph 2");
        let new_text = segs[k].replace(
            "carries ordinary body text",
            "carries an extra stretch of ordinary body text that pushes content down",
        );
        let edited = replace_segment(&src, &segs, k, &new_text);
        let inv = inc.edit(k, &new_text).expect("增量编辑（段中途断页）");
        let mut fresh = latex_inc(&root, state);
        let reference = fresh.compile(&edited).expect("参考全量编译");
        assert_doc_eq(
            &inv,
            &(reference.pages, reference.fonts),
            "LaTeX \\\\output 段中途断页".to_owned(),
        );
        assert!(
            inc.stats().restarts >= 1,
            "注入中途断页应触发回退执行，实际 restarts={}",
            inc.stats().restarts
        );
    }

    /// **段内读装配状态不复用（M5 阶段六第十三刀回归锁 / Codex review P1-1）**：
    /// 段里 `\the\pagetotal` 的输出被烘进缓存节点流，而页累计量不在
    /// `SideEffects` 面内——编辑前段改变断页后，注入的旧节点会印出**录制时**的
    /// 页累计量。锁：这类段被装配状态闸拒绝复用、改走执行路径，增量结果与全新
    /// 全量编译逐位一致（旧实现复用该段 → 印出陈旧数值）。
    #[test]
    fn latex_output_routine_assembly_read_not_reused() {
        let Some((root, state)) = latex_assets() else {
            return;
        };
        let mut src = String::from("\\documentclass{article}\n\\begin{document}\n");
        for i in 0..40 {
            src.push_str(&format!(
                "Paragraph {i} carries enough ordinary body text to fill several lines and \
                 exercise page breaking in the measure.\n\n"
            ));
            if i == 24 {
                // 装配状态读取：页累计量印成正文（节点流里固化）。
                src.push_str("Running total: \\the\\pagetotal.\\par\n\n");
            }
        }
        src.push_str("\\end{document}\n");
        let mut inc = latex_inc(&root, state.clone());
        let out = inc.compile(&src).expect("LaTeX 口径编译");
        assert!(out.pages.len() >= 2, "文档应跨页，实际 {} 页", out.pages.len());

        // 编辑早期段加长：断页位置变化 → 后段读到的页累计量改变。
        let segs = inc.segments().to_vec();
        let k = segs
            .iter()
            .position(|s| s.contains("Paragraph 2 carries"))
            .expect("段列表应含 Paragraph 2");
        let new_text = segs[k].replace(
            "carries enough ordinary body text",
            "now carries a considerably longer stretch of ordinary body text with extra words",
        );
        let edited = replace_segment(&src, &segs, k, &new_text);
        let inv = inc.edit(k, &new_text).expect("增量编辑（装配状态读取段）");
        let mut fresh = latex_inc(&root, state);
        let reference = fresh.compile(&edited).expect("参考全量编译");
        assert_doc_eq(
            &inv,
            &(reference.pages, reference.fonts),
            "LaTeX \\\\output 装配状态读取段".to_owned(),
        );
        // 闸生效的直接证据：读 `\pagetotal` 的那一段必须出现在拒绝清单里
        // （定位到段下标——只查「任一拒绝理由含装配状态」会被其它段误满足）。
        let segs = inc.segments().to_vec();
        let read_idx = segs
            .iter()
            .position(|s| s.contains("\\the\\pagetotal"))
            .expect("段列表应含读 \\pagetotal 的段");
        let rejected_assembly = inc
            .last_rejects()
            .get(read_idx)
            .is_some_and(|r| r.is_some_and(|m| m.contains("装配状态")));
        assert!(
            rejected_assembly,
            "读装配状态的段应被拒绝复用，该段拒绝理由：{:?}",
            inc.last_rejects().get(read_idx)
        );
    }

    /// **装配读取表覆盖（M5 阶段六第十三刀 / Codex review P1-1 复审）**：
    /// marks 的**复数分类数组**原语（`\topmarks` 等）读的是随断页轮转的分类
    /// marks，与单数三兄弟同等危险；表漏一个即漏闸。锁表项，防新增原语只登记
    /// 单数形态。
    #[test]
    fn assembly_read_table_covers_page_state_and_marks() {
        for name in [
            "lastbox",
            "unskip",
            "unpenalty",
            "unkern",
            "lastnodetype",
            "lastpenalty",
            "lastskip",
            "lastkern",
            "insertpenalties",
            "pagegoal",
            "pagetotal",
            "prevdepth",
            "topmark",
            "firstmark",
            "botmark",
            "splitfirstmark",
            "splittopmark",
            "splitbotmark",
            "topmarks",
            "firstmarks",
            "botmarks",
            "splitfirstmarks",
            "splittopmarks",
            "splitbotmarks",
        ] {
            assert!(
                crate::typeset::ASSEMBLY_READ_CS.contains(&name),
                "装配读取表缺 \\{name}（读装配上下文，复用会把录制时读值固化）"
            );
        }
    }

    #[test]
    fn marks_read_subsets_are_closed() {
        let all = crate::typeset::ASSEMBLY_READ_CS;
        let tail = crate::typeset::TAIL_READ_CS;
        let marks = crate::typeset::MARKS_READ_CS;
        assert_eq!(marks.len(), 12);
        for name in tail.iter().chain(marks.iter()) {
            assert!(all.contains(name), "读取子集不在装配全集：{name}");
        }
        assert!(all.iter().any(|n| !tail.contains(n) && !marks.contains(n)));
    }

    #[test]
    fn marks_first_reuse_and_drift() {
        let src = "\\hsize100pt\\vsize500pt\\font\\tenrm=cmr10\\tenrm\n\n\\mark{A}First.\\par\n\nRead: \\firstmark/\\the\\firstmark\\par\n\nTail.\\par\n";
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.compile(src).expect("初始编译");
        let segs = inc.segments().to_vec();
        let first = segs.iter().position(|s| s.contains("\\mark{A}")).unwrap();
        let read = segs.iter().position(|s| s.contains("\\firstmark")).unwrap();
        assert!(first < read);
        let changed = format!("{}\\relax ", segs[first]);
        let edited = replace_segment(src, &segs, first, &changed);
        let out = inc.edit(first, &changed).expect("无关编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(&out, &(expected.pages, expected.fonts), "marks 复用".to_owned());
        assert_eq!(inc.stats().executed, 1, "读取段应复用：{:?}", inc.stats());
        assert_eq!(inc.last_rejects()[read], None);

        let changed = segs[first].replace("\\mark{A}", "\\mark{B}");
        let edited = replace_segment(src, &segs, first, &changed);
        let out = inc.edit(first, &changed).expect("marks 编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(&out, &(expected.pages, expected.fonts), "marks 漂移".to_owned());
        assert!(inc.last_rejects()[read].is_some_and(|r| r.contains("marks 轮转指纹漂移")), "{:?}", inc.last_rejects()[read]);
    }

    #[test]
    fn marks_read_in_page_firing_segment_executes() {
        let src = "\\hsize100pt\\vsize18pt\\font\\tenrm=cmr10\\tenrm\n\nFirst.\\par\n\n\\noindent A\\par\\vskip6pt\\noindent B\\par\\mark{A}Read: \\the\\firstmark\\par\n\nTail.\\par\n";
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.compile(src).expect("初始编译");
        let segs = inc.segments().to_vec();
        let first = segs.iter().position(|s| s.contains("First.")).unwrap();
        let read = segs.iter().position(|s| s.contains("\\firstmark")).unwrap();
        let changed = format!("{}\\relax ", segs[first]);
        let edited = replace_segment(src, &segs, first, &changed);
        let out = inc.edit(first, &changed).expect("增量编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(&out, &(expected.pages, expected.fonts), "marks 页重置".to_owned());
        assert!(inc.last_rejects()[read].is_some_and(|r| r.contains("段内发生页重置")), "{:?}", inc.last_rejects()[read]);
    }

    #[test]
    fn marks_drift_does_not_reject_tail_only_read() {
        let src = "\\hsize100pt\\vsize500pt\\font\\tenrm=cmr10\\tenrm\n\n\\mark{A}First.\\par\n\nTail: \\the\\lastskip\\par\n\nRead: \\firstmark\\par\n";
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.compile(src).expect("初始编译");
        let segs = inc.segments().to_vec();
        let first = segs.iter().position(|s| s.contains("\\mark{A}")).unwrap();
        let tail = segs.iter().position(|s| s.contains("\\lastskip")).unwrap();
        let read = segs.iter().position(|s| s.contains("\\firstmark")).unwrap();
        let changed = segs[first].replace("\\mark{A}", "\\mark{B}");
        let edited = replace_segment(src, &segs, first, &changed);
        let out = inc.edit(first, &changed).expect("marks 编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(&out, &(expected.pages, expected.fonts), "尾部独立判等".to_owned());
        assert_eq!(inc.last_rejects()[tail], None, "纯尾部读取应复用");
        assert!(inc.last_rejects()[read].is_some_and(|r| r.contains("marks 轮转指纹漂移")));
        assert_eq!(inc.stats().executed, 2, "编辑段与 marks 读取段执行");
    }

    /// marks 读取是**页作用域**的：上游编辑令断页点移入 marks 段时，段入口的 marks
    /// map 可以完全相同（本段尚未写/读），只有页累计几何漂移——复用旧节点流会把
    /// 旧的 `\firstmark` 读值烘进页面。
    ///
    /// 现场 = 随机编辑 fuzz（seed 5644233218953922097 round 4）的 delta-shrunk 文档：
    /// 在段 4 末尾追加 `$$x+y=z$$` 后断页点移进 marks 段，`Read: \firstmark` 的
    /// 读值从 A 变为空（新页 firstmark 归空），旧门只比 marks 半仍放行。
    #[test]
    fn marks_read_rejects_page_geometry_drift() {
        let pre = "\\hsize 280pt\n\\vsize 320pt\n\\parindent 20pt\n\\font\\tenrm=cmr10\n\\tenrm\n\\textfont0=\\tenrm \\scriptfont0=\\tenrm \\scriptscriptfont0=\\tenrm\n\\def\\topic#1{\\par\\vskip 6pt\\noindent #1\\par}\n\nFuzz penalty paragraph retypesets glue measure engine boundary affected penalty width. checkpoint segment reassembles boxes depth each only pages baseline the. boundary affected penalty width keeps editing lines breakpoint height checkpoint. only pages baseline the paragraph retypesets glue measure engine boundary. \n\nFuzz editing lines breakpoint height checkpoint segment reassembles boxes depth each. retypesets glue measure engine boundary affected penalty width keeps editing. reassembles boxes depth each only pages baseline the paragraph retypesets. penalty width keeps editing lines breakpoint height checkpoint segment reassembles. \n\nFuzz pages baseline the paragraph retypesets glue measure engine boundary affected. breakpoint height checkpoint segment reassembles boxes depth each only pages. measure engine boundary affected penalty width keeps editing lines breakpoint. depth each only pages baseline the paragraph retypesets glue measure.  Inline math $x_i + y_i = z_i$ ends here. \n\n";
        let mid = "Fuzz width keeps editing lines breakpoint height checkpoint segment reassembles boxes. the paragraph retypesets glue measure engine boundary affected penalty width. checkpoint segment reassembles boxes depth each only pages baseline the. boundary affected penalty width keeps editing lines breakpoint height checkpoint. \n$${a \\over b} + x_i = y_i$$\nFuzz each only pages baseline the paragraph retypesets glue measure engine. editing lines breakpoint height checkpoint segment reassembles boxes depth each. retypesets glue measure engine boundary affected penalty width keeps editing. reassembles boxes depth each only pages baseline the paragraph retypesets. \n\n";
        let post = "\\hangindent 20pt\\hangafter 1\\noindent --each item 4 0\\par\n\\hangindent 20pt\\hangafter 1\\noindent --paragraph item 4 1\\par\n\\hangindent 20pt\\hangafter 1\\noindent --boundary item 4 2\\par\n\n\n\\mark{A} Marked paragraph.\\par Read: \\firstmark\\par \n\n";
        let new_mid = "Fuzz width keeps editing lines breakpoint height checkpoint segment reassembles boxes. the paragraph retypesets glue measure engine boundary affected penalty width. checkpoint segment reassembles boxes depth each only pages baseline the. boundary affected penalty width keeps editing lines breakpoint height checkpoint. \n$${a \\over b} + x_i = y_i$$\nFuzz each only pages baseline the paragraph retypesets glue measure engine. editing lines breakpoint height checkpoint segment reassembles boxes depth each. retypesets glue measure engine boundary affected penalty width keeps editing. reassembles boxes depth each only pages baseline the paragraph retypesets. $$x+y=z$$\n\n";
        let src = format!("{pre}{mid}{post}");
        let edited = format!("{pre}{new_mid}{post}");
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        let base = inc.compile(&src).expect("初始编译");
        let segs = inc.segments().to_vec();
        let at = segs
            .iter()
            .position(|s| s.starts_with("Fuzz width keeps"))
            .expect("编辑段");
        let read = segs
            .iter()
            .position(|s| s.contains("\\firstmark"))
            .expect("读取段");
        assert!(at < read);
        assert_eq!(base.pages.len(), 2, "基线两页（marks 段跨页前）");
        let out = inc.edit(at, new_mid).expect("增量编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_eq!(
            expected.pages.len(),
            2,
            "编辑后仍两页（断页点移入 marks 段），实际 {} 页",
            expected.pages.len()
        );
        assert_doc_eq(
            &out,
            &(expected.pages, expected.fonts),
            "marks 页几何漂移".to_owned(),
        );
        assert!(
            inc.last_rejects()[read].is_some_and(|r| r.contains("主列表尾部/页累计量指纹漂移")),
            "页几何漂移应拒绝 marks 读取段复用：{:?}",
            inc.last_rejects()[read]
        );
    }

    /// 段内改写 **shipout 可见**页面状态（`\count0..9` 镜像 / `\output` 例程标志 /
    /// marks 显式写入）时不得复用：注入缓存节点流不重放段内赋值，之后点火的页面
    /// 按入口旧值 ship（页标签取 `page_counts`），而页面盒树仍可能逐位一致。
    ///
    /// 现场 = 随机编辑 fuzz（seed 0x4E5458354D354631 round 20）的 delta-shrunk
    /// 文档：复用含 `\count0` 自增的段后，页 4 标签 2 vs 全量 3。
    #[test]
    fn ship_state_write_in_segment_rejects_reuse() {
        let words = "Aaa bbb ccc ddd eee fff ggg hhh iii jjj kkk lll mmm nnn ooo ppp qqq rrr sss ttt";
        let src = format!(
            "\\hsize 240pt\n\\vsize 48pt\n\\parindent 0pt\n\\font\\tenrm=cmr10\n\\tenrm\n\
             \\textfont0=\\tenrm \\scriptfont0=\\tenrm \\scriptscriptfont0=\\tenrm\n\n\
             Aaa bbb ccc ddd eee fff ggg hhh iii jjj\\par\n\n\
             \\count0=\\count0\\advance\\count0 by 1 \\the\\count0\\par {words} {words} {words}\\par\n\n\
             Tail paragraph one.\\par\n\n"
        );
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        let base = inc.compile(&src).expect("初始编译");
        let segs = inc.segments().to_vec();
        let count_seg = segs
            .iter()
            .position(|s| s.contains("\\count0"))
            .expect("页号链段");
        let last = segs.len() - 1;
        assert!(count_seg < last, "页号链段应在尾部段之前");
        assert!(
            base.pages.len() >= 2,
            "基线应跨页（页号链段后仍有页点火），实际 {} 页",
            base.pages.len()
        );
        let new_tail = "Tail paragraph two.\\par\n\n";
        let edited = replace_segment(&src, &segs, last, new_tail);
        let out = inc.edit(last, new_tail).expect("尾部编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(&out, &(expected.pages, expected.fonts), "页号链段复用".to_owned());
        assert_eq!(out.page_counts, expected.page_counts, "页标签链");
        assert!(
            inc.last_rejects()[count_seg].is_some_and(|r| r.contains("shipout 可见")),
            "页号链写入段应拒绝复用：{:?}",
            inc.last_rejects()[count_seg]
        );
    }

    #[test]
    fn topmark_inherits_and_drift_is_rejected() {
        let src = "\\hsize100pt\\vsize40pt\\font\\tenrm=cmr10\\tenrm\n\n\\mark{A}First.\\par\n\n\\penalty-10000\n\nRead: \\topmark/\\the\\topmark\\par\n\nTail.\\par\n";
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.compile(src).expect("初始编译");
        let segs = inc.segments().to_vec();
        let first = segs.iter().position(|s| s.contains("\\mark{A}")).unwrap();
        let read = segs.iter().position(|s| s.contains("\\topmark")).unwrap();
        let changed = format!("{}\\relax ", segs[first]);
        let edited = replace_segment(src, &segs, first, &changed);
        let out = inc.edit(first, &changed).expect("无关编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(&out, &(expected.pages, expected.fonts), "topmark 继承".to_owned());
        assert_eq!(inc.stats().executed, 1, "读取段应复用：{:?}", inc.stats());
        assert_eq!(inc.last_rejects()[read], None);

        let changed = segs[first].replace("\\mark{A}", "\\mark{B}");
        let edited = replace_segment(src, &segs, first, &changed);
        let out = inc.edit(first, &changed).expect("marks 编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(&out, &(expected.pages, expected.fonts), "topmark 漂移".to_owned());
        assert!(inc.last_rejects()[read].is_some_and(|r| r.contains("marks 轮转指纹漂移")), "{:?}", inc.last_rejects()[read]);
    }

    /// 同机 A/B 探针：只切换 marks 读取闸，测 40 个含 marks 读的段。
    #[test]
    #[ignore]
    fn bench_marks_read_edit_vs_full() {
        let mut src = String::from("\\hsize100pt\\vsize10000pt\\font\\tenrm=cmr10\\tenrm\n\nSeed.\\par\n\n");
        for i in 0..40 {
            src.push_str(&format!("\\mark{{M{i}}}Read {i}: \\firstmark/\\the\\firstmark\\par\n\n"));
        }
        let mut full_us = Vec::new();
        let mut edit_us = Vec::new();
        let mut counts = (0, 0);
        for _ in 0..5 {
            let mut inc = IncrementalTypesetter::with_tfm_paginated();
            inc.compile(&src).expect("初始编译");
            let segs = inc.segments().to_vec();
            let seed = segs.iter().position(|s| s.contains("Seed.")).unwrap();
            let changed = format!("{}\\relax ", segs[seed]);
            let edited = replace_segment(&src, &segs, seed, &changed);
            let start = Instant::now();
            let mut full = IncrementalTypesetter::with_tfm_paginated();
            let expected = full.compile(&edited).expect("全量编译");
            full_us.push(start.elapsed().as_micros());
            let start = Instant::now();
            let out = inc.edit(seed, &changed).expect("增量编辑");
            edit_us.push(start.elapsed().as_micros());
            assert_doc_eq(&out, &(expected.pages, expected.fonts), "marks 探针".to_owned());
            counts = (inc.stats().executed, inc.stats().reused);
        }
        full_us.sort_unstable();
        edit_us.sort_unstable();
        println!(
            "marks bench: segments=42 executed={} reused={} full_us={} edit_us={} ratio={:.2}x",
            counts.0, counts.1, full_us[2], edit_us[2],
            full_us[2] as f64 / edit_us[2] as f64
        );
    }

    #[test]
    fn tail_read_drift_executes_and_matches_full() {
        let src = "\\hsize 100pt\\vsize 200pt\\font\\tenrm=cmr10\\tenrm\n\nFirst line.\\par\\vskip 3pt\n\nRead: \\the\\lastskip\\par\n\nLast line.\\par\n";
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.compile(src).expect("初始编译");
        let segs = inc.segments().to_vec();
        let first = segs.iter().position(|s| s.contains("First line")).unwrap();
        let read = segs.iter().position(|s| s.contains("\\lastskip")).unwrap();
        let changed = segs[first].replace("3pt", "7pt");
        let edited = replace_segment(src, &segs, first, &changed);
        let out = inc.edit(first, &changed).expect("增量编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(&out, &(expected.pages, expected.fonts), "尾部读取漂移".to_owned());
        assert!(
            inc.last_rejects()[read].is_some_and(|r| r.contains("主列表尾部/页累计量指纹漂移")),
            "读取段应因指纹漂移执行：{:?}", inc.last_rejects()[read]
        );
        println!("tail drift reject: {:?}", inc.last_rejects()[read]);
    }

    #[test]
    fn tail_read_before_later_edit_is_reused() {
        let src = "\\hsize 100pt\\vsize 200pt\\font\\tenrm=cmr10\\tenrm\n\nFirst line.\\par\\vskip 3pt\n\nRead: \\the\\lastskip\\par\n\nLast line.\\par\n";
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.compile(src).expect("初始编译");
        let segs = inc.segments().to_vec();
        let first = segs.iter().position(|s| s.contains("First line")).unwrap();
        let read = segs.iter().position(|s| s.contains("\\lastskip")).unwrap();
        assert!(first < read, "编辑段必须在读取段之前（回滚后读取段重放）");
        // 只加 `\relax`（不产节点、不改状态）：读取段入口尾指纹必须逐位不变，
        // 否则本锁只证明「更后面的段复用」，证明不了读取段经过指纹闸放行
        // （Codex review18 P1-2）。
        let changed = format!("{}\\relax ", segs[first]);
        let edited = replace_segment(src, &segs, first, &changed);
        let out = inc.edit(first, &changed).expect("增量编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(&out, &(expected.pages, expected.fonts), "尾部读取复用".to_owned());
        // review18 P1-2 收口：`reused > 0` 只能证明「有段复用了」——读取段若被
        // 执行（无拒绝理由但走了执行路径）同样满足。本编辑只改读取段之前的段
        // （`\relax` 不产节点/不改状态），回滚起点 = `first`，其后每段都是复用
        // 候选；断言「只执行编辑段本身、其余全复用」才真正钉住读取段经过指纹
        // 闸放行（执行数 1 ↔ 读取段复用）。
        assert_eq!(
            inc.stats().executed,
            1,
            "只有被编辑的段应执行：{:?}",
            inc.stats()
        );
        assert_eq!(
            inc.stats().reused + inc.stats().executed,
            segs.len(),
            "应逐段复用：{:?}",
            inc.stats()
        );
        assert!(
            inc.last_rejects()[read].is_none(),
            "读取段不应因装配读取拒绝：{:?}",
            inc.last_rejects()[read]
        );
        println!(
            "tail reuse: executed={} reused={} reject={:?}",
            inc.stats().executed,
            inc.stats().reused,
            inc.last_rejects()[read]
        );
    }

    /// **段内断页 + 尾部读取锁（Codex review19 P1）**：`fire_up` 按**既有最佳
    /// 断点**（`best` 下标 / `best_size`）切页并把余量回投贡献列表——该断点取决于
    /// 段之前的页面材料与成本历史（改一个不影响页累计量的惩罚值即可令切点后移），
    /// 不在段入口指纹内。段内随后的尾部读取看到的是切页后的页态/回投余量，缓存
    /// 读值不可信。锁：段内断过页的尾部读取段必须保守执行（拒绝理由点名断页），
    /// 且增量与全量逐位一致。
    #[test]
    fn tail_read_in_page_firing_segment_executes() {
        // `\vsize 18pt`：`A`/`B` 两行 + 6pt 胶水把页撑过目标，段内必触发
        // `fire_up`；随后 `\vskip\the\lastskip` 是一次尾部读取。
        let src = "\\hsize 100pt\\vsize 18pt\\font\\tenrm=cmr10\\tenrm\n\n\
                   First.\\par\n\n\
                   \\noindent A\\par\\vskip 6pt\\noindent B\\par\\vskip\\the\\lastskip\n\n\
                   Tail.\\par\n";
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.compile(src).expect("初始编译");
        let segs = inc.segments().to_vec();
        let first = segs.iter().position(|s| s.contains("First")).unwrap();
        let read = segs
            .iter()
            .position(|s| s.contains("\\the\\lastskip"))
            .unwrap();
        assert!(first < read, "编辑段必须在读取段之前");
        // 无漂移编辑（`\relax` 不产节点/不改状态）：读取段是复用候选，闸必须
        // 因「段内断过页」拒绝它。
        let changed = format!("{}\\relax ", segs[first]);
        let edited = replace_segment(src, &segs, first, &changed);
        let out = inc.edit(first, &changed).expect("增量编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(
            &out,
            &(expected.pages, expected.fonts),
            "段内断页读取".to_owned(),
        );
        assert!(
            inc.last_rejects()[read].is_some_and(|r| r.contains("段内发生页重置")),
            "段内断页的尾部读取段应保守执行：{:?}",
            inc.last_rejects()[read]
        );
        println!(
            "firing read reject: {:?} executed={} reused={}",
            inc.last_rejects()[read],
            inc.stats().executed,
            inc.stats().reused
        );
    }

    #[test]
    fn tail_read_has_box_drift_executes() {
        let src = "\\hsize 100pt\\vsize 100pt\\topskip0pt\n\n\
                   \\hrule height0pt depth0pt\\penalty-10000\n\n\
                   \\relax\\vskip0pt\n\n\
                   \\penalty-10000\\vskip\\the\\lastpenalty\n\n\
                   Tail.\\par\n";
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.compile(src).expect("初始编译");
        let segs = inc.segments().to_vec();
        let first = segs.iter().position(|s| s.contains("\\relax\\vskip0pt")).unwrap();
        let read = segs.iter().position(|s| s.contains("\\the\\lastpenalty")).unwrap();
        assert!(first < read);
        let changed = segs[first].replace("\\relax", "\\hrule height0pt depth0pt");
        let edited = replace_segment(src, &segs, first, &changed);
        let out = inc.edit(first, &changed).expect("增量编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(&out, &(expected.pages, expected.fonts), "has_box 漂移".to_owned());
        assert!(
            inc.last_rejects()[read].is_some_and(|r| r.contains("主列表尾部/页累计量指纹漂移")),
            "读取段应因 has_box 漂移执行：{:?}",
            inc.last_rejects()[read]
        );
        println!("has_box drift reject: {:?}", inc.last_rejects()[read]);
    }

    #[test]
    fn page_reset_rebuild_rejects_tail_read() {
        let src = "\\hsize 100pt\\vsize 100pt\\topskip0pt\n\n\
                   \\hrule height10pt depth0pt\n\n\
                   \\vsize 20pt\\penalty123\\vskip\\the\\lastskip\n\n\
                   Tail.\\par\n";
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.compile(src).expect("初始编译");
        let segs = inc.segments().to_vec();
        let first = segs.iter().position(|s| s.contains("\\hrule height10pt")).unwrap();
        let read = segs.iter().position(|s| s.contains("\\the\\lastskip")).unwrap();
        assert!(first < read);
        let changed = format!("{}\\relax ", segs[first]);
        let edited = replace_segment(src, &segs, first, &changed);
        let out = inc.edit(first, &changed).expect("增量编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(&out, &(expected.pages, expected.fonts), "页目标收紧重建".to_owned());
        assert!(
            inc.last_rejects()[read].is_some_and(|r| r.contains("段内发生页重置")),
            "页目标收紧的尾部读取段应保守执行：{:?}",
            inc.last_rejects()[read]
        );
        println!("page rebuild reject: {:?}", inc.last_rejects()[read]);
    }

    /// **页最近贡献回读锁（review18 P2，`\lastkern`）**：主列表被 page builder
    /// 抽空后 `\lastkern` 回读页构建器记录的最近贡献（`boxes.rs` `last_kern`
    /// 的空列表臂）。该读取属 [`TAIL_READ_CS`]，入口指纹必须覆盖——改前面的
    /// `\kern` 宽度即令回读值漂移：复用会注入录制读值（5pt），全量读到 7pt。
    /// 附精度断言：同一编辑下 `\lastpenalty` 读取段应**复用**（页最近惩罚仍是
    /// 123，指纹逐位相同）——闸不能宽到把无漂移的读取也拒掉。
    #[test]
    fn page_last_kern_drift_rejects_kern_read_but_keeps_penalty_read() {
        let src = "\\hsize 100pt\\vsize 500pt\\font\\tenrm=cmr10\\tenrm\n\n\
                   \\kern 5pt\n\n\
                   K: \\the\\lastkern\\par\n\n\
                   \\penalty123\n\n\
                   P: \\the\\lastpenalty\\par\n";
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.compile(src).expect("初始编译");
        let segs = inc.segments().to_vec();
        let first = segs.iter().position(|s| s.contains("\\kern 5pt")).unwrap();
        let kern_read = segs.iter().position(|s| s.contains("K: ")).unwrap();
        let pen_read = segs.iter().position(|s| s.contains("P: ")).unwrap();
        assert!(first < kern_read && kern_read < pen_read);
        let changed = segs[first].replace("5pt", "7pt");
        let edited = replace_segment(src, &segs, first, &changed);
        let out = inc.edit(first, &changed).expect("增量编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(&out, &(expected.pages, expected.fonts), "页最近贡献漂移".to_owned());
        assert!(
            inc.last_rejects()[kern_read]
                .is_some_and(|r| r.contains("主列表尾部/页累计量指纹漂移")),
            "\\\\lastkern 读取段应因指纹漂移执行：{:?}",
            inc.last_rejects()[kern_read]
        );
        assert_eq!(
            inc.last_rejects()[pen_read], None,
            "\\\\lastpenalty 读值未漂移（仍是 123），应复用：{:?}",
            inc.last_rejects()[pen_read]
        );
        assert_eq!(
            inc.stats().executed, 2,
            "只应执行编辑段 + 漂移读取段：{:?}",
            inc.stats()
        );
    }

    /// **页最近贡献回读锁（review18 P2，`\lastpenalty`）**：改惩罚值即令
    /// `\lastpenalty` 回读值漂移（123 → 456）——读取段必须执行，全量/增量
    /// 逐位一致。
    #[test]
    fn page_last_penalty_drift_rejects_penalty_read() {
        let src = "\\hsize 100pt\\vsize 500pt\\font\\tenrm=cmr10\\tenrm\n\n\
                   \\hbox{X}\\par\n\n\
                   \\penalty123\n\n\
                   P: \\the\\lastpenalty\\par\n";
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.compile(src).expect("初始编译");
        let segs = inc.segments().to_vec();
        let pen = segs
            .iter()
            .position(|s| s.contains("\\penalty123") && !s.contains("P: "))
            .unwrap();
        let read = segs.iter().position(|s| s.contains("P: ")).unwrap();
        assert!(pen < read);
        let changed = segs[pen].replace("123", "456");
        let edited = replace_segment(src, &segs, pen, &changed);
        let out = inc.edit(pen, &changed).expect("增量编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(&out, &(expected.pages, expected.fonts), "页最近惩罚漂移".to_owned());
        assert!(
            inc.last_rejects()[read]
                .is_some_and(|r| r.contains("主列表尾部/页累计量指纹漂移")),
            "\\\\lastpenalty 读取段应因指纹漂移执行：{:?}",
            inc.last_rejects()[read]
        );
    }

    /// **页目标漂移锁（Codex review18 P1-1）**：页目标在页首按 `\\vsize` 冻结，
    /// 其后改 `\\vsize` 并恢复到同值时入口 `page_total`/尾节点完全相同而目标不同
    /// ——段内断页点因此不同，断页会把页最近贡献重置（`\\lastpenalty` 读出 0）。
    /// 入口指纹漏记 `goal/stretch/shrink/depth` 时该段被误复用（录制读值 0 被
    /// 注入，全量读到 123）。锁：漂移必执行且增量与全量逐位一致。
    #[test]
    fn page_goal_drift_rejects_tail_read() {
        let src = "\\hsize 100pt\\vsize 100pt\\font\\tenrm=cmr10\\tenrm\n\n\\vskip 90pt\\hbox{A}\\par\n\n\\vsize 300pt\n\n\\vskip 15pt\\penalty123 R: \\the\\lastpenalty\\par\n";
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.compile(src).expect("初始编译");
        let segs = inc.segments().to_vec();
        let first = segs.iter().position(|s| s.contains("\\vsize 100pt")).unwrap();
        let read = segs.iter().position(|s| s.contains("\\lastpenalty")).unwrap();
        let changed = segs[first].replace("\\vsize 100pt", "\\vsize 300pt");
        let edited = replace_segment(src, &segs, first, &changed);
        let out = inc.edit(first, &changed).expect("增量编辑");
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let expected = full.compile(&edited).expect("全量编译");
        assert_doc_eq(&out, &(expected.pages, expected.fonts), "页目标漂移".to_owned());
        assert!(
            inc.last_rejects()[read]
                .is_some_and(|r| r.contains("主列表尾部/页累计量指纹漂移")),
            "读取段应因页目标漂移执行：{:?}",
            inc.last_rejects()[read]
        );
        println!("goal drift reject: {:?}", inc.last_rejects()[read]);
    }

    /// **宏体间接读装配状态不复用（Codex review P1-2）**：`lex_deps` 只扫段文本，
    /// 段调用 `\showtotal`（宏体读 `\the\pagetotal`）时表层依赖里只有 `showtotal`
    /// ——闸必须沿当前宏体递归才看得到读取。锁：该段被拒绝（拒绝理由含「装配
    /// 状态」），增量结果与全新全量编译逐位一致。
    #[test]
    fn latex_output_routine_indirect_assembly_read_not_reused() {
        let Some((root, state)) = latex_assets() else {
            return;
        };
        let mut src = String::from(
            "\\documentclass{article}\n\
             \\newcommand{\\showtotal}{running total: \\the\\pagetotal.\\par}\n\
             \\begin{document}\n",
        );
        for i in 0..40 {
            src.push_str(&format!(
                "Paragraph {i} carries enough ordinary body text to fill several lines and \
                 exercise page breaking in the measure.\n\n"
            ));
            if i == 24 {
                // 间接读取：段文本只有 `\showtotal`，读取藏在宏体里。
                src.push_str("\\showtotal\n\n");
            }
        }
        src.push_str("\\end{document}\n");
        let mut inc = latex_inc(&root, state.clone());
        let out = inc.compile(&src).expect("LaTeX 口径编译");
        assert!(out.pages.len() >= 2, "文档应跨页，实际 {} 页", out.pages.len());

        let segs = inc.segments().to_vec();
        let k = segs
            .iter()
            .position(|s| s.contains("Paragraph 2 carries"))
            .expect("段列表应含 Paragraph 2");
        let new_text = segs[k].replace(
            "carries enough ordinary body text",
            "now carries a considerably longer stretch of ordinary body text with extra words",
        );
        let edited = replace_segment(&src, &segs, k, &new_text);
        let inv = inc.edit(k, &new_text).expect("增量编辑（间接装配状态读取段）");
        let mut fresh = latex_inc(&root, state);
        let reference = fresh.compile(&edited).expect("参考全量编译");
        assert_doc_eq(
            &inv,
            &(reference.pages, reference.fonts),
            "LaTeX \\\\output 宏体间接装配状态读取段".to_owned(),
        );
        // 闸生效的直接证据：调用 `\showtotal` 的那一段（宏体读 `\pagetotal`）
        // 必须出现在拒绝清单里——定位到段下标，别让其它段的拒绝理由误满足。
        let segs = inc.segments().to_vec();
        let read_idx = segs
            .iter()
            .rposition(|s| s.contains("\\showtotal") && !s.contains("\\newcommand"))
            .expect("段列表应含调用 \\showtotal 的段");
        let rejected_assembly = inc
            .last_rejects()
            .get(read_idx)
            .is_some_and(|r| r.is_some_and(|m| m.contains("装配状态")));
        assert!(
            rejected_assembly,
            "宏体间接读装配状态的段应被拒绝复用，该段拒绝理由：{:?}",
            inc.last_rejects().get(read_idx)
        );
    }

    /// **外部 I/O 表覆盖（M5 阶段六第十三刀 / Codex review P1）**：复用闸沿读依赖
    /// 闭包查 [`EXTERNAL_IO_CS`]——输入族（`\input`/`\read`…）与输出族
    /// （`\immediate\write` 直写 VFS）都不能由注入节点流重放。表漏一项即漏闸。
    #[test]
    fn external_io_table_covers_input_and_write_families() {
        for name in [
            "input",
            "include",
            "openin",
            "read",
            "readline",
            "endinput",
            "documentclass",
            "pdffilemoddate",
            "write",
            "openout",
            "closeout",
        ] {
            assert!(
                crate::typeset::EXTERNAL_IO_CS.contains(&name),
                "外部 I/O 表缺 \\{name}（执行期 VFS 读写，缓存节点流不重放）"
            );
        }
    }

    /// **外部 I/O 段不复用（第十三刀 Codex review P1-1/P1-2）**：
    /// `\immediate\write16` 直接写转录/VFS——不产生节点，也不进
    /// `ValueState`/`SideEffects` 比较面；`\input` 读文件内容。注入缓存节点流不会
    /// 重放这些执行期副作用。锁：经宏体**间接**调用（段文本只有 `\writer`）也被
    /// 闭包闸拒绝，且增量结果与全新全量编译逐位一致。
    #[test]
    fn segment_with_external_io_is_not_reused() {
        let mut doc = build_doc(20);
        // 写入宏进导言；正文段只出现 `\writer`，`\write` 藏在宏体里。
        doc = doc.replace(
            "\\def\\topic#1",
            "\\def\\writer{\\immediate\\write16{PROBE-W}}\n\\def\\topic#1",
        );
        doc.push_str("\\writer\\par\n");
        let (mut it, dvi0) = pipeline_compile(&doc);
        assert_eq!(dvi0, full_path(&doc), "口径 3：管线全量 != 引擎全量");

        let segments = it.segments().to_vec();
        let io_idx = segments
            .iter()
            .position(|s| s.contains("\\writer") && !s.contains("\\def"))
            .expect("段列表应含调用 \\writer 的段");
        // 编辑一个普通正文段：后续段重放，`\writer` 段有缓存但必须被外部 I/O 闸拒绝。
        let marker: String = body(2, false).chars().take(16).collect();
        let k = segments
            .iter()
            .position(|s| s.contains(&marker))
            .expect("段列表应含正文段");
        let new_text = format!("{}\n", body(2, true));
        let edited = replace_segment(&doc, &segments, k, &new_text);
        let inv = it.edit(k, &new_text).expect("增量编辑（外部 I/O 文档）");
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let reference = fresh.compile(&edited).expect("参考全量编译");
        assert_doc_eq(
            &inv,
            &(reference.pages, reference.fonts),
            "外部 I/O 段拒绝复用".to_owned(),
        );
        let rejected_io = it
            .last_rejects()
            .get(io_idx)
            .is_some_and(|r| r.is_some_and(|m| m.contains("外部 I/O")));
        assert!(
            rejected_io,
            "经宏体写 VFS 的段应被拒绝复用，该段拒绝理由：{:?}",
            it.last_rejects().get(io_idx)
        );
    }

    /// **`\let` 复制的原语别名也要过外部 I/O 闸（M5 阶段六第十三刀 / Codex review 终审 P1）**：
    /// `\let\wri=\write` 把原语含义**复制**进新槽（`EqSlot::Primitive`，不是
    /// `EqSlot::Alias`）——按 cs 名匹配 `EXTERNAL_IO_CS` 会漏，该段被判可复用即
    /// **丢写**（注入缓存节点流不重放 `\immediate\write` 的 VFS 副作用）。
    /// 同一闸按「原语值」匹配后，别名与直接调用等价被拒。
    #[test]
    fn let_aliased_primitive_is_not_reused() {
        let mut doc = build_doc(20);
        // 导言区 `\let\wri=\write`；正文段只出现 `\wri16`（别名，不是 `\write`）。
        doc = doc.replace("\\def\\topic#1", "\\let\\wri=\\write\n\\def\\topic#1");
        doc.push_str("\\wri16{PROBE-LET-W}\\par\n");
        let (mut it, dvi0) = pipeline_compile(&doc);
        assert_eq!(dvi0, full_path(&doc), "口径 3：管线全量 != 引擎全量");

        let segments = it.segments().to_vec();
        let io_idx = segments
            .iter()
            .position(|s| s.contains("\\wri16"))
            .expect("段列表应含 \\wri16 段");
        // 编辑一个普通正文段：后续段重放，`\wri16` 段有缓存但必须被外部 I/O 闸拒绝。
        let marker: String = body(2, false).chars().take(16).collect();
        let k = segments
            .iter()
            .position(|s| s.contains(&marker))
            .expect("段列表应含正文段");
        let new_text = format!("{}\n", body(2, true));
        let edited = replace_segment(&doc, &segments, k, &new_text);
        let inv = it.edit(k, &new_text).expect("增量编辑（\\let 原语别名）");
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let reference = fresh.compile(&edited).expect("参考全量编译");
        assert_doc_eq(
            &inv,
            &(reference.pages, reference.fonts),
            "\\let 原语别名段拒绝复用".to_owned(),
        );
        let rejected = it
            .last_rejects()
            .get(io_idx)
            .is_some_and(|r| r.is_some_and(|m| m.contains("外部 I/O")));
        assert!(
            rejected,
            "\\let\\wri=\\write 后的 \\wri 段应被外部 I/O 闸拒绝，该段拒绝理由：{:?}",
            it.last_rejects().get(io_idx)
        );
    }

    /// **LaTeX `tabular`/`array` 端到端（2026-09-19 新增回归锁）**：
    /// LaTeX 的表格全部建立在 `\ialign\bgroup`（`\@preamble`）与
    /// `\endtabular` 的 `\crcr\egroup…` 之上，preamble 里的 `#` 又是
    /// `\let\@sharp##` 的 cs 形态，跨列单元走 `\omit\span\omit`
    /// （`\multispan`）。这三条都要求**命令层**判 `cur_cmd`（tex.web
    /// `scan_left_brace`/`align_peek`/`get_preamble_token`），此前只认字符
    /// 形态 → 任何 `tabular` 在首个 `\halign` 报 "Missing { inserted"、
    /// 整篇 0 页（`samples/latex-sample2e-slim.tex` 的根因）。
    ///
    /// 资产缺失即跳过（与 fmt 用例同口径：验证的是引擎能力，不是资产分发）。
    #[test]
    fn latex_tabular_and_multicolumn_render_pages() {
        let Some((root, state)) = latex_assets() else {
            return;
        };
        let src = "\\documentclass{article}\n\\begin{document}\n\
                   \\begin{tabular}{ll}\nA & B\\\\\n\\multicolumn{2}{l}{wide}\\\\\n\\end{tabular}\n\
                   \\end{document}\n";
        let mut inc = latex_inc(&root, state);
        let out = inc.compile(src).expect("LaTeX tabular 编译");
        assert!(
            !out.pages.is_empty(),
            "tabular + \\multicolumn 应产出页面（0 页 = \\halign\\bgroup / \\@sharp / \
             \\omit\\span\\omit 某条命令层判据仍缺）"
        );
        // 转录不得留错误（此前是 "Missing { inserted" / "ended by \\document"）。
        let log = inc.transcript().to_owned();
        for bad in ["! Missing {", "! Missing #", "ended by", "end occurred inside a group"] {
            assert!(
                !log.contains(bad),
                "LaTeX tabular 转录不应含 {bad:?}：\n{log}"
            );
        }
    }

    /// 载入发行 LaTeX 资产（`assets/fmt/latex.fmt` + `assets/tex-minimal/tex`）；
    /// 缺失即打印跳过提示并返回 `None`。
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

    /// LaTeX 口径的增量器：与 `ntex-studio::engine::Setup::typesetter(true, ..)`
    /// 同配置的最小版（UTF-8 直写 + fmt 导入 + 发行 TeX 树搜索链）。
    fn latex_inc(root: &std::path::Path, state: ntex_core::expand::FmtState) -> IncrementalTypesetter {
        let mut ts = IncrementalTypesetter::with_tfm_paginated();
        ts.set_utf8_input(true);
        ts.set_vfs(latex_vfs(root));
        ts.import_state(state);
        ts
    }

    /// 发行 TeX 树 → VFS（与 `ntex-studio::engine` 的搜索链同口径的最小版）。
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

    // ---------- M5 阶段六第二刀：诊断域惰性化回归锁 ----------

    /// `io_state.last_appended` 曾是每节点 `format!("{node:?}")` 的热路径字符串
    /// （只为喂 20 万节点才打印一次的 watchdog）——长文档每次排版为从未消费的
    /// 字符串付费。惰性化后必须仍是标量域：谁把 Debug 格式化塞回来（整份
    /// `format!` / `to_string`）或再加堆字段，尺寸断言必红；`last_char` 的
    /// `Option<(FontId, u32)>` 类型本身已在编译期钉死堆形态回归。
    #[test]
    fn io_state_diagnostic_fields_stay_lazy_scalars() {
        let mut b = super::NodeBuilder::new(super::Fonts::Fn {
            metrics: |_, _| (0, 0, 0),
            space: |_| Glue::ZERO,
        });
        // 空态：无 Char → None；计数从 0 起步；last_tag = -1（尚未追加）。
        assert_eq!(b.io_state.last_char, None);
        assert_eq!(b.io_state.last_tag, -1);
        assert_eq!(b.io_state.nodes_appended, 0);

        // 追加一个非 Char 节点：计数自增，last_char 不被污染（只有 Char 采样），
        // last_tag 刷新为 kern 的 e-TeX 类型码 12（`\lastnodetype` 语义）。
        b.append(Node::Kern { width: 7 });
        assert_eq!(b.io_state.last_char, None, "非 Char 节点不得写 last_char");
        assert_eq!(b.io_state.last_tag, 12, "非 Char 节点须刷新 last_tag");
        assert_eq!(b.io_state.nodes_appended, 1);

        // 追加 Char 节点：采样字体 + 字符码（标量 copy，无堆分配路径）；tag=0。
        b.append(Node::Char {
            font: FontId(3),
            charcode: b'a' as u32,
            width: 5,
            height: 0,
            depth: 0,
        });
        assert_eq!(
            b.io_state.last_char,
            Some((FontId(3), b'a' as u32)),
            "Char 节点须采样 (font, charcode) 两标量"
        );
        assert_eq!(b.io_state.last_tag, 0, "Char 的 e-TeX 类型码为 0");
        assert_eq!(b.io_state.nodes_appended, 2);

        // size_of IoState 封顶（64 位实测 48B = transcript String 24 + u64 8 +
        // Option<(u32,u32)> 12 + i8 1，按 8 对齐补齐；32 位实测 40B，均 ≤48）。
        // 旧的 last_appended String 形态 64 位为 56B > 48——热路径 Debug 格式化
        // 或旁路再加堆字段（String/Vec）一旦回归，此断言必红（+≤4B 小标量仍可过，
        // 属有意紧封顶）。
        assert!(
            std::mem::size_of::<super::IoState>() <= 48,
            "IoState 应为标量诊断域（≤48B，实际 {}B；format! 热路径字符串回归）",
            std::mem::size_of::<super::IoState>()
        );
    }

    // ---- 回归锁：P1-1 控制态（shown_trace_mode）随同步态复用回滚 ----
    //
    // 现场：`\tracingcommands=1` 下，段执行只改 `ControlState::shown_trace_mode`
    // （转录模式前缀记忆），值状态/eqtb 不变 → 旧 `snapshot_states_equal` 判中性
    // → 同步态复用不还原、回滚点却共享旧 `record_post`。第二轮 edit 从该回滚点
    // 恢复出旧段的 shown_trace_mode，与全量转录不一致（模式前缀多/少一段）。
    //
    // 段布局（18 段）：段 0 开追踪；段 7 用 `\noindent` 强制段末的空白行 `\par`
    // 在 horizontal 模式下被追踪（不依赖字体度量：无 TFM 时普通文本不建段落），
    // 使它的 post 里 shown = horizontal；段 9 是 `\vskip 1pt`（段末 shown =
    // vertical）；段 10 是探针（首字母 z，末行关追踪，使探针转录块即转录尾块，
    // 可与全量逐字节比）。
    // edit #1 改段 1（正文，状态中性）→ 其后各段同步态复用，边界 8 的回滚点
    // 拿到段 7 的旧 post（horizontal）；edit #2 改段 10 → 回滚到边界 8，探针
    // 在恢复出的 horizontal 控制态下执行（全量为 vertical），首行前缀露馅。
    fn trace_probe_doc() -> String {
        let mut s = String::new();
        s.push_str("\\hsize 300pt\n\\vsize 320pt\n");
        s.push_str(&font_preamble());
        s.push_str("\\tracingcommands=1\n\n");
        for i in 1..18 {
            match i {
                7 => s.push_str("\\noindent engine boundary\n\n"),
                9 => s.push_str("\\vskip 1pt\n\n"),
                10 => s.push_str("zebra probe paragraph one.\n\\tracingcommands=0\n\n"),
                _ => {
                    s.push_str(&body(i, false));
                    s.push_str("\n\n");
                }
            }
        }
        s
    }

    /// 从首条含 `needle` 的行到转录末尾的字节切片（探针段关追踪后即为尾块）。
    fn transcript_tail_from<'a>(t: &'a str, needle: &str) -> &'a str {
        let at = t
            .find(needle)
            .unwrap_or_else(|| panic!("转录中找不到 {needle:?}：\n{t}"));
        // 回退到该行行首（find 落在 "letter z" 上，行首是 '{'）。
        let start = t[..at].rfind('\n').map_or(0, |i| i + 1);
        &t[start..]
    }

    #[test]
    fn trace_control_state_rollback_matches_full_transcript() {
        let doc = trace_probe_doc();
        let mut it = IncrementalTypesetter::with_tfm_paginated();
        let _ = it.compile(&doc).expect("compile");
        let segs = it.segments().to_vec();
        assert!(segs.len() > 17, "文档应有 18 段以上，实际 {}", segs.len());

        // edit #1：改段 1 正文（状态中性）→ 其后缓存段同步态复用。
        let new1 = format!("{}\n", body(1, true));
        let _ = it.edit(1, &new1).expect("edit 1");
        assert!(
            it.stats().reused > 0,
            "第一次 edit 应复用其后各段缓存（实际 {:?}）",
            it.stats()
        );

        // edit #2：改段 10（探针）→ 回滚到最近回滚点（8），段 8/9 复用续走。
        let new10 = "zebra probe paragraph one revised.\n\\tracingcommands=0\n\n";
        let _ = it.edit(10, new10).expect("edit 2");
        assert_eq!(
            it.stats().executed,
            1,
            "第二次 edit 只应执行被编辑段（其余复用以覆盖回滚后同步态复用）：{:?}",
            it.stats()
        );

        // 增量转录 vs 全量编译同一文档的转录尾块逐字节一致。
        let incr_tail = transcript_tail_from(it.transcript(), "letter z").to_owned();
        let doc2 = replace_segment(&doc, &segs, 10, new10);
        let mut full = IncrementalTypesetter::with_tfm_paginated();
        let _ = full.compile(&doc2).expect("full compile");
        let full_tail = transcript_tail_from(full.transcript(), "letter z").to_owned();
        assert_eq!(
            incr_tail, full_tail,
            "第二轮 edit 回滚后的探针转录应与全量一致（控制态 shown_trace_mode 漂移）"
        );
    }

    // ---- 回归锁：链偏差的控制态维（Codex review P1，2026-11-03） ----
    //
    // 现场：段只改输出可见控制态（`shown_trace_mode` 的模式记忆）时，链偏差
    // 只比值状态/eqtb 会判"空" → 其后缓存段按同步态复用（跳过执行、缓存转录
    // 照抄），而全量在同一文档下的转录前缀取决于**当前**模式记忆。
    //
    // 段 9 的 `\vskip 1pt` 使段末空白行的 `\par` 在 vertical 模式被追踪
    // （post 的 shown = vertical）；改成 `\noindent` 后该 `\par` 落在
    // horizontal（shown = horizontal）——misc 参数、值状态、eqtb 全不变。探针
    // 段 10 的首个 token 在 vertical 模式派发，模式记忆为 horizontal 时带
    // `{vertical mode: ...}` 前缀，为 vertical 时无前缀：复用旧转录即漂移。
    #[test]
    fn control_only_edit_rejects_cached_transcript() {
        let doc = trace_probe_doc();
        let (mut it, base) = pipeline_compile(&doc);
        assert_eq!(base, full_path(&doc), "口径 3：管线全量 != 引擎全量");
        let segs = it.segments().to_vec();
        assert_eq!(segs[9], "\\vskip 1pt\n\n", "前置条件：段 9 是 vskip 段");

        // 只保留 `\vskip 1pt`、末尾加 `\noindent`：页面几何不变，仅段末空白行
        // 的 `\par` 从 vertical 模式改到 horizontal 模式被追踪。
        let new9 = "\\vskip 1pt \\noindent\n\n";
        let out = it.edit(9, new9).expect("编辑段 9（只改控制态）");
        let doc2 = replace_segment(&doc, &segs, 9, new9);
        let (full, full_out) = pipeline_compile(&doc2);
        assert_doc_eq(&out, &full_out, "控制态-only 编辑：增量 != 全量".to_string());
        assert_eq!(
            transcript_tail_from(it.transcript(), "letter z"),
            transcript_tail_from(full.transcript(), "letter z"),
            "编辑段只改控制态 → 其后缓存段不得复用旧转录"
        );
    }

    // ---------- M5 阶段六第五刀：expand 侧快照捕获背靠背共享 ----------

    /// 回归锁：相邻执行段的段前快照**共享**上一段的段后快照（同一 `Rc`）。
    ///
    /// 段是背靠背执行的——执行段 j 的 post 即执行段 j+1 的 pre（同一条活状态
    /// 线），第五刀让 j+1 的 `record_exp` 直接 `Rc::clone` j 的 `record_post`，
    /// 免掉每段一次整份 checkpoint 捕获。这里用「改 `\hsize`」制造值状态偏差
    /// （参数未做槽级归因 → 全局失效），其后**每段都重算**，是共享窗口的完整样本；
    /// 改回「每次新捕获」时 `ptr_eq` 必红（自证见提交说明）。
    ///
    /// 语义锁只锁「同一份快照」这一事实（`ptr_eq`），不锁字段名之外的实现细节；
    /// 同时保留三重逐位一致口径，确保共享没有改变增量结果。
    #[test]
    fn adjacent_executed_segments_share_pre_post_snapshot() {
        let doc = build_doc(24);
        let (mut it, dvi0) = pipeline_compile(&doc);
        assert_eq!(dvi0, full_path(&doc), "口径 3：管线全量 != 引擎全量");
        let segments = it.segments().to_vec();
        let pre = segments[0].clone();
        let new_preamble = pre.replace("\\hsize 300pt", "\\hsize 320pt");
        assert_ne!(new_preamble, pre, "导言应含 \\hsize 待改");
        let out = it.edit(0, &new_preamble).expect("编辑段 0（改 \\hsize）");
        let doc_edited = replace_segment(&doc, &segments, 0, &new_preamble);
        assert_doc_eq(
            &out,
            &full_path(&doc_edited),
            "第五刀：增量 != 全量（改 \\hsize 触发全段重算）".to_string(),
        );
        // 前置条件：值状态偏差使其后各段全部重算（无复用段隔断的连续执行窗口）。
        assert!(
            it.stats().executed >= segments.len() - 1,
            "值状态偏差应使其后各段全部重算（实际执行 {} / 共 {} 段）",
            it.stats().executed,
            segments.len()
        );
        for j in 1..segments.len() {
            let prev = it.cache[j - 1].as_ref().expect("前段应有缓存");
            let cur = it.cache[j].as_ref().expect("后段应有缓存");
            assert!(
                std::rc::Rc::ptr_eq(&cur.record_exp, &prev.record_post),
                "段 {j} 的 record_exp 未与段 {} 的 record_post 共享（ptr_eq 失败：\
                 背靠背捕获未削掉）",
                j - 1
            );
        }
    }

    // ---------- M5 待办#5：随机编辑模糊测试（增量 vs 全量逐位一致常驻 CI） ----------
    //
    // 既有编辑用例全是固定位置/固定内容（首/中/末段、连续编辑、错误恢复）。
    // 本模块补随机化：固定种子表的确定性 PRNG 生成随机编辑序列，每轮 `edit`
    // 后与「编辑后文档全新全量排版」逐位对拍（口径 1，与 `assert_edit_matches_full`
    // 同一条铁律）。种子固定 ⇒ 失败可复现；`fuzz_oracle_detects_deliberate_divergence`
    // 自证对拍函数不是恒真（「去修复必红」的模糊测试前提）。
    mod incremental_fuzz {
        use super::*;
        use crate::node::Node;
        use crate::typeset::CompileOutput;

        /// 种子表：小值 / 大值 / 常见常量（覆盖 PRNG 高位与低位路径）。
        const SEEDS: [u64; 8] = [
            0x9E37_79B9,
            1,
            2,
            3,
            0xDEAD_BEEF,
            0x1234_5678_9ABC_DEF0,
            42,
            0xFFFF_FFFF,
        ];
        /// `build_doc` 的段参数（切出的段数随段边界浮动，见 `run_seed`）。
        const N_PARA: usize = 16;
        /// 每个种子的编辑轮数。
        const ROUNDS: usize = 12;

        /// xorshift64（Marsaglia 1993）：零依赖、确定性、同种子同序列。
        /// 状态非零 ⇒ 周期 2^64−1；`new` 把 0 映射到非零常量。
        struct Rng(u64);

        impl Rng {
            fn new(seed: u64) -> Self {
                Self(if seed == 0 {
                    0x2545_F491_4F6C_DD1D
                } else {
                    seed
                })
            }

            fn next_u64(&mut self) -> u64 {
                let mut x = self.0;
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                self.0 = x;
                x
            }

            /// `[0, n)` 取数（n > 0；取模偏差对测试无影响）。
            fn below(&mut self, n: usize) -> usize {
                (self.next_u64() % n as u64) as usize
            }
        }

        /// 从 `WORDS` 拼 `n` 个词（空格分隔，不带句读）。
        fn random_sentence(rng: &mut Rng, n: usize) -> String {
            let mut s = String::new();
            for i in 0..n {
                if i > 0 {
                    s.push(' ');
                }
                s.push_str(WORDS[rng.below(WORDS.len())]);
            }
            s
        }

        /// 随机替换文本：多数是随机词句，另含边界形态（纯注释段 / 空段 /
        /// 行内数学 / `\hbox` / 超长词）——它们改变段内换行与盒形状，是增量
        /// 页面装配最容易偏离全量的地方。一律以空行收尾，保持"边界行归前段"
        /// 的段切分形状。
        fn random_text(rng: &mut Rng) -> String {
            match rng.below(8) {
                0 => "  % only a comment in this paragraph\n\n".to_string(),
                // 空段：整段的排版内容消失（只剩段落分隔）。
                1 => "\n\n".to_string(),
                2 => "Math $x^2 + y^2 = z^2$ opens the paragraph.\n\n".to_string(),
                3 => "A \\hbox{boxed words} sits between the text.\n\n".to_string(),
                // 无空格超长词：必然 Overfull，考验折行失败后的行装配。
                4 => "Supercalifragilisticexpialidociousandthensomemoreletters\
                      toforceanoverfullline\n\n"
                    .to_string(),
                5 => format!(
                    "{} $a_{{i}} + b_{{i}} = c_{{i}}$\n\n",
                    random_sentence(rng, 6)
                ),
                _ => {
                    let mut s = String::new();
                    for _ in 0..1 + rng.below(3) {
                        let n = 3 + rng.below(10);
                        s.push_str(&random_sentence(rng, n));
                        s.push_str(". ");
                    }
                    s.push_str("\n\n");
                    s
                }
            }
        }

        /// 对拍 oracle：页面列表 + 字体表逐位一致——`write_dvi(pages, fonts)` 的
        /// 全部输入，二者一致 ⇒ DVI 字节一致。
        fn doc_matches(out: &CompileOutput, reference: &Doc) -> bool {
            out.pages == reference.0 && out.fonts == reference.1
        }

        /// 编辑后文档的全量参考（口径 1：现有全量路径）。不复用 `full_path`：
        /// 随机编辑可能把文档缩到 1 页，其 "≥2 页" 前置断言会误红——逐位一致
        /// 与页数无关（基线页数在 `run_seed` 里单独断言）。
        fn full_reference(src: &str) -> Doc {
            let mut ts = Typesetter::with_tfm_paginated();
            ts.typeset_dvi(src).expect("参考全量排版")
        }

        /// 把页面树里第一个 `Char` 的 charcode 翻转最低位（故意注入 1 位分歧）。
        ///
        /// 页面是共享句柄（`Rc`），篡改须先 `make_mut` 摘出独占副本——参考侧
        /// 与增量侧不同源，此处不影响被测产物。
        fn flip_first_page_char(pages: &mut [std::rc::Rc<crate::node::BoxNode>]) -> bool {
            for page in pages.iter_mut() {
                if flip_first_char(std::rc::Rc::make_mut(&mut std::rc::Rc::make_mut(page).children).as_mut_slice()) {
                    return true;
                }
            }
            false
        }

        fn flip_first_char(nodes: &mut [Node]) -> bool {
            for node in nodes.iter_mut() {
                match node {
                    Node::Char { charcode, .. } => {
                        *charcode ^= 1;
                        return true;
                    }
                    Node::Box(b) => {
                        if flip_first_char(std::rc::Rc::make_mut(&mut b.children).as_mut_slice()) {
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            false
        }

        /// 跑一个种子的完整编辑序列，返回每轮输出（确定性断言复用）。
        ///
        /// 资产缺失即跳过：基线「≥2 页」断言依赖真实字体度量（cmr10）——nullfont
        /// 全零度量下 16 段全塌进 1 页，会误报。本用例验证的是「增量 vs 全量
        /// 逐位一致」，不是资产分发本身（分发由 `ntex-dvi --fmt` 覆盖）；对拍
        /// 两臂同退化时逐位一致仍成立，但页数门与「末轮非空」会翻红。CI 无
        /// TeX 环境（glib-sys / 字体闭包）先例：`latex_fmt_compile_produces_pages`。
        fn run_seed(seed: u64) -> Option<Vec<CompileOutput>> {
            ensure_tfm_dir();
            let dir = std::env::var("NTEX_TFM_DIR").unwrap_or_default();
            if dir.is_empty() || !std::path::Path::new(&dir).join("cmr10.tfm").exists() {
                return None;
            }
            let doc = build_doc(N_PARA);
            let mut it = IncrementalTypesetter::with_tfm_paginated();
            let first = it.compile(&doc).expect("模糊测试基线编译");
            let baseline = full_reference(&doc);
            assert!(
                baseline.0.len() >= 2,
                "基线文档应是多页真实排版（实际 {} 页）",
                baseline.0.len()
            );
            assert_eq!(
                (first.pages, first.fonts),
                baseline,
                "seed={seed:#x} 基线：管线全量 != 引擎全量"
            );

            // 管线段列表即当前文档（拼接不变式）。段 0 是导言（\hsize/\font/
            // \def），替换它会丢掉字体与版心、参考不可比，故随机范围从 1 起。
            let mut current = it.segments().to_vec();
            assert!(current.len() > 1, "文档应切成多段，实际 {}", current.len());

            let mut rng = Rng::new(seed);
            let mut outs = Vec::with_capacity(ROUNDS);
            for round in 0..ROUNDS {
                let k = 1 + rng.below(current.len() - 1);
                let text = random_text(&mut rng);
                let out = it
                    .edit(k, &text)
                    .unwrap_or_else(|e| panic!("seed={seed:#x} 第 {round} 轮编辑段 {k} 报错：{e}"));
                current[k] = text;
                let reference = full_reference(&current.concat());
                assert!(
                    doc_matches(&out, &reference),
                    "seed={seed:#x} 第 {round} 轮编辑段 {k} 后：增量 != 全量（{} 段 / {} 页）",
                    current.len(),
                    out.pages.len()
                );
                outs.push(out);
            }
            Some(outs)
        }

        /// 主靶：八个种子的随机编辑序列，每轮增量 == 全量（逐位）。
        #[test]
        fn incremental_fuzz_random_edits_match_full() {
            for seed in SEEDS {
                let Some(outs) = run_seed(seed) else {
                    // 无 cmr10 度量（CI 无 TeX 环境）：页数门依赖真实字体，跳过。
                    continue;
                };
                assert_eq!(outs.len(), ROUNDS, "seed={seed:#x} 轮数不符");
                assert!(
                    !outs.last().expect("非空").pages.is_empty(),
                    "seed={seed:#x} 末轮无页面"
                );
            }
        }

        /// 稳定性：同种子两次运行逐轮输出一致——防时钟/哈希序/并行非确定性
        /// 混进"模糊"结果（那样的失败不可复现，等于没测）。
        #[test]
        fn incremental_fuzz_same_seed_is_deterministic() {
            let (Some(a), Some(b)) = (run_seed(SEEDS[0]), run_seed(SEEDS[0])) else {
                return; // 资产缺失即跳过（同 run_seed 注释）
            };
            for (round, (x, y)) in a.iter().zip(&b).enumerate() {
                assert_eq!(
                    x.pages, y.pages,
                    "seed 同值第 {round} 轮页面不一致（非确定性）"
                );
                assert_eq!(x.fonts, y.fonts, "seed 同值第 {round} 轮字体表不一致");
            }
        }

        /// 自证锁：oracle 必须能抓到「一侧被篡改」的分歧，否则逐位断言是
        /// 恒真伪证（模糊测试的「去修复必红」前提）。
        #[test]
        fn fuzz_oracle_detects_deliberate_divergence() {
            let doc = build_doc(12);
            let mut it = IncrementalTypesetter::with_tfm_paginated();
            it.compile(&doc).expect("基线编译");
            let mut current = it.segments().to_vec();
            let k = current.len() - 1;
            let text = random_text(&mut Rng::new(7));
            let out = it.edit(k, &text).expect("编辑");
            current[k] = text;
            let reference = full_reference(&current.concat());
            assert!(doc_matches(&out, &reference), "未篡改时 oracle 应判等");

            // 参考侧：翻转首个 Char 的 charcode 一位（真·1 位分歧）。
            let mut tampered = reference.clone();
            assert!(
                flip_first_page_char(&mut tampered.0),
                "参考页面树应含 Char 节点"
            );
            assert!(
                !doc_matches(&out, &tampered),
                "oracle 未发现参考侧 1 位篡改（对拍恒真，模糊测试无效）"
            );

            // 增量侧：少一页（结构性分歧）也必须被抓到。
            let mut tampered = out.clone();
            tampered.pages.pop();
            assert!(
                !doc_matches(&tampered, &reference),
                "oracle 未发现增量侧页面数分歧"
            );
        }
    }

    // ---------- LaTeX 口径基准（#[ignore]，与 bench_edit_paragraph_vs_full 同规） ----------
    /// 真 `latex.fmt` 下的编辑加速比（`#[ignore]`：手动 `--ignored --nocapture` 运行）。
    /// 第十三刀记录值：41 段 / 2 页 → 全量 1236ms、增量 101ms（**12.2x**，复用 21/41）。
    #[test]
    #[ignore]
    fn bench_latex_fmt_edit_vs_full() {
        let Some((root, state)) = latex_assets() else {
            return;
        };
        let mut src = String::from("\\documentclass{article}\n\\begin{document}\n\\section{Bench}\n");
        for i in 0..40 {
            src.push_str(&format!(
                "Paragraph {i} has some ordinary body text that wraps across a line or two in the measure.\n\n"
            ));
        }
        src.push_str("\\end{document}\n");
        let t = Instant::now();
        let mut inc = latex_inc(&root, state.clone());
        let out = inc.compile(&src).expect("LaTeX compile");
        let full_compile = t.elapsed();
        let segs = inc.segments().to_vec();
        let k = segs.iter().position(|s| s.contains("Paragraph 20 ")).unwrap();
        let new_text = segs[k].replace("Paragraph 20 has", "Paragraph 20 now has");
        let edited = replace_segment(&src, &segs, k, &new_text);
        let t = Instant::now();
        let mut fresh = latex_inc(&root, state);
        let ref_setup = t.elapsed();
        let t = Instant::now();
        let reference = fresh.compile(&edited).expect("full ref");
        let full = t.elapsed();
        println!(
            "fresh setup {:.1} ms; full compile body {:.1} ms",
            ref_setup.as_secs_f64() * 1e3,
            full.as_secs_f64() * 1e3
        );
        let t = Instant::now();
        super::incr_phase_reset();
        let inv = inc.edit(k, &new_text).expect("incr edit");
        let incr = t.elapsed();
        super::incr_phase_report();
        {
            let mut hist: std::collections::BTreeMap<&'static str, usize> = Default::default();
            for r in inc.last_rejects().iter().flatten() {
                *hist.entry(r).or_default() += 1;
            }
            for (reason, n) in &hist {
                println!("reject [{n}] {reason}");
            }
            println!(
                "stats executed={} reused={} restarts={} delta_captures={}",
                inc.stats().executed,
                inc.stats().reused,
                inc.stats().restarts,
                inc.stats().delta_captures
            );
        }
        assert_eq!(inv.pages, reference.pages, "pages differ");
        println!(
            "-- LaTeX 场景（{} 段 / {} 页）",
            segs.len(),
            out.pages.len()
        );
        println!(
            "初始 compile {:.1} ms；全量 {:.1} ms；增量 {:.1} ms；加速 {:.2}x 复用 {}/{} 执行 {}",
            full_compile.as_secs_f64() * 1e3,
            full.as_secs_f64() * 1e3,
            incr.as_secs_f64() * 1e3,
            full.as_secs_f64() / incr.as_secs_f64().max(1e-9),
            inc.stats().reused,
            segs.len(),
            inc.stats().executed
        );
    }



    // ---------- 第十九刀：增量编辑 fuzz 扩形状暴露的两处接缝回归锁 ----------

    /// 可观察的 MemVfs（`set_vfs` 吃掉 Box，用 Rc 留观察句柄）。
    #[derive(Debug, Clone)]
    struct ObsVfs(std::rc::Rc<std::cell::RefCell<ntex_io::MemVfs>>);

    impl ObsVfs {
        fn pair() -> (Self, Self) {
            let rc = std::rc::Rc::new(std::cell::RefCell::new(ntex_io::MemVfs::new()));
            (Self(rc.clone()), Self(rc))
        }
        fn put(&self, path: &str, bytes: &[u8]) {
            ntex_io::Vfs::write(&mut *self.0.borrow_mut(), path, bytes).unwrap();
        }
        fn text(&self, path: &str) -> String {
            String::from_utf8_lossy(self.0.borrow().get(path).unwrap_or(b"")).into_owned()
        }
    }

    impl ntex_io::Vfs for ObsVfs {
        fn read(&mut self, p: &str) -> std::io::Result<Option<Vec<u8>>> {
            self.0.borrow_mut().read(p)
        }
        fn write(&mut self, p: &str, b: &[u8]) -> std::io::Result<()> {
            self.0.borrow_mut().write(p, b)
        }
        fn append(&mut self, p: &str, b: &[u8]) -> std::io::Result<()> {
            self.0.borrow_mut().append(p, b)
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    fn write_doc() -> String {
        let mut s = String::from("\\hsize 300pt\n\\vsize 320pt\n\\parindent 0pt\n");
        s.push_str(&font_preamble());
        s.push_str("\\openout0=b19reg.txt\n\n");
        for i in 0..20 {
            s.push_str(&format!(
                "\\immediate\\write0{{line-{i}}} engine keeps checkpoint each paragraph.\\par\n\n"
            ));
        }
        s.push_str("\\par\n");
        s
    }

    /// **接缝 D 回归锁**（第十九刀）：`edit` 回滚到段边界后，
    /// `\immediate\write` 的落盘字节必须按快照还原，重放段只写一次。
    /// 反事实：短路 `vfs_restore` → 文件出现重复行 → 本测试红。
    #[test]
    fn immediate_write_rollback_restores_vfs_bytes() {
        let doc = write_doc();
        let (inj, obs) = ObsVfs::pair();
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.set_vfs(Box::new(inj));
        inc.compile(&doc).expect("compile");
        let segs = inc.segments().to_vec();
        let k = segs
            .iter()
            .position(|s| s.contains("line-15"))
            .expect("write segment 15");
        let new_text = segs[k].replace("line-15", "line-EDIT-15");
        let expected = {
            let mut out = String::new();
            for (i, seg) in segs.iter().enumerate() {
                if i == k {
                    out.push_str(&new_text);
                } else {
                    out.push_str(seg);
                }
            }
            out
        };
        inc.edit(k, &new_text).expect("edit");
        let (inj2, obs2) = ObsVfs::pair();
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        fresh.set_vfs(Box::new(inj2));
        fresh.compile(&expected).expect("fresh compile");
        assert_eq!(
            obs.text("b19reg.txt"),
            obs2.text("b19reg.txt"),
            "增量编辑后的写流字节必须等于全新全量编译"
        );
        assert!(obs.text("b19reg.txt").contains("line-EDIT-15"));
    }

    // 第二十二刀：纯头段 + 多处形状赋值，赋值间保留两段正文以观测失效传播。
    fn parshape_reuse_doc() -> String {
        let mut doc = String::from("\\hsize 300pt\n\\vsize 320pt\n\\parindent 0pt\n");
        doc.push_str(&font_preamble());
        doc.push('\n'); // header-only 段 0
        for i in 0..24 {
            if i % 3 == 0 {
                let (ind1, w1, ind2, w2) = (20, 260, 40, 220);
                doc.push_str(&format!(
                    "E {i} \\parshape 2 {ind1}pt {w1}pt {ind2}pt {w2}pt\n{}\n\n",
                    words_paragraph(i)
                ));
            } else {
                doc.push_str(&format!("E {i} {}\n\n", words_paragraph(i)));
            }
        }
        doc.push_str("\\par\n");
        doc
    }

    /// 同时撤掉 core 组恢复与同步快路防御闸时，本锁应红（复用旧 260pt 行盒）；
    /// 只留防御闸或只修 core 均绿。
    #[test]
    fn parshape_group_scoped_assignment_edit_matches_fresh() {
        let mut doc = format!("\\hsize 300pt\n\\vsize 320pt\n\\parindent 0pt\n{}\n", font_preamble());
        doc.push_str("\\parshape 1 0pt 260pt {\\parshape 1 0pt 100pt}\n\n");
        for i in 0..8 {
            doc.push_str(&format!("{}\n\n", words_paragraph(i)));
        }
        doc.push_str("\\par\n");
        let mut it = IncrementalTypesetter::with_tfm_paginated();
        it.compile(&doc).expect("compile");
        let segs = it.segments().to_vec();
        let k = segs.iter().position(|s| s.contains("\\parshape 1 0pt 260pt")).expect("形状段");
        let new_text = segs[k].replace("260pt", "220pt");
        let expected = replace_segment(&doc, &segs, k, &new_text);
        let got = it.edit(k, &new_text).expect("edit");
        let reference = IncrementalTypesetter::with_tfm_paginated().compile(&expected).expect("fresh compile");
        eprintln!("group: stats={:?}; rejects={:?}", it.stats(), it.last_rejects());
        assert!(got.pages == reference.pages, "{}", page_diff_hint(&got.pages, &reference.pages));
        assert_eq!(got.page_counts, reference.page_counts);
        assert_eq!(it.last_rejects()[k], Some("被编辑段（必算）"));
        assert!(it.last_rejects()[k + 1].is_some(), "首个正文段入口形状已变");
        assert!(it.stats().reused > 0, "stats={:?}", it.stats());
    }

    /// 文档级闸已退役；参数编辑靠值摘要/逐段副作用闸拒绝旧行宽段，
    /// 后续显式赋回原形状后可重新同步，不能再断言整篇 reused == 0。
    #[test]
    fn parshape_parameter_edit_matches_fresh() {
        let doc = parshape_reuse_doc();
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        let out = inc.compile(&doc).expect("compile");
        assert!(out.pages.len() >= 2);
        let segs = inc.segments().to_vec();
        let k = segs.iter().position(|s| s.contains("\\parshape 2 20pt")).expect("parshape 段");
        let new_text = segs[k].replace(
            "\\parshape 2 20pt 260pt 40pt 220pt",
            "\\parshape 2 24pt 250pt 44pt 210pt",
        );
        let expected = {
            let mut o = String::new();
            for (i, seg) in segs.iter().enumerate() {
                o.push_str(if i == k { &new_text } else { seg });
            }
            o
        };
        let got = inc.edit(k, &new_text).expect("edit");
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let reference = fresh.compile(&expected).expect("fresh compile");
        assert!(got.pages == reference.pages, "parshape 编辑后必须逐位一致：{}", page_diff_hint(&got.pages, &reference.pages));
        assert_eq!(got.page_counts, reference.page_counts);
        assert_eq!(inc.last_rejects()[k], Some("被编辑段（必算）"));
        for j in k + 1..k + 3 {
            assert!(inc.last_rejects()[j].is_some(), "段 {j} 的入口形状已变");
        }
        eprintln!("parameter: stats={:?}; rejects={:?}", inc.stats(), inc.last_rejects());
    }

    /// `\global\parshape` 组内赋值必须存活到组外（tex.web unsave retaining；
    /// 排版镜像的 `parshape_stack` 存档同步覆盖）：结果与顶层赋值逐位一致，
    /// 普通组内局部赋值的形状则在组尾恢复为空。
    /// 几何材料用显式 rule/skip（不依赖 TFM）：60pt 下 8 根 10pt 规则折 2 行，
    /// 恢复为空后 200pt 单行——两形页树必然可区分。
    #[test]
    fn parshape_global_inside_group_survives_group_end() {
        let rules = (0..8)
            .map(|_| "\\vrule width10pt height1pt depth0pt")
            .collect::<Vec<_>>()
            .join("\\hskip2pt ");
        let doc = |shape: &str| {
            format!(
                "\\hsize 200pt\n\\vsize 30pt\n\\parindent 0pt\n\\baselineskip 10pt\n\\topskip 0pt\n{shape}\n\n\\noindent {rules}\\par\n"
            )
        };
        let top = IncrementalTypesetter::with_tfm_paginated()
            .compile(&doc("\\parshape 1 0pt 60pt"))
            .expect("compile");
        let global = IncrementalTypesetter::with_tfm_paginated()
            .compile(&doc("{\\global\\parshape 1 0pt 60pt}"))
            .expect("compile");
        let local = IncrementalTypesetter::with_tfm_paginated()
            .compile(&doc("{\\parshape 1 0pt 60pt}"))
            .expect("compile");
        assert!(
            top.pages == global.pages,
            "{}",
            page_diff_hint(&top.pages, &global.pages)
        );
        assert_eq!(top.page_counts, global.page_counts);
        assert!(
            top.pages != local.pages,
            "组内局部 \\parshape 必须在组尾恢复为空（60pt 两行 vs 200pt 单行）"
        );
    }

    /// 递归收集盒维度摘要（kind, width, 直接 HBox 子节点数）——几何断言用
    /// （探针用显式 vrule/hskip 宽度，不依赖字体度量）。
    fn collect_box_dims(
        nodes: &[crate::node::Node],
        out: &mut Vec<(crate::node::BoxKind, i64, usize)>,
    ) {
        use crate::node::{BoxKind, Node};
        for n in nodes {
            if let Node::Box(b) = n {
                let hboxes = b
                    .children
                    .iter()
                    .filter(|c| matches!(c, Node::Box(k) if k.kind == BoxKind::HBox))
                    .count();
                out.push((b.kind, b.width, hboxes));
                collect_box_dims(&b.children, out);
            }
        }
    }

    /// **review P1 回归锁**：组内 `\parshape` 的开放段落须用组内形状折行。
    /// `\parshape 200pt` 之后 `\vbox{\parshape 30pt \noindent …}` 在组尾
    /// `sink.group_end` 里**先折行、后弹 parshape_stack**（tex.web L21059-21069
    /// end_graf 先于 unsave）；core restore 若提前推 sink 会把形状盖成外层值。
    /// GT 同构探针（真 `tex`）：`\parshape 200pt` +
    /// `\vbox{\parshape 60pt \noindent A…}` → `\vbox(18.83331+0.0)x60.0` 两行。
    /// 反事实：save.rs restore 臂恢复 `sink.set_parshape` → vbox 变 200pt 单行。
    #[test]
    fn vbox_parshape_restores_after_paragraph_linebreak() {
        let rules = (0..8)
            .map(|_| "\\vrule width10pt height1pt depth0pt")
            .collect::<Vec<_>>()
            .join("\\hskip2pt ");
        let doc = format!(
            "\\hsize 300pt\n\\vsize 300pt\n\\parindent 0pt\n\\topskip 0pt\n\
             \\parshape 1 0pt 200pt\n\
             \\setbox0=\\vbox{{\\parshape 1 0pt 30pt \\noindent {rules}}}\\box0\\par\n"
        );
        let out = IncrementalTypesetter::with_tfm_paginated()
            .compile(&doc)
            .expect("compile");
        let mut dims = Vec::new();
        collect_box_dims(&out.pages[0].children, &mut dims);
        let vbox = dims
            .iter()
            .find(|(k, _, _)| *k == crate::node::BoxKind::VBox)
            .expect("页面应含 \\vbox");
        assert_eq!(
            vbox.1,
            30 * 65536,
            "组内段落须按内层 \\parshape 30pt 折行（GT: \\vbox x60.0 / 两行）；dims={dims:?}"
        );
        assert_eq!(
            vbox.2, 4,
            "8×10pt 规则 + 2pt skip 在 30pt 行宽下应为 4 行 hbox"
        );
    }

    /// 对齐单元是静默 eqtb 组（无 group_begin/group_end 事件）：单元内
    /// `\parshape 30pt` 必须在 `align_cell_end` 收段后回落外层 200pt。
    /// 同一对齐的下一单元放 `\vbox` 正文（单元本身受限水平不折行，vbox 内
    /// 段落按当时的 builder 形状折行）：形状正确回落 → vbox 宽 200pt（单行）；
    /// 撤去 align_cell_begin/end 的 parshape_stack 推弹 → 下一单元继承 30pt
    /// （vbox 宽 30pt / 4 行）——故本锁能区分「单元作用域」而不仅是外层组恢复。
    #[test]
    fn parshape_align_cell_group_scope() {
        let rules = (0..8)
            .map(|_| "\\vrule width10pt height1pt depth0pt")
            .collect::<Vec<_>>()
            .join("\\hskip2pt ");
        let doc = format!(
            "\\hsize 300pt\n\\vsize 300pt\n\\parindent 0pt\n\\topskip 0pt\n\
             \\parshape 1 0pt 200pt\n\
             \\halign{{#\\cr \\parshape 1 0pt 30pt \\vrule width5pt height1pt depth0pt\\cr \\vbox{{\\noindent {rules}}}\\cr}}\n\
             \\noindent {rules}\\par\n"
        );
        let out = IncrementalTypesetter::with_tfm_paginated()
            .compile(&doc)
            .expect("compile");
        let mut dims = Vec::new();
        collect_box_dims(&out.pages[0].children, &mut dims);
        assert!(
            dims.iter()
                .any(|(k, w, _)| *k == crate::node::BoxKind::VBox && *w == 200 * 65536),
            "单元内形状必须回落外层 200pt（下一单元 vbox 宽 200pt）；dims={dims:?}"
        );
        assert!(
            !dims.iter()
                .any(|(k, w, _)| *k == crate::node::BoxKind::VBox && *w == 30 * 65536),
            "单元形状不得泄漏到下一单元（不应出现 30pt vbox）；dims={dims:?}"
        );
        assert!(
            dims.iter()
                .any(|(k, w, _)| *k == crate::node::BoxKind::HBox && *w == 200 * 65536),
            "单元后正文应按外层 200pt 折行（单行）；dims={dims:?}"
        );
    }

    /// 同一形状文档的纯正文词编辑必须恢复段复用；加回文档级闸即红。
    #[test]
    fn parshape_doc_word_edit_reuses_segments_and_matches_fresh() {
        let doc = parshape_reuse_doc();
        let mut it = IncrementalTypesetter::with_tfm_paginated();
        it.compile(&doc).expect("compile");
        let segs = it.segments().to_vec();
        let k = segs.iter().position(|s| s.starts_with("E 10 ")).expect("正文段");
        assert!(!segs[k].contains("\\parshape"));
        let word = words_paragraph(10).split_whitespace().next().expect("词").to_owned();
        let new_text = segs[k].replacen(&word, "replacement", 1);
        assert_ne!(new_text, segs[k]);
        let expected = replace_segment(&doc, &segs, k, &new_text);
        let got = it.edit(k, &new_text).expect("edit");
        let reference = IncrementalTypesetter::with_tfm_paginated().compile(&expected).expect("fresh compile");
        assert!(got.pages == reference.pages, "{}", page_diff_hint(&got.pages, &reference.pages));
        assert_eq!(got.page_counts, reference.page_counts);
        assert!(it.stats().reused > 0, "stats={:?}", it.stats());
        assert_eq!(it.last_rejects()[k], Some("被编辑段（必算）"));
        eprintln!("word: stats={:?}", it.stats());
    }

    /// 编辑靠后的形状段：此前正文可注入；其后两段沿用新形状必须拒绝，
    /// 下一处显式形状赋值再把状态收敛到原值。检查缓存存在，避免把未重放误作复用。
    #[test]
    fn parshape_parameter_edit_invalidates_changed_region_only() {
        let doc = parshape_reuse_doc();
        let mut it = IncrementalTypesetter::with_tfm_paginated();
        it.compile(&doc).expect("compile");
        let segs = it.segments().to_vec();
        let k = segs.iter().position(|s| s.starts_with("E 12 ")).expect("靠后形状段");
        let start = (0..=k).rev().find(|&j|
            it.bounds[j].as_ref().is_some_and(|b| b.rollback.is_some())
        ).expect("回滚点");
        assert!(start < k, "编辑点前必须有实际重放的正文段");
        let new_text = segs[k].replace("20pt 260pt 40pt 220pt", "24pt 250pt 44pt 210pt");
        assert_ne!(new_text, segs[k]);
        let expected = replace_segment(&doc, &segs, k, &new_text);
        let got = it.edit(k, &new_text).expect("edit");
        let reference = IncrementalTypesetter::with_tfm_paginated().compile(&expected).expect("fresh compile");
        assert!(got.pages == reference.pages, "{}", page_diff_hint(&got.pages, &reference.pages));
        assert_eq!(got.page_counts, reference.page_counts);
        assert_eq!(it.last_rejects()[k], Some("被编辑段（必算）"));
        for j in k + 1..k + 3 {
            assert!(it.last_rejects()[j].is_some(), "段 {j} 的入口形状已变");
        }
        eprintln!("region resync: stats={:?}; rejects={:?}", it.stats(), it.last_rejects());
        assert!(segs[k + 3].contains("\\parshape"));
        assert!(segs[k + 4].starts_with("E "));
        assert!(it.cache[k + 4].is_some());
        assert_eq!(it.last_rejects()[k + 4], None);
        // 仅检查实际回滚点 start 与编辑点之间的段，排除未访问前缀的 None。
        assert!(it.stats().reused > 0, "stats={:?}", it.stats());
        assert!((start..k).any(|j| segs[j].starts_with("E ")
            && !segs[j].contains("\\parshape")
            && it.cache[j].is_some() && it.last_rejects()[j].is_none()), "rejects={:?}", it.last_rejects());
        eprintln!("region: stats={:?}; rejects={:?}", it.stats(), it.last_rejects());
    }

    /// E 暴露的独立接缝：对齐行直接 extend 主列表也要录入贡献缓存。
    /// 不含 parshape，恒等编辑后必须复用表格且与全新 compile 逐位一致。
    #[test]
    fn halign_cached_contribution_matches_fresh() {
        let mut doc = format!("\\hsize 300pt\n\\vsize 320pt\n{}\n", font_preamble());
        doc.push_str("\\halign{#\\hfil&\\hfil#\\cr alpha&beta\\cr gamma&delta\\cr}\n\n");
        for i in 0..12 { doc.push_str(&format!("{}\n\n", words_paragraph(i))); }
        let mut it = IncrementalTypesetter::with_tfm_paginated();
        it.compile(&doc).expect("compile");
        let segs = it.segments().to_vec();
        let table = segs.iter().position(|s| s.contains("\\halign")).expect("表格段");
        let got = it.edit(0, &segs[0]).expect("identity edit");
        let reference = IncrementalTypesetter::with_tfm_paginated().compile(&doc).expect("fresh compile");
        assert!(got.pages == reference.pages, "{}", page_diff_hint(&got.pages, &reference.pages));
        assert_eq!(got.page_counts, reference.page_counts);
        assert!(it.stats().reused > 0);
        assert!(it.cache[table].is_some());
        assert_eq!(it.last_rejects()[table], None);
    }

    /// **接缝 F 回归锁**（第二十刀）：文档首段把「头定义（含 `\vsize`/`\hsize`）
    /// 与正文」混在同一段时，段 0 的缓存贡献是在**段内**参数生效后产出的；注入
    /// 期若仍用段前参数镜像，页目标还是 0，每个行盒各断出一张零高页（现场
    /// `base=2 / edit=6`，前 5 页 height=0）。`seed_params_for_injection` 把参数
    /// 镜像提前推到段后值后逐位一致。
    /// 反事实：注释掉注入前的 `seed_params_for_injection` 调用 → 本测试红。
    #[test]
    fn mixed_header_first_segment_identity_edit_matches_base() {
        let mut doc = String::from("\\hsize 300pt\n\\vsize 320pt\n\\parindent 0pt\n");
        doc.push_str(&font_preamble());
        doc.push_str("Fuzz 0 ");
        doc.push_str(&words_paragraph(0));
        doc.push_str("\n\n");
        for i in 1..8 {
            doc.push_str(&format!("Fuzz {i} {}\n\n", words_paragraph(i)));
        }
        doc.push_str("\\par\n");
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        let base = inc.compile(&doc).expect("compile");
        assert!(base.pages.len() >= 2, "探针文档须多页");
        assert!(
            base.pages.iter().all(|p| p.height > 0),
            "基线不应有零高页"
        );
        let segs = inc.segments().to_vec();
        assert!(
            segs[0].contains("Fuzz 0"),
            "段 0 必须是「头定义 + 正文」混合段"
        );
        // 段 0 有回滚点 → 编辑段 1 会回滚到段 0 前重放，段 0 走缓存复用。
        let same = segs[1].clone();
        let got = inc.edit(1, &same).expect("identity edit");
        let heights = |p: &[std::rc::Rc<crate::node::BoxNode>]| -> Vec<i64> {
            p.iter().map(|b| b.height).collect()
        };
        assert!(
            got.pages == base.pages,
            "恒等编辑必须与基线逐位一致：页数 {} vs {}，页高 {:?} vs {:?}；{}",
            got.pages.len(),
            base.pages.len(),
            heights(&got.pages),
            heights(&base.pages),
            page_diff_hint(&got.pages, &base.pages)
        );
        assert!(
            inc.stats().reused > 0,
            "该形状应走复用路径（否则锁不到注入面）"
        );
        // 真编辑同样对拍全新全量编译。
        let new_text = segs[1].replace("Fuzz 1", "Fuzz EDIT");
        let mut edited_segs = segs.clone();
        edited_segs[1] = new_text.clone();
        let expected: String = edited_segs.concat();
        let got2 = inc.edit(1, &new_text).expect("edit");
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let reference = fresh.compile(&expected).expect("fresh compile");
        assert!(
            got2.pages == reference.pages,
            "混合首段编辑后必须与全量一致：页数 {} vs {}，页高 {:?} vs {:?}；{}",
            got2.pages.len(),
            reference.pages.len(),
            heights(&got2.pages),
            heights(&reference.pages),
            page_diff_hint(&got2.pages, &reference.pages)
        );
        assert!(got2.pages.iter().all(|p| p.height > 0), "不得出现零高空页");
    }

    /// **接缝 G 回归锁**（第二十刀 review P1）：段内**先出材料、后改排版参数**
    /// 时，注入前播种段后参数会让先前材料用错页目标/页首胶水——本探针第二段
    /// `\topskip 30pt` 出现在材料之后，恒等编辑若复用该段，页首胶水会按 30pt 排
    /// （基线 10pt）且页数不同。修法 = 段内「材料之后发生参数变更」的段不进注入
    /// 通道（`SegmentCache::late_param`）。
    /// 反事实：删掉 `late_param` 闸 → 本测试红（拒绝原因断言失败；该探针页数
    /// 巧合相同，页首胶水的可观测行为断言由下一把 `group_scoped_*` 锁覆盖）。
    #[test]
    fn late_layout_param_change_after_material_identity_edit_matches_base() {
        let doc = "\\vsize100pt\\hsize100pt\\topskip10pt\\parindent0pt\n\
                   \\font\\tenrm=cmr10\\tenrm\\textfont0=\\tenrm\n\
                   \n\
                   \\hbox{\\vrule width1pt height1pt depth0pt}\\penalty-10000 \\topskip30pt\n\
                   \n\
                   \\hbox{\\vrule width1pt height1pt depth0pt}\n";
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        let base = inc.compile(doc).expect("compile");
        let segs = inc.segments().to_vec();
        let last = segs.len() - 1;
        let got = inc.edit(last, &segs[last]).expect("identity edit");
        assert!(
            got.pages == base.pages,
            "材料之后改参数段不得走播种注入：页数 {} vs {}，页高 {:?} vs {:?}；{}",
            got.pages.len(),
            base.pages.len(),
            got.pages.iter().map(|p| p.height).collect::<Vec<_>>(),
            base.pages.iter().map(|p| p.height).collect::<Vec<_>>(),
            page_diff_hint(&got.pages, &base.pages)
        );
        assert!(
            inc.last_rejects()
                .iter()
                .flatten()
                .any(|r| r.contains("材料之后变更排版参数")),
            "该段必须被 late_param 闸拒复用，实际拒绝原因：{:?}",
            inc.last_rejects()
        );
    }

    /// **接缝 H 回归锁**（第二十刀）：组作用域的页构建参数在**组内贡献材料**
    /// 后于组尾恢复（`{\topskip30pt\hbox{…}}`）。tex.web 在**贡献时**读当前
    /// `\topskip`（§1004 `<Initialize the current page, insert the \.{\\topskip}
    /// glue...\>`：`new_skip_param(top_skip_code)`），故页首胶水 = 30pt − 盒高
    /// 1pt = 29pt（真 `tex` 探针实测 `\glue(\topskip) 29.0`）。缓存段注入只能
    /// 整段用一套参数（段后镜像已回 10pt），先前材料会得 9pt——时点不可复现，
    /// 该段必须保守执行（`group_end` 恢复处置 `param_after_material`）。
    /// 反事实：删掉 `group_end` 里的置位 → 本测试红（页 0 页首胶水 9pt）。
    #[test]
    fn group_scoped_topskip_restore_after_material_rejects_reuse() {
        let mut doc = String::from("\\hsize100pt\\vsize100pt\\topskip10pt\\parindent0pt\n");
        doc.push_str(&font_preamble());
        doc.push('\n');
        doc.push_str("{\\topskip30pt\\hbox{\\vrule width1pt height1pt depth0pt}}\\penalty-10000 % 0\n\n");
        for i in 1..10 {
            doc.push_str(&format!("\\hbox{{\\vrule width1pt height1pt depth0pt}}\\penalty-10000 % {i}\n\n"));
        }
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        let base = inc.compile(&doc).expect("compile");
        // 基线页首胶水 = 组内 \topskip(30pt) − 盒高(1pt) = 1900544sp（GT 29.0）。
        match base.pages[0].children.first() {
            Some(crate::node::Node::Glue { width, .. }) => assert_eq!(
                *width, 1900544,
                "页首胶水应为组内 \\topskip−盒高＝29pt（tex.web 贡献时读数，GT 实测 29.0）"
            ),
            other => panic!("页 0 首节点应为页首胶水，实际 {other:?}"),
        }
        let segs = inc.segments().to_vec();
        let got = inc.edit(3, &segs[3]).expect("identity edit");
        assert!(
            got.pages == base.pages,
            "恒等编辑必须与基线逐位一致：页数 {} vs {}；{}",
            got.pages.len(),
            base.pages.len(),
            page_diff_hint(&got.pages, &base.pages)
        );
        // 行为锁（review P1-4）：不仅看拒绝原因——恒等编辑后的页 0 页首胶水也
        // 必须仍是组内 \topskip−盒高＝29pt（若闸失效、注入用段后 10pt，会变 9pt）。
        match got.pages[0].children.first() {
            Some(crate::node::Node::Glue { width, .. }) => assert_eq!(
                *width, 1900544,
                "复用后页 0 首胶水仍须是 29pt（group_end 恢复闸未生效）"
            ),
            other => panic!("页 0 首节点应为页首胶水，实际 {other:?}"),
        }
        assert!(
            inc.last_rejects()
                .iter()
                .flatten()
                .any(|r| r.contains("材料之后变更排版参数")),
            "组内改页构建参数后恢复的段必须被拒复用，实际拒绝原因：{:?}",
            inc.last_rejects()
        );
    }

    /// **接缝 I 回归锁**（第二十刀 review P1）：`\vsize` 有两条通道——镜像
    /// `params.vsize` 与事件面 `PageBuilder::vsize_live`（优先）。段复用注入
    /// 时必须两者一起对齐到段后快照：本探针段 8 在材料**之前**改 `\vsize`
    /// （`late_param=false`，非中性段在空偏差重放时仍可走注入），而回滚点段 8
    /// 的活事件面还停在段 0 的 300pt（`Some(300pt)` 会压过播种的镜像 40pt）。
    /// 若不播种事件面，段 8 的六个盒按 300pt 断页（1 页）而非基线（多页）。
    /// 反事实：删掉 `seed_params_for_injection` 的 `set_vsize_live` → 页数不等。
    #[test]
    fn vsize_event_face_seeded_for_injected_segment() {
        let mut doc = String::from("\\hsize100pt\\vsize300pt\\parindent0pt\n");
        doc.push_str(&font_preamble());
        doc.push('\n');
        for i in 1..8 {
            doc.push_str(&format!(
                "\\hbox{{\\vrule width10pt height20pt depth0pt}}\\penalty-10000 % p{i}\n\n"
            ));
        }
        doc.push_str("\\vsize40pt\n");
        for _ in 0..6 {
            doc.push_str("\\hbox{\\vrule width10pt height20pt depth0pt}\n");
        }
        doc.push('\n');
        doc.push_str("\\hbox{\\vrule width10pt height20pt depth0pt}\\penalty-10000 % tail\n\n");
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        let base = inc.compile(&doc).expect("compile");
        let segs = inc.segments().to_vec();
        assert!(segs.len() >= 10, "探针须至少 10 段，实际 {}", segs.len());
        assert!(
            segs[8].contains("\\vsize40pt"),
            "段 8 必须是「材料前改 \\vsize」段，实际 {:?}",
            segs[8]
        );
        let got = inc.edit(9, &segs[9]).expect("identity edit");
        assert!(
            inc.stats().reused > 0,
            "段 8 应走缓存注入（否则锁不到事件面播种）：{:?}",
            inc.stats()
        );
        assert!(
            inc.last_rejects()[8].is_none(),
            "段 8 应被复用而非拒绝，实际 {:?}",
            inc.last_rejects()[8]
        );
        assert!(
            got.pages == base.pages,
            "段 8 事件面播种后必须与基线逐位一致：页数 {} vs {}；{}",
            got.pages.len(),
            base.pages.len(),
            page_diff_hint(&got.pages, &base.pages)
        );
    }

    /// **事件面同值赋值锁**（第二十刀 review 二轮 P1）：`\vsize` 镜像与事件面
    /// 两条通道可能分叉——本探针段 8：组内 `\vsize40pt` 无材料（组尾只回滚
    /// 镜像到 300pt、事件面停在 40pt），随后 3 个 hbox 在 `\penalty0` 断点下按
    /// 40pt 页目标断成 2 页；段尾 `\vsize300pt` 与镜像同值却把事件面 40→300。
    /// 只比镜像的 `changed` 会漏置 `late_param`，复用时按段后 300pt 播种 →
    /// 3 个盒挤进 1 页（与基线页数不同）。
    /// 反事实：删掉 `param_changed` 的 `event_vsize_changed` → 本测试红
    /// （段 8 未被拒且页数不等）。
    #[test]
    fn vsize_same_mirror_assignment_after_event_face_drift_rejects_reuse() {
        let mut doc = String::from("\\hsize100pt\\vsize300pt\\parindent0pt\\topskip0pt\n");
        doc.push_str(&font_preamble());
        doc.push('\n');
        for i in 1..8 {
            doc.push_str(&format!(
                "\\hbox{{\\vrule width10pt height20pt depth0pt}}\\penalty-10000 % p{i}\n\n"
            ));
        }
        // 段 8：组内改 \vsize（无材料 → 组尾不置闸），事件面停在 40pt、镜像
        // 回到 300pt；三个盒按 40pt 页目标断页，末行 \vsize300pt 镜像同值但
        // 事件面 40→300。
        doc.push_str("{\\vsize40pt}\n");
        for _ in 0..3 {
            doc.push_str("\\hbox{\\vrule width10pt height20pt depth0pt}\\penalty0\n");
        }
        doc.push_str("\\vsize300pt\n\n");
        doc.push_str("\\hbox{\\vrule width10pt height20pt depth0pt}\\penalty-10000 % tail\n\n");
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        let base = inc.compile(&doc).expect("compile");
        assert!(base.pages.len() >= 2, "探针须多页，实际 {}", base.pages.len());
        let segs = inc.segments().to_vec();
        assert!(segs.len() >= 10, "探针须至少 10 段，实际 {}", segs.len());
        assert!(
            segs[8].contains("\\vsize40pt") && segs[8].contains("\\vsize300pt"),
            "段 8 必须是「组内改 \\\\vsize + 段尾同值赋值」段，实际 {:?}",
            segs[8]
        );
        let got = inc.edit(9, &segs[9]).expect("identity edit");
        assert!(
            inc.last_rejects()[8]
                .is_some_and(|r| r.contains("材料之后变更排版参数")),
            "段 8 必须被 late_param 闸拒复用，实际 {:?}",
            inc.last_rejects()[8]
        );
        assert!(
            got.pages == base.pages,
            "事件面漂移后的同值赋值段不得走播种注入：页数 {} vs {}；{}",
            got.pages.len(),
            base.pages.len(),
            page_diff_hint(&got.pages, &base.pages)
        );
    }

    /// **接缝 J 回归锁**（第二十刀 review P1-3）：页构建器打包时还读
    /// `\holdinginserts`（`page.rs` fire_up/insert_accumulate）。段内**先贡献
    /// 插入材料、后改 `\holdinginserts`** 时，缓存注入若按段后值播种会把页 0
    /// 的插入节点留在页盒树里（基线在 `\penalty-10000` 点火时仍为 0，插入体
    /// 进 box200、页盒树无 `Ins` 节点）。`param_after_material` 必须把该参数
    /// 纳入时序闸，段保守执行。
    /// 反事实：删掉 `ParamKind::MiscInt(50)` 判定 → 页 0 多出 Ins 节点。
    #[test]
    fn holdinginserts_change_after_material_rejects_reuse() {
        let mut doc = String::from(
            "\\hsize100pt\\vsize100pt\\parindent0pt \\count200=1000 \\dimen200=50pt \\skip200=0pt\n",
        );
        doc.push_str(&font_preamble());
        doc.push('\n');
        doc.push_str(
            "\\holdinginserts0 \\insert200{\\hbox{\\vrule width10pt height10pt depth0pt}}\
             \\penalty-10000 \\holdinginserts1 % ins\n\n",
        );
        doc.push_str("\\hbox{\\vrule width10pt height10pt depth0pt}\n");
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        let base = inc.compile(&doc).expect("compile");
        assert!(!base.pages.is_empty(), "探针须产页");
        let segs = inc.segments().to_vec();
        let last = segs.len() - 1;
        let got = inc.edit(last, &segs[last]).expect("identity edit");
        assert!(
            got.pages == base.pages,
            "材料之后改 \\holdinginserts 段不得走播种注入：页数 {} vs {}；{}",
            got.pages.len(),
            base.pages.len(),
            page_diff_hint(&got.pages, &base.pages)
        );
        assert!(
            inc.last_rejects()
                .iter()
                .flatten()
                .any(|r| r.contains("材料之后变更排版参数")),
            "该段必须被 late_param 闸拒复用，实际拒绝原因：{:?}",
            inc.last_rejects()
        );
    }

    /// **review 锁（第二十刀）**：修复前 `seed_params_for_injection` 只推镜像
    /// `params`（现同时对齐事件面），而页构建器读 `\vsize` 有两条通道——事件面
    /// `PageBuilder::vsize_live`（`param_changed` 置位）优先于镜像
    /// （`PageBuilder::live_vsize` 兜底）。理论上「被注入段的段后 `\vsize`
    /// 与事件面现值不同」会让播种被遮蔽。本锁把该形状钉住：中段（材料**之前**）
    /// 改 `\vsize`，编辑**它之前**的段 → 该段走缓存注入，结果须与全新全量
    /// 编译逐位一致。本锁同时断言改 `\vsize` 的目标段**确实被复用**
    /// （`last_rejects()[vs] == None`，`reused > 0` 本身只证明「有段复用」）；
    /// 事件面同值赋值洞由
    /// `vsize_same_mirror_assignment_after_event_face_drift_rejects_reuse` 锁住。
    #[test]
    fn mid_document_vsize_change_after_earlier_edit_matches_fresh() {
        let mut doc = String::from("\\hsize200pt\\vsize300pt\\parindent0pt\n");
        doc.push_str(&font_preamble());
        doc.push('\n');
        doc.push_str(&format!("Probe A {}\n\n", words_paragraph(1)));
        doc.push_str("\\vsize120pt\n\n");
        for i in 2..14 {
            doc.push_str(&format!(
                "\\hbox{{\\vrule width1pt height20pt depth0pt}}\\penalty-10000 % {i}\n\n"
            ));
        }
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        let base = inc.compile(&doc).expect("compile");
        assert!(base.pages.len() >= 2, "探针须多页，实际 {}", base.pages.len());
        let segs = inc.segments().to_vec();
        let vs = segs
            .iter()
            .position(|s| s.contains("\\vsize120pt"))
            .expect("含 \\vsize 段");
        let new1 = format!("Probe A edited {}\n\n", words_paragraph(2));
        let mut edited_segs = segs.clone();
        edited_segs[1] = new1.clone();
        let got = inc.edit(1, &new1).expect("edit");
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let reference = fresh.compile(&edited_segs.concat()).expect("fresh");
        assert!(
            inc.stats().reused > 0,
            "改 \\\\vsize 段应走缓存注入（否则锁不到 vsize 事件面遮蔽）：{:?}",
            inc.stats()
        );
        assert!(
            inc.last_rejects()[vs].is_none(),
            "改 \\\\vsize 的段应被复用而非拒绝（否则锁不到事件面播种），实际 {:?}",
            inc.last_rejects()[vs]
        );
        assert!(
            got.pages == reference.pages,
            "中段改 \\vsize 后的缓存注入必须与全量一致：页数 {} vs {}；{}",
            got.pages.len(),
            reference.pages.len(),
            page_diff_hint(&got.pages, &reference.pages)
        );
    }

    /// 增删改查诊断：定位首个差异页并给出该页维数与首两个子节点。
    ///
    /// 页数/页高相同、差异在页首胶水（`\topskip`）或更深层节点时，仅打印页数
    /// 与页高完全看不出问题（第二十刀反事实亲跑：`页数 10 vs 10` 而实为页首
    /// 胶水 9pt vs 29pt）。逐页 `Rc` 身份快查后落到首个非同一页。
    fn page_diff_hint(
        got: &[std::rc::Rc<crate::node::BoxNode>],
        want: &[std::rc::Rc<crate::node::BoxNode>],
    ) -> String {
        for i in 0..got.len().max(want.len()) {
            match (got.get(i), want.get(i)) {
                (Some(a), Some(b)) if std::rc::Rc::ptr_eq(a, b) => {}
                (Some(a), Some(b)) => {
                    return format!(
                        "首个差异页 p{i}: got(w={},h={},d={},children={:?}) vs want(w={},h={},d={},children={:?})",
                        a.width,
                        a.height,
                        a.depth,
                        a.children.iter().take(2).collect::<Vec<_>>(),
                        b.width,
                        b.height,
                        b.depth,
                        b.children.iter().take(2).collect::<Vec<_>>()
                    );
                }
                _ => {
                    return format!(
                        "页 {i} 仅一侧存在（got={} 页 / want={} 页）",
                        got.len(),
                        want.len()
                    );
                }
            }
        }
        "逐页 Rc 身份全等（差异在页内更深层或非页序列字段）".to_string()
    }

    fn words_paragraph(i: usize) -> String {
        let mut s = String::new();
        for w in 0..40 {
            s.push_str(WORDS[(i * 7 + w * 3) % WORDS.len()]);
            s.push(' ');
        }
        s.pop();
        s
    }



    /// **第二十一刀回归锁**：段 0 混放材料与 `\count200=2000`（insert 缩放），
    /// 编辑末段，段 0 真复用；去掉 insert_regs 播种即首个页高不等。
    #[test]
    fn insert_regs_seeded_for_injected_segment() {
        let mut doc = String::from("\\hsize200pt\\vsize100pt\\parindent0pt\\topskip0pt\n");
        doc.push_str(&font_preamble());
        doc.push_str("\\count200=2000 \\dimen200=0pt \\skip200=0pt\n");
        for i in 0..4 {
            doc.push_str(&format!("Probe {i} "));
            for _ in 0..8 {
                doc.push_str("\\hbox{\\vrule width10pt height10pt depth0pt}\\insert200{\\hbox{\\vrule width10pt height10pt depth0pt}}");
            }
            doc.push_str("\n\n");
        }
        doc.push_str("\\hbox{\\vrule width10pt height10pt depth0pt}\\par\n");
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        let base = inc.compile(&doc).expect("compile");
        let segs = inc.segments().to_vec();
        let last = segs.len() - 1;
        let got = inc.edit(last, &segs[last]).expect("identity edit");
        assert!(base.pages.len() >= 2);
        assert!(inc.stats().reused > 0);
        assert!(inc.last_rejects()[0].is_none());
        assert!(
            got.pages == base.pages,
            "insert_regs 滞后：页数 {} vs {}；{}",
            got.pages.len(),
            base.pages.len(),
            page_diff_hint(&got.pages, &base.pages)
        );
    }

    /// 全新全量 compile 是页树 oracle；几何比较先于拒绝原因检查，
    /// 确保反事实失效不仅是一个诊断字符串变化。
    fn check_insert_regs_segment(body: &str, late: bool) {
        let material = "\\hbox{\\vrule width10pt height10pt depth0pt}\\insert200{\\hbox{\\vrule width10pt height10pt depth0pt}}";
        let doc = format!(
            "\\hsize200pt\\vsize100pt\\parindent0pt\\topskip0pt\n{}\\count200=1000 \\dimen200=1000pt \\skip200=0pt\n\n{}\n\n{}\n\n\\hbox{{\\vrule width10pt height10pt depth0pt}}\\par\n",
            font_preamble(), body.replace("MATERIAL", &material.repeat(16)), material.repeat(16),
        );
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        let base = inc.compile(&doc).expect("compile");
        let segs = inc.segments().to_vec();
        let target = segs
            .iter()
            .position(|s| s.contains("count200") && s.contains("hbox"))
            .expect("target segment");
        let last = segs.len() - 1;
        assert!(target < last);
        let got = inc.edit(last, &segs[last]).expect("identity edit");
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let reference = fresh.compile(&doc).expect("fresh compile");
        assert!(base.pages == reference.pages);
        assert!(base.pages.len() >= 2);
        assert!(
            got.pages == reference.pages,
            "insert geometry: pages {} vs {}; {}",
            got.pages.len(),
            reference.pages.len(),
            page_diff_hint(&got.pages, &reference.pages)
        );
        if late {
            assert!(
                inc.last_rejects()[target]
                    .as_ref()
                    .is_some_and(|s| s.contains("材料之后变更排版参数")),
                "rejects={:?}",
                inc.last_rejects()
            );
        } else {
            assert!(
                inc.last_rejects()[target].is_none(),
                "rejects={:?}",
                inc.last_rejects()
            );
            assert!(inc.stats().reused > 0);
        }
    }

    #[test]
    fn insert_regs_late_change_after_material_rejects_reuse() {
        check_insert_regs_segment("% target\nMATERIAL\\count200=2000", true);
    }

    #[test]
    fn group_scoped_insert_regs_restore_after_material_rejects_reuse() {
        check_insert_regs_segment("% target\n{\\count200=2000 MATERIAL}", true);
    }

    #[test]
    fn insert_regs_written_before_material_segment_reused_and_matches() {
        check_insert_regs_segment("% target\n\\count200=500 MATERIAL", false);
    }

    #[test]
    fn insert_regs_same_value_write_after_material_not_late() {
        check_insert_regs_segment("% target\nMATERIAL\\count200=1000", false);
    }
    /// 旧录制时类 200 未用；真实前缀编辑新增 hold-over，必须按活历史复验。
    #[test]
    fn late_insert_regs_rechecked_after_prefix_edit() {
        let material = "\\hbox{\\vrule width10pt height10pt depth0pt}";
        let doc = format!(
            "\\hsize200pt\\vsize100pt\\topskip0pt\\parindent0pt\\count200=1000 \\dimen200=15pt\\skip200=0pt\n\n{material}\\vskip0pt\n\n{}\\count200=2000\n\n{}\n\n",
            material.repeat(16), material.repeat(16)
        );
        let mut inc = IncrementalTypesetter::with_tfm_paginated();
        inc.compile(&doc).expect("旧文档");
        let mut segs = inc.segments().to_vec();
        let prefix = segs.iter().position(|s| s.contains("vskip0pt")).unwrap();
        let target = segs
            .iter()
            .position(|s| s.contains("count200=2000"))
            .unwrap();
        let cache = inc.cache[target].as_ref().unwrap();
        assert!(!cache.late_param, "录制时类 200 未用");
        assert!(cache.late_insert_regs.contains(&200));
        // 真编辑但仍未用类 200：不得把所有材料后寄存器写一概拒绝。
        let unused = format!("{material}\\vskip1pt\n\n");
        segs[prefix] = unused.clone();
        let got = inc.edit(prefix, &unused).expect("未用类对照编辑");
        assert!(
            inc.last_rejects()[target].is_none(),
            "{:?}",
            inc.last_rejects()
        );
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        assert!(got.pages == fresh.compile(&segs.concat()).unwrap().pages);
        // 类最大高度 15pt，小于插入体；前段不改变寄存器值状态。
        let inserted = format!("{material}\\insert200{{{}}}\n\n", material.repeat(4));
        segs[prefix] = inserted.clone();
        let got = inc.edit(prefix, &inserted).expect("新增 insert 的真编辑");
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let want = fresh.compile(&segs.concat()).unwrap();
        assert!(
            fresh.cache[target]
                .as_ref()
                .unwrap()
                .tail_pre
                .insert_state
                .1
                > 0,
            "目标段入口必须存在 hold-over"
        );
        assert!(
            got.pages == want.pages,
            "页数 {} vs {}；目标拒绝 {:?}；{}",
            got.pages.len(),
            want.pages.len(),
            inc.last_rejects()[target],
            page_diff_hint(&got.pages, &want.pages)
        );
        assert!(
            inc.last_rejects()[target]
                .as_ref()
                .is_some_and(|s| s.contains("材料之后变更排版参数")),
            "活类交集应拒复用：{:?}",
            inc.last_rejects()
        );
    }

    /// 两种批量回投均须在进入主列表时登记；后段改值沿既有时序闸拒复用。
    fn check_bulk_insert_classes(output: bool) {
        let material = "\\hbox{\\vrule width10pt height10pt depth0pt}";
        let prefixes = [
            format!("\\output={{\\shipout\\box255\\global\\output={{\\shipout\\box255}}\\insert200{{{material}}}}}{material}\\penalty-10000"),
            format!("\\halign{{#\\cr {material}\\cr\\noalign{{\\insert200{{{material}}}}}}}"),
        ];
        let prefix = &prefixes[usize::from(!output)];
        {
            let doc = format!("\\hsize200pt\\vsize100pt\\topskip0pt\\count200=1000 \\dimen200=1000pt\\skip200=0pt\\holdinginserts=1\n\n{prefix}\n\n{material}\\count200=2000\n\n{material}\n\n");
            let mut inc = IncrementalTypesetter::with_tfm_paginated();
            inc.compile(&doc).expect("批量贡献探针");
            assert!(
                inc.builder_mut()
                    .page_state
                    .used_insert_classes
                    .contains(&200),
                "批量入口未登记：{prefix}"
            );
            let segs = inc.segments().to_vec();
            let target = segs
                .iter()
                .position(|s| s.contains("count200=2000"))
                .unwrap();
            let last = segs.len() - 1;
            inc.edit(last, &segs[last]).unwrap();
            assert!(
                inc.last_rejects()[target]
                    .as_ref()
                    .is_some_and(|s| s.contains("材料之后变更排版参数")),
                "{:?}",
                inc.last_rejects()
            );
        }
    }

    #[test]
    fn output_bulk_insert_class_registered() {
        check_bulk_insert_classes(true);
    }

    #[test]
    fn align_bulk_insert_class_registered() {
        check_bulk_insert_classes(false);
    }

    // 第二十三刀：编辑段在 boundary 0 的重放窗口内，input 段必须真正接受复用判定。
    fn input_fingerprint_case(alias: bool, change_file: bool, write_edit: bool) {
        let mut doc = format!(
            "\\hsize300pt\\vsize320pt\\parindent0pt\n{}",
            font_preamble()
        );
        assert!(doc.contains("cmr10"), "必须使用真实字体度量");
        if alias {
            doc.push_str("\\let\\inp=\\input\n");
        }
        doc.push('\n');
        doc.push_str(&format!("Before {}\n\n", words_paragraph(0)));
        if write_edit {
            doc.push_str("\\openout0=gwritten.tex\n\n\\immediate\\write0{Old Written text.}\n\n\\closeout0\n\n");
        }
        let input = if alias {
            "\\inp{gpart}"
        } else if write_edit {
            "\\input{gwritten.tex}"
        } else {
            "\\input{gpart}"
        };
        doc.push_str(&format!("{input}\n\n"));
        doc.push_str(&format!("After {}\n\n", words_paragraph(1)));
        if !write_edit {
            doc.push_str("Mark value: \\gmark\\par\n\n");
        }
        for i in 2..12 {
            doc.push_str(&format!("Tail {}\n\n", words_paragraph(i)));
        }
        let old_file = "\\def\\gmark{MARK-G} Original included words.\\par\n";
        let new_file = "\\def\\gmark{MARK-NEW} Changed included words with extra material.\\par\n";
        let (vfs, obs) = ObsVfs::pair();
        obs.put("gpart.tex", old_file.as_bytes());
        let mut it = IncrementalTypesetter::with_tfm_paginated();
        it.set_vfs(Box::new(vfs));
        let initial = it.compile(&doc).unwrap();
        assert!(!initial.pages.is_empty());
        let segs = it.segments().to_vec();
        let input_idx = segs.iter().position(|s| s.contains(input)).unwrap();
        let k = segs
            .iter()
            .position(|s| {
                s.contains(if write_edit {
                    "\\immediate\\write"
                } else {
                    "After "
                })
            })
            .unwrap();
        assert!((1..8).contains(&k));
        assert!(input_idx < 8);
        if !write_edit {
            assert!(input_idx < k);
        }
        let new_text = segs[k].replace(
            if write_edit {
                "Old Written text."
            } else {
                "After "
            },
            if write_edit {
                "New Written text with more words."
            } else {
                "Edited After "
            },
        );
        let expected_doc = replace_segment(&doc, &segs, k, &new_text);
        if change_file {
            obs.put("gpart.tex", new_file.as_bytes());
        }
        let got = it.edit(k, &new_text).unwrap();
        let (fresh_vfs, fresh_obs) = ObsVfs::pair();
        fresh_obs.put(
            "gpart.tex",
            if change_file { new_file } else { old_file }.as_bytes(),
        );
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        fresh.set_vfs(Box::new(fresh_vfs));
        let want = fresh.compile(&expected_doc).unwrap();
        assert!(
            got.pages == want.pages,
            "页树不一致；stats={:?}; rejects={:?}",
            it.stats(),
            it.last_rejects()
        );
        assert_eq!(got.page_counts, want.page_counts);
        assert_eq!(got.fonts, want.fonts);
        if change_file || write_edit {
            assert!(
                it.last_rejects()[input_idx].is_some_and(|m| m.contains("读指纹")),
                "rejects={:?}",
                it.last_rejects()
            );
            assert!(it.stats().executed >= 2);
        } else {
            assert!(it.stats().reused > 0);
            assert!(
                it.last_rejects()[input_idx].is_none(),
                "rejects={:?}",
                it.last_rejects()
            );
        }
        println!(
            "input_idx={input_idx} edit_idx={k} stats={:?} input_reject={:?}",
            it.stats(),
            it.last_rejects()[input_idx]
        );
    }

    #[test]
    fn input_segment_reused_when_file_unchanged() {
        input_fingerprint_case(false, false, false);
    }
    #[test]
    fn input_file_change_invalidates_cached_segment() {
        input_fingerprint_case(false, true, false);
    }
    #[test]
    fn let_aliased_input_uses_read_fingerprint() {
        input_fingerprint_case(true, true, false);
    }
    #[test]
    fn write_then_input_rereads_after_write_edit() {
        input_fingerprint_case(false, false, true);
    }

    /// 文件字节不变也必须追踪其读取的宏和执行的写操作。
    fn input_contents_case(writes: bool) {
        let doc = format!("\\hsize300pt\\vsize320pt\n{}\\def\\topic{{OLD}}\n\n\\input{{inner}}\n\nAfter words.\n\n", font_preamble());
        let file = if writes {
            "\\openout0=innerout.txt \\immediate\\write0{written}\\closeout0 Included words.\\par"
        } else {
            "Topic: \\topic.\\par"
        };
        let (vfs, obs) = ObsVfs::pair();
        obs.put("inner.tex", file.as_bytes());
        let mut it = IncrementalTypesetter::with_tfm_paginated();
        it.set_vfs(Box::new(vfs));
        it.compile(&doc).unwrap();
        let segs = it.segments().to_vec();
        // 按内容定位段下标，不依赖 segmentize 的具体切法（导言微调不致假红）。
        let input_idx = segs
            .iter()
            .position(|s| s.contains("\\input{inner}"))
            .unwrap();
        let k = segs
            .iter()
            .position(|s| {
                if writes {
                    s.contains("After words.")
                } else {
                    s.contains("\\def\\topic{OLD}")
                }
            })
            .unwrap();
        let new_text = if writes {
            segs[k].replace("After", "Edited")
        } else {
            segs[k].replace("OLD", "NEW")
        };
        let expected = replace_segment(&doc, &segs, k, &new_text);
        let got = it.edit(k, &new_text).unwrap();
        let (fv, fo) = ObsVfs::pair();
        fo.put("inner.tex", file.as_bytes());
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        fresh.set_vfs(Box::new(fv));
        let want = fresh.compile(&expected).unwrap();
        assert!(
            got.pages == want.pages,
            "文件内宏依赖遗漏；rejects={:?}",
            it.last_rejects()
        );
        assert_eq!(got.page_counts, want.page_counts);
        assert_eq!(got.fonts, want.fonts);
        if writes {
            assert_eq!(
                obs.text("innerout.txt"),
                fo.text("innerout.txt"),
                "文件内写操作未重放"
            );
            assert!(
                it.last_rejects()[input_idx].is_some_and(|m| m.contains("外部 I/O")),
                "rejects={:?}",
                it.last_rejects()
            );
        } else {
            // 文件字节不变，失效只能来自文件内容读取的宏槽（`\topic`）变化。
            assert!(
                it.last_rejects()[input_idx]
                    .is_some_and(|m| m.contains("读依赖闭包触及变化槽")),
                "rejects={:?}",
                it.last_rejects()
            );
        }
    }
    #[test]
    fn input_contents_macro_dependency_invalidates() {
        input_contents_case(false);
    }
    #[test]
    fn input_contents_write_is_not_reused() {
        input_contents_case(true);
    }


    /// 第二十四刀守恒锁：录制期 `DepFlags` 必须与「按活 eqtb 现算闭包」的六类
    /// 答案一致（安全侧是 Superset，中性段因段前/段后语义同一而**精确相等**）。
    /// 覆盖六类来源：普通正文（空闭包）/ 宏体间接 / `\let` 原语别名 / 装配读 /
    /// 尾部读 / marks 读 / marks 写 / 外部 I/O（`\input` 与保守 `\write`）。
    ///
    /// 前提：本测试文档的 `\def`/`\let` 全在首段（非中性，不参与比较），正文段
    /// 无宏定义，故断言时的活 eqtb 与各中性段录制态语义一致——将来若往正文段
    /// 加 `\def`/`\let`，需改为按段录制态取闭包，否则会假红。
    fn assert_flags_match_dynamic(ts: &IncrementalTypesetter, phase: &str) -> DepFlags {
        let mut seen = DepFlags::default();
        for (j, c) in ts.cache.iter().enumerate() {
            let Some(c) = c else { continue };
            match c.deps_flags {
                None => assert!(
                    !c.state_neutral,
                    "{phase}: 段 {j} 状态中性却无 deps_flags 缓存"
                ),
                Some(f) => {
                    assert!(
                        c.state_neutral,
                        "{phase}: 段 {j} 非状态中性却缓存了 deps_flags"
                    );
                    let closure = ts.dep_closure(&c.deps);
                    let dynf = DepFlags::from_closure(&closure, &ts.expander);
                    assert_eq!(
                        f, dynf,
                        "{phase}: 段 {j} DepFlags 与活 eqtb 动态闭包不一致；deps read_cs={:?}",
                        c.deps.read_cs
                    );
                    seen.assembly_conservative |= f.assembly_conservative;
                    seen.assembly_tail |= f.assembly_tail;
                    seen.assembly_marks |= f.assembly_marks;
                    seen.marks_writer |= f.marks_writer;
                    seen.external_io_conservative |= f.external_io_conservative;
                    seen.external_input |= f.external_input;
                }
            }
        }
        seen
    }

    #[test]
    fn deps_flags_match_dynamic_closure_every_category() {
        ensure_tfm_dir();
        let mut doc = format!(
            "\\hsize300pt\\vsize320pt\\parindent0pt\n{}",
            font_preamble()
        );
        assert!(doc.contains("cmr10"), "必须使用真实字体度量");
        doc.push_str("\\def\\pgread{\\the\\pagetotal}\n");
        doc.push_str("\\let\\pgwant=\\pagetotal\n");
        doc.push_str("\\def\\mkwrite{\\mark{IND}}\n");
        doc.push_str("\\def\\writeprobe{\\immediate\\write16{probe}}\n");
        doc.push_str("Plain body without any control sequence.\n\n");
        doc.push_str("Indirect read: \\pgread.\n\n");
        doc.push_str("Alias read: \\the\\pgwant.\n\n");
        doc.push_str("Tail read: \\the\\lastskip.\n\n");
        doc.push_str("Marks read: \\firstmark.\n\n");
        doc.push_str("Marks write: \\mark{A}.\n\n");
        doc.push_str("Indirect marks: \\mkwrite.\n\n");
        doc.push_str("\\input{gpart}\n\n");
        doc.push_str("Write probe: \\writeprobe.\n\n");
        doc.push_str("Editable body text for replay.\n\n");
        doc.push_str("Tail prose one.\n\n");
        doc.push_str("Tail prose two.\n\n");

        let (vfs, obs) = ObsVfs::pair();
        obs.put("gpart.tex", b"Included words.\n");
        let mut it = IncrementalTypesetter::with_tfm_paginated();
        it.set_vfs(Box::new(vfs));
        it.compile(&doc).expect("初始编译");
        let seen = assert_flags_match_dynamic(&it, "compile");
        assert!(
            seen.assembly_conservative
                && seen.assembly_tail
                && seen.assembly_marks
                && seen.marks_writer
                && seen.external_io_conservative
                && seen.external_input,
            "文档未覆盖六类闭包至少各一份：{seen:?}"
        );

        // 中性正文编辑触发重放（复用 + 执行段重录 flags），断言两类段都守恒。
        let segs = it.segments().to_vec();
        let k = segs
            .iter()
            .position(|s| s.contains("Editable body"))
            .expect("定位可编辑段");
        let new_text = segs[k].replace("Editable body", "Edited body");
        let expected_doc = replace_segment(&doc, &segs, k, &new_text);
        let got = it.edit(k, &new_text).expect("增量编辑");
        assert!(it.stats().reused > 0, "编辑后应走复用路径：{:?}", it.stats());
        assert_flags_match_dynamic(&it, "edit");

        let (fv, fo) = ObsVfs::pair();
        fo.put("gpart.tex", b"Included words.\n");
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        fresh.set_vfs(Box::new(fv));
        let want = fresh.compile(&expected_doc).expect("全量对照");
        assert_eq!(got.pages, want.pages, "增量与全量页树不一致");
        assert_eq!(got.page_counts, want.page_counts);
        assert_eq!(got.fonts, want.fonts);
    }


    const REGISTER_READ_REJECT: &str = "读依赖闭包触及变化寄存器（该段引用的寄存器被改动）";
    const PARAM_TOUCH_REJECT: &str = "读/写闭包触及变化参数（该段引用或写入被改参数）";
    const PARAM_GLOBAL_REJECT: &str = "参数变化（未归因参数，全局失效）";

    /// 寄存器编辑只重算写段与相关读段；30 个中性段必须复用。
    #[test]
    fn register_edit_reuses_neutral_body() {
        check_register_edit("", "\\count10=3", "\\count10=4", "\\the\\count10");
    }

    /// 第二十五刀归因锁：五类寄存器槽任一被编辑都只重算写段 + 相关读段。
    #[test]
    fn register_edit_reuses_neutral_body_all_kinds() {
        for (old, new, read) in [
            ("\\dimen10=3pt", "\\dimen10=4pt", "\\the\\dimen10"),
            ("\\skip10=3pt", "\\skip10=4pt", "\\the\\skip10"),
            ("\\muskip10=3mu", "\\muskip10=4mu", "\\the\\muskip10"),
            ("\\toks10={ab}", "\\toks10={cd}", "\\the\\toks10"),
        ] {
            check_register_edit("", old, new, read);
        }
    }

    /// 第二十五刀归因锁：间接读路径（宏体、`\countdef` 绑定 cs、`\let` 别名）
    /// 必须同样命中寄存器读依赖闭包并重算。
    #[test]
    fn register_read_via_macro_binding_and_alias_reruns() {
        check_register_edit(
            "\\def\\rd{\\the\\count10}\n",
            "\\count10=3",
            "\\count10=4",
            "\\rd",
        );
        check_register_edit(
            "\\countdef\\myc=10\n",
            "\\count10=3",
            "\\count10=4",
            "\\the\\myc",
        );
        check_register_edit(
            "\\countdef\\myc=10\\let\\alias=\\myc\n",
            "\\count10=3",
            "\\count10=4",
            "\\the\\alias",
        );
    }

    /// 第二十五刀归因锁（真 latex.fmt 基线）：`\count10` 是导入的非零分配器值
    /// （285），dirty 影子表初始无该键。把中性段改成写 `\count10=0` 后活 dirty
    /// 出现键零值而参照缺键——单侧缺键必须算变化（缺键 ≠ 零），随后读段必须
    /// 重算并输出新值，不能复用旧缓存。
    #[test]
    fn latex_fmt_register_write_zero_against_imported_baseline_is_change() {
        let Some((root, state)) = latex_assets() else {
            return;
        };
        let mut src = String::from(
            "\\documentclass{article}\n\\begin{document}\nInitial: \\the\\count10.\n\n",
        );
        src.push_str("\\relax\n\n");
        for i in 0..12 {
            src.push_str(&format!(
                "Paragraph {i} carries enough ordinary body text to exercise layout.\n\n"
            ));
        }
        src.push_str("Tail: \\the\\count10.\n\n\\end{document}\n");
        let mut inc = latex_inc(&root, state.clone());
        let base = inc.compile(&src).expect("LaTeX 基线编译");
        let segs = inc.segments().to_vec();
        let k = segs
            .iter()
            .position(|s| s.contains("\\relax"))
            .expect("可编辑中性段");
        let tail = segs
            .iter()
            .position(|s| s.contains("Tail:"))
            .expect("读寄存器段");
        assert!(k < tail);
        let new_text = segs[k].replace("\\relax", "\\count10=0");
        let edited = replace_segment(&src, &segs, k, &new_text);
        let got = inc.edit(k, &new_text).expect("LaTeX 增量编辑");
        println!(
            "latex fmt write-zero: segments={} reused={} executed={}",
            segs.len(),
            inc.stats().reused,
            inc.stats().executed
        );
        assert_eq!(
            inc.last_rejects()[tail],
            Some(REGISTER_READ_REJECT),
            "{:?}",
            inc.last_rejects()
        );
        for j in 2..tail {
            assert_eq!(
                inc.last_rejects()[j],
                None,
                "中性正文段 {j} 应复用：{:?}",
                inc.last_rejects()
            );
        }
        assert!(inc.stats().reused >= 10, "{:?}", inc.stats());
        let mut fresh = latex_inc(&root, state);
        let want = fresh.compile(&edited).expect("参考全量编译");
        assert_ne!(
            base.pages, want.pages,
            "探针对 \\count10 值须敏感（否则锁无区分度）"
        );
        assert_eq!(got.pages, want.pages);
        assert_eq!(got.page_counts, want.page_counts);
        assert_eq!(got.fonts, want.fonts);
    }

    fn check_register_edit(preamble: &str, old: &str, new: &str, read: &str) {
        ensure_tfm_dir();
        let mut doc = format!("\\hsize300pt\\vsize320pt\\parindent0pt\n{}{}Initial read: {}.\n\n{}\n\n", font_preamble(), preamble, read, old);
        for i in 0..30 {
            doc.push_str(&format!("Plain body paragraph {i} with enough words to wrap a line in the measure.\n\n"));
        }
        doc.push_str(&format!("Tail reads register: {read} done.\n\n"));
        let (mut it, _) = pipeline_compile(&doc);
        let segs = it.segments().to_vec();
        let k = segs.iter().position(|s| s.contains(old)).expect("write segment");
        let tail = segs.iter().position(|s| s.contains("Tail reads")).unwrap();
        let new_text = segs[k].replace(old, new);
        let got = it.edit(k, &new_text).expect("register edit");
        println!("register attribution {old}: segments={} reused={} executed={}", segs.len(), it.stats().reused, it.stats().executed);
        assert_eq!(it.stats().executed, 2, "{:?}", it.last_rejects());
        assert_eq!(it.stats().reused, 31);
        for j in k+1..tail {
            assert_eq!(it.last_rejects()[j], None, "neutral segment {j}");
        }
        assert_eq!(it.last_rejects()[tail], Some(REGISTER_READ_REJECT));
        let edited = replace_segment(&doc, &segs, k, &new_text);
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let want = fresh.compile(&edited).unwrap();
        assert_eq!(got.pages, want.pages);
        assert_eq!(got.page_counts, want.page_counts);
        assert_eq!(got.fonts, want.fonts);
    }

    /// 第二十五刀归因锁：编辑后段内**重写同一寄存器**的段必须重新执行——
    /// 跳过会让应被重写的值停留在编辑值（`\count10=3` 原值在 4 之后必须把
    /// 状态压回 3，尾部读段才与全量一致）。
    #[test]
    fn register_edit_reruns_later_segment_that_rewrites_register() {
        ensure_tfm_dir();
        let mut doc = format!(
            "\\hsize300pt\\vsize320pt\\parindent0pt\n{}Initial read: \\the\\count10.\n\n\\count10=3\n\n\\count10=3\n\n",
            font_preamble()
        );
        for i in 0..30 {
            doc.push_str(&format!(
                "Plain body paragraph {i} with enough words to wrap a line in the measure.\n\n"
            ));
        }
        doc.push_str("Tail reads register: \\the\\count10 done.\n\n");
        let (mut it, _) = pipeline_compile(&doc);
        let segs = it.segments().to_vec();
        let k = segs
            .iter()
            .position(|s| s.contains("\\count10=3"))
            .expect("write segment");
        let reset = k + 1;
        assert!(segs[reset].contains("\\count10=3"), "{:?}", segs[reset]);
        let tail = segs
            .iter()
            .position(|s| s.contains("Tail reads"))
            .expect("tail read segment");
        let new_text = segs[k].replace("\\count10=3", "\\count10=4");
        let got = it.edit(k, &new_text).expect("register edit");
        assert_eq!(
            it.last_rejects()[reset],
            Some(REGISTER_READ_REJECT),
            "{:?}",
            it.last_rejects()
        );
        // 重置段执行后把 `\count10` 压回原值 3：活状态重新等于旧链段前快照，
        // 尾部读段回到同步态复用缓存。
        assert_eq!(it.last_rejects()[tail], None, "{:?}", it.last_rejects());
        for j in reset + 1..tail {
            assert_eq!(it.last_rejects()[j], None, "neutral segment {j}");
        }
        assert_eq!(it.stats().executed, 2, "{:?}", it.last_rejects());
        let edited = replace_segment(&doc, &segs, k, &new_text);
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let want = fresh.compile(&edited).unwrap();
        assert_eq!(got.pages, want.pages);
        assert_eq!(got.page_counts, want.page_counts);
        assert_eq!(got.fonts, want.fonts);
    }

    /// 第二十五刀归因锁：无关类寄存器编辑后可复用中性段，且活 insert 镜像
    /// 保留编辑值（不被录制快照回写）；已用类的段必须拒绝复用并重算。
    #[test]
    fn register_edit_preserves_live_insert_mirror_for_used_classes() {
        ensure_tfm_dir();
        let material = "\\hbox{\\vrule width10pt height10pt depth0pt}\\insert200{\\hbox{\\vrule width10pt height10pt depth0pt}}";
        let mut doc = format!(
            "\\hsize200pt\\vsize100pt\\parindent0pt\\topskip0pt\n{}\\count200=1000 \\dimen200=0pt \\skip200=0pt\n\n\\count10=3\n\n",
            font_preamble()
        );
        for i in 0..12 {
            doc.push_str(&format!(
                "Neutral body paragraph {i} with ordinary words to fill lines.\n\n"
            ));
        }
        doc.push_str(&format!("{}\n\n{}\n\n", material.repeat(8), material.repeat(8)));
        let (mut it, base) = pipeline_compile(&doc);
        let segs = it.segments().to_vec();
        let k = segs
            .iter()
            .position(|s| s.contains("\\count10=3"))
            .expect("write segment");
        let insert_seg = segs
            .iter()
            .position(|s| s.contains("\\insert200"))
            .expect("insert segment");
        let new_text = segs[k].replace("\\count10=3", "\\count10=4 \\count200=2000");
        let got = it.edit(k, &new_text).expect("register edit");
        let rejects = it.last_rejects().to_vec();
        for (j, reason) in rejects
            .iter()
            .enumerate()
            .take(insert_seg)
            .skip(k + 1)
        {
            assert_eq!(reason, &None, "neutral segment {j} 应复用");
        }
        assert_eq!(
            rejects[insert_seg],
            Some("排版上下文偏离录制时段前状态（字体/参数/marks/盒子/页号链/断字表）"),
            "已用类 200 的段必须拒绝复用：{rejects:?}"
        );
        assert!(it.stats().reused >= 10, "{:?}", it.stats());
        let edited = replace_segment(&doc, &segs, k, &new_text);
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let want = fresh.compile(&edited).unwrap();
        assert_ne!(
            base.0, want.pages,
            "探针对 count200 值须敏感（否则锁无区分度）"
        );
        assert_eq!(got.pages, want.pages);
        assert_eq!(got.page_counts, want.page_counts);
        assert_eq!(got.fonts, want.fonts);
    }

    // 第二十九刀：仪器仅在本作用域启用，panic 时也关闭，避免污染同线程后续测试。
    struct RefreshProbeGuard;
    impl RefreshProbeGuard {
        fn start() -> Self {
            super::BOUNDARY_REFRESH_PROBE.with(|p| {
                *p.borrow_mut() = Some(super::BoundaryRefreshProbe::default());
            });
            Self
        }
        fn take(&self) -> super::BoundaryRefreshProbe {
            super::BOUNDARY_REFRESH_PROBE.with(|p| {
                std::mem::take(p.borrow_mut().as_mut().unwrap())
            })
        }
    }
    impl Drop for RefreshProbeGuard {
        fn drop(&mut self) {
            super::BOUNDARY_REFRESH_PROBE.with(|p| *p.borrow_mut() = None);
        }
    }

    fn refresh_edit_check(it: &mut IncrementalTypesetter, at: usize, text: &str) {
        let got = it.edit(at, text).unwrap();
        let source = it.segments().concat();
        let saved = super::BOUNDARY_REFRESH_PROBE.with(|p| p.borrow_mut().take());
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let want = fresh.compile(&source).unwrap();
        super::BOUNDARY_REFRESH_PROBE.with(|p| *p.borrow_mut() = saved);
        assert_eq!(got.pages, want.pages);
        assert_eq!(got.fonts, want.fonts);
        assert_eq!(got.page_counts, want.page_counts);
    }

    /// 改宏体段：未引用被改宏的段走 DepsCleared（状态偏差 + 依赖判定）——
    /// 这些段必须走「原地刷新」而非整份捕获（`keep_live_snapshot` 行）；输出逐位
    /// 对拍全量。去修复（DepsCleared 回落 `capture_boundary`）本锁必红。
    #[test]
    fn blade29_deps_refresh_replaces_capture() {
        let doc = build_macro_doc(24);
        let (mut it, _) = pipeline_compile(&doc);
        let pre = it.segments()[0].clone();
        let new_preamble = pre.replace(GREET_VARIANTS[0], GREET_VARIANTS[1]);
        assert_ne!(new_preamble, pre, "导言应含 \\greet 宏体待改");
        let probe = RefreshProbeGuard::start();
        refresh_edit_check(&mut it, 0, &new_preamble);
        let counts = probe.take();
        println!(
            "blade29 macro: captures={} refreshes={} executed={} reused={}",
            counts.captures,
            counts.refreshes.len(),
            it.stats().executed,
            it.stats().reused
        );
        assert!(it.stats().reused > 0, "宏体编辑应保留未引用段复用");
        assert!(
            counts.refreshes.iter().any(|r| r.1),
            "DepsCleared 必须走原地刷新：{counts:?}"
        );
        assert!(counts.captures <= it.stats().executed + 2, "{counts:?}");
        assert_eq!(counts.refreshes.len(), it.stats().reused);
    }

    /// Synced 复用边界刷新：marks 两种分支（活 marks 回写 vs 缓存 marks 保留）、
    /// 稀疏/密度/末边界回滚点重建，以及刷新后再次编辑从重建回滚点重放。
    ///
    /// 注：显式 `\mark`/`\marks` 写入段被 `ship_writes` 闸拒绝复用
    /// （`marks_writer`），故「缓存 marks」分支改用页重置段（`page_resets > 0`
    /// → `restore_cached_marks == true`）自然覆盖——事件里 `marks.is_some()==false`
    /// 即该分支。
    #[test]
    fn blade29_refresh_marks_branches_and_rollback() {
        let mut doc = format!("{}\\hsize300pt\\vsize320pt Initial.\n\n", font_preamble());
        for i in 0..32 {
            doc.push_str(&format!("{}\n\n", body(i, false)));
        }
        let (mut it, _) = pipeline_compile(&doc);
        let probe = RefreshProbeGuard::start();
        // 同文编辑强制走同步态复用。
        let text = it.segments()[18].clone();
        refresh_edit_check(&mut it, 18, &text);
        let first = probe.take();
        assert!(first.refreshes.iter().all(|r| !r.1), "本场景应为 Synced：{first:?}");
        assert!(
            first.refreshes.iter().any(|r| r.2),
            "活 marks 回写分支未覆盖：{first:?}"
        );
        assert!(
            first.refreshes.iter().any(|r| !r.2),
            "缓存 marks 保留分支未覆盖：{first:?}"
        );
        assert!(first.refreshes.iter().any(|r| !r.3), "稀疏边界：{first:?}");
        assert!(first.refreshes.iter().any(|r| r.0 == 24 && r.3), "密度边界：{first:?}");
        assert!(
            first.refreshes.iter().any(|r| r.0 == it.segments().len() && r.3),
            "末边界：{first:?}"
        );
        // 先从刷新后的 24 回滚点重放，再更靠前编辑（回滚点 16 附近重建后重放）。
        for at in [26, 17] {
            refresh_edit_check(&mut it, at, &format!("{}\n", body(at, true)));
        }
        let later = probe.take();
        assert!(later.refreshes.iter().all(|r| !r.1), "{later:?}");
        println!("blade29 marks: first={first:?}; later={later:?}");
    }

    /// DepsCleared 刷新保留活 `params`/`insert_regs`（白名单参数编辑场景）：
    /// 钩子逐字段确认刷新后的 `doc.side` 等于完整捕获，且第二轮编辑从刷新回滚点
    /// 读到的参数正确（`\string\relax` 输出随 escapechar 变化）。
    #[test]
    fn blade29_refresh_keeps_live_params() {
        let mut doc = format!(
            "{}\\hsize300pt\\vsize320pt Initial.\n\n\\escapechar=92\n\n",
            font_preamble()
        );
        for i in 0..30 {
            doc.push_str(&format!(
                "Plain body paragraph {i} with enough words to wrap a line in the measure.\n\n"
            ));
        }
        doc.push_str("Tail: \\string\\relax done.\n\n");
        let (mut it, _) = pipeline_compile(&doc);
        assert_eq!(it.segments().len(), 33);
        let probe = RefreshProbeGuard::start();
        refresh_edit_check(&mut it, 1, "\\escapechar=33\n");
        let first = probe.take();
        assert!(
            first.refreshes.iter().any(|r| r.1 && r.0 == 24 && r.3),
            "DepsCleared 密度边界刷新：{first:?}"
        );
        // 边界 32 是 4×8 密度边界；末段（33）读 escapechar 不满足复用条件，
        // 末边界由执行段完整捕获建立。
        assert!(
            first.refreshes.iter().any(|r| r.1 && r.0 == 32 && r.3),
            "DepsCleared 密度边界（32=4×8）刷新：{first:?}"
        );
        refresh_edit_check(&mut it, 26, "Later: \\string\\relax changed.\n");
        println!("blade29 params: first={first:?}; later={:?}", probe.take());
    }

    // ---------- 第二十七刀：参数槽级归因（白名单首片：escapechar / pdfrandomseed）----------

    /// 编辑白名单参数后，30 个中性段仍复用（executed=2 / reused=31），只有
    /// 触及该参数的尾段重算。`tail_text` 是尾段源（`\string\relax` 即「不含参数
    /// 名但隐式读参数」的形态；名字集合命中在 `\string`，不在 `escapechar`）。
    fn check_attributed_param_edit(old: &str, new: &str, tail_text: &str) {
        ensure_tfm_dir();
        let mut doc = format!(
            "\\hsize300pt\\vsize320pt\\parindent0pt\n{}Initial read: done.\n\n{old}\n\n",
            font_preamble()
        );
        for i in 0..30 {
            doc.push_str(&format!("Plain body paragraph {i} with enough words to wrap a line in the measure.\n\n"));
        }
        doc.push_str(&format!("Tail: {tail_text} done.\n\n"));
        let (mut it, base) = pipeline_compile(&doc);
        let segs = it.segments().to_vec();
        assert_eq!(segs.len(), 33, "expected 33 segments, got {}", segs.len());
        let k = segs
            .iter()
            .position(|s| s.contains(old))
            .expect("write segment");
        assert_eq!(k, 1, "write segment must be index 1");
        let tail = segs
            .iter()
            .position(|s| s.contains("Tail:"))
            .expect("tail segment");
        assert_eq!(tail, 32);
        let new_text = segs[k].replace(old, new);
        let got = it.edit(k, &new_text).expect("param edit");
        println!(
            "param attribution {old}: segments={} reused={} executed={}",
            segs.len(),
            it.stats().reused,
            it.stats().executed
        );
        assert_eq!(it.stats().executed, 2, "{:?}", it.last_rejects());
        assert_eq!(it.stats().reused, 31);
        for j in k + 1..tail {
            assert_eq!(
                it.last_rejects()[j],
                None,
                "neutral segment {j}: {:?}",
                it.last_rejects()
            );
        }
        assert_eq!(
            it.last_rejects()[tail],
            Some(PARAM_TOUCH_REJECT),
            "{:?}",
            it.last_rejects()
        );
        let edited = replace_segment(&doc, &segs, k, &new_text);
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let want = fresh.compile(&edited).unwrap();
        assert_ne!(
            base.0, want.pages,
            "probe must be output-sensitive to the edited param (otherwise lock is vacuous)"
        );
        assert_eq!(got.pages, want.pages);
        assert_eq!(got.page_counts, want.page_counts);
        assert_eq!(got.fonts, want.fonts);
    }

    /// 核心收益锁：`\escapechar` 编辑只重算写段 + `\string` 读段，30 个中性段复用。
    #[test]
    fn escapechar_edit_reuses_neutral_body() {
        check_attributed_param_edit(
            "\\escapechar=92",
            "\\escapechar=33",
            "\\string\\relax",
        );
    }

    /// misc 64 收益锁：`\pdfrandomseed` 编辑只重算写段 + `\the\pdfrandomseed` 读段。
    #[test]
    fn pdfrandomseed_edit_reuses_neutral_body() {
        check_attributed_param_edit(
            "\\pdfsetrandomseed=123",
            "\\pdfsetrandomseed=456",
            "\\the\\pdfrandomseed",
        );
    }

    /// misc 64 读+写锁：`\pdfuniformdeviate` 推进种子（既读又写），含它的段必须重算。
    #[test]
    fn pdfuniformdeviate_segment_reruns_on_seed_edit() {
        check_attributed_param_edit(
            "\\pdfsetrandomseed=123",
            "\\pdfsetrandomseed=456",
            "\\pdfuniformdeviate1000 \\the\\pdfrandomseed",
        );
    }

    /// 否定锁：白名单外参数（\parindent，具名字段）编辑 → param_global 全局
    /// 失效，编辑段之后全部重算（executed=32），拒绝原因是全局参数原因。
    #[test]
    fn non_whitelisted_param_edit_global_invalidates_layout() {
        ensure_tfm_dir();
        let old = "\\parindent=10pt";
        let new = "\\parindent=20pt";
        let mut doc = format!(
            "\\hsize300pt\\vsize320pt\\parindent0pt\n{}Initial.\n\n{old}\n\n",
            font_preamble()
        );
        for i in 0..30 {
            doc.push_str(&body(i, false));
            doc.push_str("\n\n");
        }
        doc.push_str("Tail: plain text done.\n\n");
        let (mut it, _) = pipeline_compile(&doc);
        let segs = it.segments().to_vec();
        assert_eq!(segs.len(), 33);
        let k = segs
            .iter()
            .position(|s| s.contains(old))
            .expect("write segment");
        assert_eq!(k, 1);
        let new_text = segs[k].replace(old, new);
        let got = it.edit(k, &new_text).expect("param edit");
        println!(
            "param global {old}: segments={} reused={} executed={}",
            segs.len(),
            it.stats().reused,
            it.stats().executed
        );
        assert_eq!(it.stats().executed, 32, "{:?}", it.last_rejects());
        assert_eq!(it.last_rejects()[k + 1], Some(PARAM_GLOBAL_REJECT));
        assert_eq!(it.last_rejects()[32], Some(PARAM_GLOBAL_REJECT));
        let edited = replace_segment(&doc, &segs, k, &new_text);
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let want = fresh.compile(&edited).unwrap();
        assert_eq!(got.pages, want.pages);
        assert_eq!(got.page_counts, want.page_counts);
        assert_eq!(got.fonts, want.fonts);
    }

    /// review P1 锁（layout 侧）：`\special` 载荷经 `expand_to_string` 隐式读
    /// escapechar（节点 `Whatsit{text}`）——改 escapechar 后该段必须重算，载荷
    /// 与全量逐位相等（题目见 `params.escapechar` 白名单登记）。
    #[test]
    fn escapechar_edit_reruns_special_payload_node() {
        ensure_tfm_dir();
        let old = "\\escapechar=92";
        let new = "\\escapechar=33";
        let mut doc = format!(
            "\\hsize300pt\\vsize320pt\\parindent0pt\n{}Initial.\n\n{old}\n\n",
            font_preamble()
        );
        for i in 0..30 {
            doc.push_str(&format!(
                "Plain body paragraph {i} with enough words to wrap a line in the measure.\n\n"
            ));
        }
        doc.push_str("\\special{\\relax}\n\n");
        let (mut it, base) = pipeline_compile(&doc);
        let segs = it.segments().to_vec();
        assert_eq!(segs.len(), 33);
        let k = segs.iter().position(|s| s.contains(old)).expect("write segment");
        assert_eq!(k, 1);
        let tail = 32;
        assert!(segs[tail].contains("\\special"));
        let new_text = segs[k].replace(old, new);
        let got = it.edit(k, &new_text).expect("param edit");
        println!(
            "special payload {old}: segments={} reused={} executed={}",
            segs.len(),
            it.stats().reused,
            it.stats().executed
        );
        assert_eq!(it.stats().executed, 2, "{:?}", it.last_rejects());
        assert_eq!(it.stats().reused, 31);
        assert_eq!(it.last_rejects()[tail], Some(PARAM_TOUCH_REJECT));
        let edited = replace_segment(&doc, &segs, k, &new_text);
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let want = fresh.compile(&edited).unwrap();
        // 几何不变（special 零墨），载荷差异经 `Node::Whatsit{text}` 体现。
        assert_eq!(base.0.len(), want.pages.len());
        assert_eq!(got.pages, want.pages, "special 载荷必须随 escapechar 重排");
        assert_eq!(got.page_counts, want.page_counts);
        assert_eq!(got.fonts, want.fonts);
    }
}
