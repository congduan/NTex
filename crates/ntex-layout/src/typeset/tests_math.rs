use super::*;

    #[test]
    fn mathchoice_executes_four_lists_and_selects_current_style() {
        let inline = math_line_children(r"$a\mathchoice{D}{T}{S}{s}b$");
        assert_eq!(inline.iter().filter_map(|n| match n {
            Node::Char { charcode, .. } => Some(*charcode),
            _ => None,
        }).collect::<Vec<_>>(), vec![b'a' as u32, b'T' as u32, b'b' as u32]);

        let scripted = math_line_children(r"$x^{\mathchoice{D}{T}{S}{s}}$");
        fn chars(nodes: &[Node], out: &mut Vec<u32>) {
            for node in nodes {
                match node {
                    Node::Char { charcode, .. } => out.push(*charcode),
                    Node::Box(b) => chars(&b.children, out),
                    _ => {}
                }
            }
        }
        let mut actual = Vec::new();
        chars(&scripted, &mut actual);
        assert_eq!(actual, vec![b'x' as u32, b'S' as u32]);

        let direct_script = math_line_children(r"$\mathchoice{D}{T}{S}{s}^2$");
        actual.clear();
        chars(&direct_script, &mut actual);
        assert_eq!(actual, vec![b'T' as u32, b'2' as u32]);

        let nested = math_line_children(r"$\mathchoice{D}{\mathchoice{a}{T}{c}{d}}{S}{s}$");
        let mut actual = Vec::new();
        chars(&nested, &mut actual);
        assert_eq!(actual, vec![b'T' as u32]);

        let effects = math_line_children(r"$\mathchoice{\global\def\chosen{Q}}{}{}{}\chosen$");
        let mut actual = Vec::new();
        chars(&effects, &mut actual);
        assert_eq!(actual, vec![b'Q' as u32]);

        let spaced = math_line_all_children(r"$a\mathchoice{\mathbin+}{\mathbin+}{\mathbin+}{\mathbin+}b$");
        assert_eq!(spaced.len(), 5, "selected Bin branch supplies both math skips: {spaced:?}");
    }

    #[test]
    fn bare_delimiter_builds_math_open_and_close_chars() {
        let nodes = math_line_children(r#"$\delimiter"426830A x\delimiter"526930B$"#);
        let chars: Vec<u32> = nodes.iter().filter_map(|n| match n {
            Node::Char { charcode, .. } => Some(*charcode),
            _ => None,
        }).collect();
        assert_eq!(chars, vec![0x68, b'x' as u32, 0x69]);
    }

    #[test]
    fn math_italic_correction_kern_after_ord_char() {
        if cmmi10_metrics().is_none() {
            eprintln!("未找到 cmmi10.tfm，跳过");
            return;
        }
        // 官方对照（tex \tracingoutput showbox）：`...\tenmi E \kern0.57637`
        // （0.57637pt = 37773sp = char_italic(cmmi10, E)，fix_word 截断取整）
        let children = math_tfm_children(r#"\font\tenmi=cmmi10\textfont1=\tenmi\mathcode`\E="0145 $E$"#);
        assert_eq!(children.len(), 2, "E 后应跟斜体修正 kern：{children:?}");
        assert_eq!(as_char(&children[0]), b'E' as u32);
        assert_eq!(children[1], Node::Kern { width: 37_773 });
        // italic=0 的字符不追加（官方 `mc^2`：c 后无 kern，right294003 全为 sup 盒宽）
        let plain = math_tfm_children(r#"\font\tenmi=cmmi10\textfont1=\tenmi\mathcode`\m="016D $m$"#);
        assert_eq!(plain.len(), 1, "m（italic=0）不应有 kern：{plain:?}");
        assert_eq!(as_char(&plain[0]), b'm' as u32);
    }

    #[test]
    fn math_italic_kern_sup_only_but_not_sub_only() {
        if cmmi10_metrics().is_none() {
            eprintln!("未找到 cmmi10.tfm，跳过");
            return;
        }
        // 官方对照：`f^2` → `\tenmi f \kern1.0764 \hbox`（70543sp）；
        // `f_2` → `\tenmi f \hbox(...)`（无 kern，delta 转 make_scripts 偏移）
        let sup = math_tfm_children(r#"\font\tenmi=cmmi10\textfont1=\tenmi\mathcode`\f="0166 $f^2$"#);
        assert_eq!(as_char(&sup[0]), b'f' as u32);
        assert_eq!(sup[1], Node::Kern { width: 70_543 }, "仅上标仍追加斜体 kern");
        assert!(matches!(sup[2], Node::Box(_)));
        let sub = math_tfm_children(r#"\font\tenmi=cmmi10\textfont1=\tenmi\mathcode`\f="0166 $f_2$"#);
        assert_eq!(as_char(&sub[0]), b'f' as u32);
        assert!(matches!(sub[1], Node::Box(_)), "带下标时 delta 交脚本偏移，不落 kern：{sub:?}");
    }

    #[test]
    fn math_inline_formula_in_paragraph() {
        let children = math_line_children(r"$x$");
        assert_eq!(children.len(), 1);
        assert_eq!(as_char(&children[0]), b'x' as u32);
    }

    #[test]
    fn math_superscript_builds_script_box() {
        let children = math_line_children(r"$x^2$");
        assert_eq!(children.len(), 2, "x 后应挂上标盒");
        assert_eq!(as_char(&children[0]), b'x' as u32);
        let sup = as_box(&children[1]);
        assert_eq!(sup.kind, BoxKind::HBox);
        assert_eq!(sup.children.len(), 1);
        assert_eq!(as_char(&sup.children[0]), b'2' as u32);
        // 脚本字阶缩放：宽 7/10 × (1000+50)；高 7/10 × 6000
        assert_eq!(sup.children[0].dimensions().width, xn_over_d(1050, 7, 10));
        assert_eq!(sup.children[0].dimensions().height, 4200);
        // tex.web make_scripts：shift_up ≥ depth(sup 盒)+x_height/4。fn 指针模式
        // family-2 无字体（sup2=0、x_height=0）→ 退为 depth(sup)=1050
        assert_eq!(sup.shift, -1050);
    }

    #[test]
    fn math_sub_and_superscript_both() {
        // tex.web make_scripts：sub+sup 同挂一个 vpack 组合盒（sup 盒 + kern + sub 盒）
        let children = math_line_children(r"$x_1^2$");
        assert_eq!(children.len(), 2, "x + 组合盒");
        assert_eq!(as_char(&children[0]), b'x' as u32);
        let combo = as_box(&children[1]);
        assert_eq!(combo.kind, BoxKind::VBox);
        assert_eq!(combo.children.len(), 3, "sup 盒 + kern + sub 盒");
        assert_eq!(as_char(&as_box(&combo.children[0]).children[0]), b'2' as u32);
        assert!(matches!(combo.children[1], Node::Kern { .. }));
        assert_eq!(as_char(&as_box(&combo.children[2]).children[0]), b'1' as u32);
    }

    #[test]
    fn math_sub_then_sup_attach_to_same_base() {
        // x_1^2 与 x^2_1 等价：同一 base 双侧脚本
        let a = math_line_children(r"$x_1^2$");
        let b = math_line_children(r"$x^2_1$");
        assert_eq!(a, b);
    }

    #[test]
    fn math_group_script_field() {
        let children = math_line_children(r"$x^{ab}$");
        assert_eq!(children.len(), 2);
        let sup = as_box(&children[1]);
        assert_eq!(sup.children.len(), 2);
        assert_eq!(as_char(&sup.children[0]), b'a' as u32);
        assert_eq!(as_char(&sup.children[1]), b'b' as u32);
    }

    #[test]
    fn math_group_splices_into_list() {
        // tex.web sub_mlist 核 → hpack 成单独 hbox（GT：{ab} 组盒宽 = ab）
        let a = math_line_children(r"${ab}$");
        assert_eq!(a.len(), 1, "组收成单个 Ord 原子盒");
        let g = as_box(&a[0]);
        assert_eq!(g.kind, BoxKind::HBox);
        assert_eq!(as_char(&g.children[0]), b'a' as u32);
        assert_eq!(as_char(&g.children[1]), b'b' as u32);
        // 裸 ab 不装箱
        let b = math_line_children(r"$ab$");
        assert_eq!(b.len(), 2);
        assert_eq!(as_char(&b[0]), b'a' as u32);
        assert_eq!(as_char(&b[1]), b'b' as u32);
    }

    #[test]
    fn math_ignores_spaces() {
        let children = math_line_children(r"$a b$");
        assert_eq!(children.len(), 2, "数学模式空格应忽略");
        assert_eq!(as_char(&children[0]), b'a' as u32);
        assert_eq!(as_char(&children[1]), b'b' as u32);
    }

    #[test]
    fn math_nested_scripts_use_scriptscript_scale() {
        // x_{y^z}：z 为第三级脚本（5/10 缩放）
        let children = math_line_children(r"$x_{y^z}$");
        assert_eq!(children.len(), 2);
        let sub = as_box(&children[1]);
        assert_eq!(sub.children.len(), 2, "y + z 上标盒");
        let z = &sub.children[1];
        let zw = z.dimensions().width;
        // 嵌套上标盒同样是 script 盒：宽含 \scriptspace（tex.web make_scripts）
        assert_eq!(zw, xn_over_d(1000 + b'z' as i64, 5, 10) + 32768);
    }

    #[test]
    fn math_display_formula() {
        // $$x$$（垂直模式，无前驱）：predisplaypenalty + 上间距 + 居中公式盒 +
        // postdisplaypenalty + 下间距（tex.web finish_display 顺序：postdisplaypenalty
        // 在下间距**之前**）。
        // 空段（tex.web head=tail 臂）pre_display_size = -max_dimen，d+s > 它 →
        // 短间距（abovedisplayshortskip = 0pt plus 3pt / belowdisplayshortskip =
        // 7pt plus 3pt minus 4pt）。
        let main = typeset(r"$$x$$").unwrap();
        assert_eq!(main.len(), 5, "显示公式 = 前后 penalty + 上下间距 + 公式盒：{main:?}");
        match &main[0] {
            Node::Penalty { penalty } => assert_eq!(*penalty, 10_000, "predisplaypenalty 默认 10000"),
            other => panic!("预期 predisplaypenalty，得到 {other:?}"),
        }
        match &main[1] {
            Node::Glue { width, stretch, shrink, .. } => {
                assert_eq!(*width, 0, "abovedisplayshortskip 宽 0（短间距）");
                assert_eq!(*stretch, 3 * SP_PER_PT);
                assert_eq!(*shrink, 0);
            }
            other => panic!("预期 abovedisplayshortskip，得到 {other:?}"),
        }
        let boxed = as_box(&main[2]);
        // 公式盒 = \hbox to \hsize 居中（两侧 \hfil），中为 x。
        // 30_785_863 = 469.75499pt（tex.web 1in 常量；pdfTeX `HS=[\the\hsize]`
        // 实测同值，2026-09-14）——旧值 30_785_859 是 6.5in 换算的圆整残差。
        assert_eq!(boxed.width, 30_785_863, "公式盒宽 = \\hsize");
        assert_eq!(boxed.children.len(), 3, "hfil + x + hfil");
        assert_eq!(as_char(&boxed.children[1]), b'x' as u32);
        match &main[3] {
            Node::Penalty { penalty } => assert_eq!(*penalty, 0, "postdisplaypenalty 默认 0"),
            other => panic!("预期 postdisplaypenalty，得到 {other:?}"),
        }
        match &main[4] {
            Node::Glue { width, .. } => assert_eq!(*width, 7 * SP_PER_PT, "belowdisplayshortskip"),
            other => panic!("预期 belowdisplayshortskip，得到 {other:?}"),
        }
    }

    #[test]
    fn math_display_short_skip_after_short_line() {
        // 段中 $$：d+s = half(\displaywidth-公式宽) > pre_display_size（末行自然宽
        // + 2em）→ 短间距（abovedisplayshortskip = 0pt plus 3pt、
        // belowdisplayshortskip = 7pt plus 3pt minus 4pt）。
        // 10000sp 下 d = half(10000-1120) = 4440 > 1097 = 末行宽(a) → 短间距。
        let main = typeset(r"\hsize 10000sp a $$x$$").unwrap();
        // [行(a), penalty, 上短间距, 行间glue, 公式盒, penalty, 下短间距]
        assert_eq!(main.len(), 7, "段中短行公式：{main:?}");
        match &main[2] {
            Node::Glue { width, stretch, shrink, .. } => {
                assert_eq!(*width, 0, "abovedisplayshortskip 宽 0");
                assert_eq!(*stretch, 3 * SP_PER_PT);
                assert_eq!(*shrink, 0);
            }
            other => panic!("预期 abovedisplayshortskip，得到 {other:?}"),
        }
        match &main[6] {
            Node::Glue { width, .. } => assert_eq!(*width, 7 * SP_PER_PT, "belowdisplayshortskip"),
            other => panic!("预期 belowdisplayshortskip，得到 {other:?}"),
        }
        // tex.web append_to_vlist：公式盒落盒前按 prev_depth 插行间 glue
        // （baselineskip 12pt - depth 1500 - height 6000 = 778932）
        match &main[3] {
            Node::Glue { width, .. } => assert_eq!(*width, 12 * SP_PER_PT - 1500 - 6000, "行间 glue"),
            other => panic!("预期行间 Glue，得到 {other:?}"),
        }
    }

    #[test]
    fn math_display_long_skip_after_full_line() {
        // 段中 $$：\hsize 极窄 → d = half(500-1120) = -310 <= pre_display_size
        // （clearance 不足）→ 长间距（abovedisplayskip 12pt）。
        let main = typeset(r"\hsize 500sp a $$x$$").unwrap();
        assert_eq!(main.len(), 7, "段中满行公式：{main:?}");
        match &main[2] {
            Node::Glue { width, .. } => assert_eq!(*width, 12 * SP_PER_PT, "abovedisplayskip"),
            other => panic!("预期 abovedisplayskip，得到 {other:?}"),
        }
    }

    #[test]
    fn math_display_skips_configurable() {
        // \abovedisplayskip/\belowdisplayskip 可赋值（无 = 形式，同现有测试风格）。
        // 公式盒取超宽（\hbox to 30000sp）→ d < 0 <= pre_display_size → 长间距被选中。
        let main =
            typeset(r"\abovedisplayskip 5pt\belowdisplayskip 3pt\hsize 500sp a $$x$$").unwrap();
        match &main[2] {
            Node::Glue { width, .. } => assert_eq!(*width, 5 * SP_PER_PT),
            other => panic!("abovedisplayskip 应生效：{other:?}"),
        }
        match &main[6] {
            Node::Glue { width, .. } => assert_eq!(*width, 3 * SP_PER_PT),
            other => panic!("belowdisplayskip 应生效：{other:?}"),
        }
    }

    #[test]
    fn math_display_paragraph_continues_after_formula() {
        // 段中公式：ab $$x$$ cd → 行(ab) + 公式垂直元素 + 行(cd)，续排无 parskip/缩进
        let main = typeset(r"ab $$x$$ cd").unwrap();
        // [行(ab), penalty, 上间距, 行间glue, 公式盒, penalty, 下间距, 行间glue, 行(cd)]
        assert_eq!(main.len(), 9, "公式前后文字各成行：{main:?}");
        let l1 = as_box(&main[0]);
        assert_eq!(as_char(&l1.children[0]), b'a' as u32);
        assert!(matches!(main[1], Node::Penalty { .. }));
        assert!(matches!(main[2], Node::Glue { .. }));
        assert!(matches!(main[4], Node::Box(_)), "公式盒");
        assert!(matches!(main[5], Node::Penalty { .. }), "postdisplaypenalty 先于下间距");
        assert!(matches!(main[6], Node::Glue { .. }));
        let l3 = as_box(&main[8]);
        assert_eq!(as_char(&l3.children[0]), b'c' as u32, "公式后续文字续排");
        assert_eq!(as_char(&l3.children[1]), b'd' as u32);
    }

    #[test]
    fn explicit_par_after_display_restarts_everypar() {
        let mut ts = Typesetter::with_tfm().plain_params();
        ts.typeset(r"\everypar{\message{PAR-HIT}} a $$x$$\par b\par")
            .unwrap();
        let transcript = ts.take_transcript();
        assert_eq!(transcript.matches("PAR-HIT").count(), 2, "{transcript}");
    }

    #[test]
    fn display_math_leaves_horizontal_mode_for_continuation() {
        // TeX after_math（tex.web §1193）：显示公式结束后 \ifhmode 真、
        // \ifvmode 假（空段落续排）。这是 LaTeX trivlist/center/itemize
        // 紧跟显示公式不再误报 missing \item 的根因锁。
        let mut ts = Typesetter::with_tfm().plain_params();
        ts.typeset(
            r"$$x$$\ifhmode\message{AFTER-HMODE}\else\message{AFTER-NO-HMODE}\fi \ifvmode\message{AFTER-VMODE}\else\message{AFTER-NO-VMODE}\fi",
        )
        .unwrap();
        let transcript = ts.take_transcript();
        assert!(transcript.contains("AFTER-HMODE"), "{transcript}");
        assert!(transcript.contains("AFTER-NO-VMODE"), "{transcript}");
        assert!(!transcript.contains("AFTER-VMODE"), "{transcript}");
        assert!(!transcript.contains("AFTER-NO-HMODE"), "{transcript}");
    }

    #[test]
    fn consecutive_unbraced_math_accents_do_not_leave_pending_field() {
        let mut ts = Typesetter::with_tfm().plain_params();
        ts.typeset(r#"$\mathaccent"7058 X+\mathaccent"7058 x$"#)
            .unwrap();
        let transcript = ts.take_transcript();
        assert!(!transcript.contains("Missing { inserted"), "{transcript}");
    }

    #[test]
    fn math_accents_emit_centered_glyphs_and_nested_nuclei() {
        fn chars(nodes: &[Node], out: &mut Vec<u32>) {
            for node in nodes {
                match node {
                    Node::Char { charcode, .. } => out.push(*charcode),
                    Node::Box(b) => chars(&b.children, out),
                    _ => {}
                }
            }
        }
        let setup = r"\font\tenrm=cmr10 \font\teni=cmmi10 \skewchar\teni=127 \textfont0=\tenrm \textfont1=\teni ";
        for (formula, accent_codes) in [
            (r#"$\mathaccent"705E A$"#, vec![b'^' as u32]),
            (r#"$\mathaccent"707E u$"#, vec![b'~' as u32]),
            (r#"$\mathaccent"705E {\mathaccent"705E A}$"#, vec![b'^' as u32, b'^' as u32]),
        ] {
            let nodes = math_tfm_children(&format!("{setup}{formula}"));
            let mut glyphs = Vec::new();
            chars(&nodes, &mut glyphs);
            for code in accent_codes {
                assert!(glyphs.iter().filter(|&&glyph| glyph == code).count() >= 1,
                    "accent {code} missing: {nodes:?}");
            }
            if formula.contains(r"{\mathaccent") {
                assert_eq!(glyphs.iter().filter(|&&glyph| glyph == b'^' as u32).count(), 2,
                    "nested accents must both survive: {nodes:?}");
            }
            let Node::Box(accent) = &nodes[0] else { panic!("accent has no box: {nodes:?}") };
            assert_eq!(accent.kind, BoxKind::VBox);
            assert_eq!(accent.children.len(), 3, "accent must overlap its nucleus: {accent:?}");
            let Node::Box(mark) = &accent.children[0] else { panic!("no mark box") };
            assert_ne!(mark.shift, 0, "mark must be centered above nucleus: {accent:?}");
            assert!(accent.width > 0);
        }
    }

    #[test]
    fn math_wide_accent_follows_tfm_larger_chain() {
        if ntex_font::find_tfm("cmex10").is_none() {
            eprintln!("未找到 cmex10.tfm，跳过");
            return;
        }
        let setup = r"\font\tenrm=cmr10 \font\teni=cmmi10 \font\tenex=cmex10 \textfont0=\tenrm \textfont1=\teni \textfont3=\tenex ";
        let narrow = math_tfm_children(&format!(r#"{setup}$\mathaccent"0362 a$"#));
        let wide = math_tfm_children(&format!(r#"{setup}$\mathaccent"0362 {{abc}}$"#));
        let wider = math_tfm_children(&format!(r#"{setup}$\mathaccent"0362 {{abcde}}$"#));
        fn mark(nodes: &[Node]) -> u32 {
            let Node::Box(outer) = &nodes[0] else { panic!("no accent box: {nodes:?}") };
            let Node::Box(accent) = &outer.children[0] else { panic!("no accent mark: {outer:?}") };
            let Node::Char { charcode, .. } = &accent.children[0] else { panic!("no accent glyph: {accent:?}") };
            *charcode
        }
        assert_eq!(mark(&narrow), 0x62);
        assert_eq!(mark(&wide), 0x63, "wide nucleus must select the next TFM glyph");
        assert_eq!(mark(&wider), 0x64, "still wider nucleus must traverse both list_tag links");
    }

    #[test]
    fn math_accent_skew_shift_matches_pdftex() {
        if ntex_font::find_tfm("cmmi10").is_none() {
            eprintln!("未找到 cmmi10.tfm，跳过");
            return;
        }
        // pdfTeX GT: \hat{a}/\hat{abc}/\hat{f}/\hat{A} shift respectively
        // 0.14294/4.45255/2.15285/2.63893pt. f/A have nonzero skew kern
        // (141089/172945sp), so they also lock the lig_kern lookup path.
        // The wide nucleus currently differs from pdfTeX by 1sp in half() rounding.
        let setup = r"\font\tenrm=cmr10 \font\teni=cmmi10 \textfont0=\tenrm \textfont1=\teni \skewchar\teni=127 ";
        for (formula, gt_sp) in [(r#"$\mathaccent"705E a$"#, 9368_i64),
                                 (r#"$\mathaccent"705E {abc}$"#, 291802_i64),
                                 (r#"$\mathaccent"705E f$"#, 141089_i64),
                                 (r#"$\mathaccent"705E A$"#, 172945_i64)] {
            let nodes = math_tfm_children(&format!("{setup}{formula}"));
            let Node::Box(outer) = &nodes[0] else { panic!("no accent box: {nodes:?}") };
            let Node::Box(mark) = &outer.children[0] else { panic!("no accent mark: {outer:?}") };
            assert!((mark.shift - gt_sp).abs() <= 1,
                "{formula}: shift={}sp, pdfTeX={gt_sp}sp ±1sp", mark.shift);
        }
    }

    #[test]
    fn math_display_paginated_smoke() {
        // 分页模式：显示公式序列（penalty/glue/box/glue/penalty）正常入页
        let pages = paginated(r"$$\hbox{ab}$$").unwrap();
        assert_eq!(pages.len(), 1, "小公式应单页：{pages:?}");
        // 页面 = [公式盒, belowdisplayskip, postdisplaypenalty]（页首可丢弃节点被丢弃）
        assert!(pages[0].children.iter().any(|n| matches!(n, Node::Box(_))), "页面含公式盒");
    }

    #[test]
    fn math_display_inside_hbox_falls_back_to_inline_math() {
        // $$ 在 \hbox（受限水平模式，mode=-hmode<0）内：tex.web init_math 的
        // `if (cur_cmd=math_shift) and (mode>0)` 不成立 → back_input 放回第二个
        // `$`，按**普通**数学进出，不报任何错。（TeX 无
        // "Display math in restricted mode." 这一错误；trip.log L210 附近为证。）
        let mut ts = Typesetter::with_metrics(metrics);
        let _ = ts.typeset(r"\hbox{$$x$$}");
        let t = ts.take_transcript();
        assert!(
            !t.contains("Display math in restricted mode"),
            "tex.web 无此错误，不应自创：{t}"
        );
        // 不进入显示数学（否则盒子内容会作为独立公式垂直元素出现）
        assert!(
            !t.contains("display math"),
            "受限水平模式不应进入显示数学：{t}"
        );
    }

    #[test]
    fn math_caret_outside_math_rejected() {
        // 数学模式外 ^/_（cat 7/8）：TeX "Missing $ inserted" 报错并插入 $ 恢复
        //（参考 trip.log L5330/L5384；恢复式，消息入转录而非 Err）
        assert_math_transcript(r"a^b", "Missing $ inserted");
        assert_math_transcript(r"x_2", "Missing $ inserted");
        assert_math_transcript(r"\hbox{a^b}", "Missing $ inserted");
    }

    #[test]
    fn math_double_superscript_message() {
        assert_math_error(r"$x^2^3$", "双重上标（Double superscript）");
    }

    #[test]
    fn math_missing_base_message() {
        // ^/_ 前无原子：TeX "Missing { inserted" 恢复（参考 trip.log L2851/L5344）
        assert_math_transcript(r"$^2$", "Missing { inserted");
        assert_math_transcript(r"$_2$", "Missing { inserted");
    }

    #[test]
    fn math_field_requires_left_brace_message() {
        // math 原子字段位置的非字符非 { token：TeX scan_math → scan_left_brace 报
        // "Missing { inserted" 放回重扫（恢复式；trip.tex L272/L375/L396）。
        // \\mathord 后随 \\radical（trip.log L2851；`"161` 是 16 进制 delimiter 数字）
        assert_math_transcript(r#"$\mathord\radical"161$"#, "Missing { inserted");
        // ^ 后随 \\leaders（trip.log L5344）；后续内容继续排版
        assert_math_transcript(r"$^\leaders\vrule$", "Missing { inserted");
        // \\accent 报错改道 \\mathaccent 后，nucleus 字段同样要求 {（trip.log
        // L5663 `\accent\x\vfill`：\x 被 15-bit 数字扫描消费，\vfill 处报错）
        assert_math_transcript(r"$\accent 100 \vfill$", "Missing { inserted");
        // 恢复式语义：报错后剩余 token 仍正常产出节点
        let main = typeset(r"$\mathord x$").unwrap();
        assert!(!main.is_empty(), "报错后应继续排版：{main:?}");
    }

    #[test]
    fn math_single_char_field_is_legal() {
        // 单字符是合法 math 字段（tex.web scan_math letter/other_char 分支）：
        // `\mathord x` / `\mathaccent 16 x` / `\sqrt x` 都不报 Missing { inserted
        for src in [r"$\mathord x$", r"$\mathaccent 16 x$", r"$\sqrt x$"] {
            let mut ts = Typesetter::with_metrics(metrics);
            ts.typeset(src).unwrap();
            assert!(
                !ts.take_transcript().contains("Missing {"),
                "合法单字符字段不应报错：{src}"
            );
        }
    }

    #[test]
    fn math_accent_scans_nucleus_field() {
        // `\mathaccent <15-bit> {<field>}`：重音符 + nucleus 字段正常扫描，不报错
        let mut ts = Typesetter::with_metrics(metrics);
        ts.typeset(r"$\mathaccent 7161 {a}{b}$").unwrap();
        assert!(!ts.take_transcript().contains("Missing {"), "合法字段不应报错");
    }

    #[test]
    fn math_left_right_message() {
        // \\right 前缺少 \\left：恢复式错误 "Extra \\right."（TeX 语义，参考
        // trip.log L256 `$\\right\\relax` 双错误恢复；不中断）；\\left 未配对
        // （$ 关数学时）：TeX "Extra } or forgotten \\right." 恢复自动闭合
        assert_math_transcript(r"$\right)$", "Extra \\right.");
        assert_math_transcript(r"$\left(x$", "Extra } or forgotten \\right.");
    }

    #[test]
    fn math_over_ambiguous_message() {
        // TeX 恢复式（参考 trip l.257 同层嵌套 fraction 报 Ambiguous 后继续）：
        // 消息入转录，不中断
        let mut ts = Typesetter::with_metrics(metrics);
        let _ = ts.typeset(r"$a\over b\over c$");
        let t = ts.take_transcript();
        assert!(
            t.contains("Ambiguous; you need another { and }"),
            "转录应含 Ambiguous：{t}"
        );
    }

    #[test]
    fn math_display_end_message() {
        // 显示数学以单 $ 结束：TeX "Display math should end with $$." 恢复
        //（参考 trip.log L1761/L4004；该 $ 按 $$ 处理关闭公式）
        assert_math_transcript(r"$$x$", "Display math should end with $$.");
    }

    #[test]
    fn math_unclosed_message() {
        // 刀K：EOF 残留数学列表按 final_cleanup 救济（转录警告 + 收尾），
        // 不再以「数学模式未闭合」拒收作业（该守卫仍在 incremental 路径）。
        let mut ts = Typesetter::with_metrics(metrics);
        ts.typeset(r"$x").unwrap();
        assert!(
            ts.take_transcript().contains("(end occurred inside a math list)"),
            "残留数学列表应警告收尾"
        );
    }

    #[test]
    fn math_primitive_outside_math_message() {
        // 数学专用原语在文本模式使用 → TeX 报错并恢复（消息入转录，继续执行）
        let mut ts = Typesetter::with_metrics(metrics);
        ts.typeset(r"\over b \sqrt{x}").unwrap();
        let t = ts.take_transcript();
        assert!(t.contains("! You can't use \\over in vertical mode."), "转录应含 over 错误：{t}");
        assert!(t.contains("! You can't use \\sqrt in horizontal mode."), "转录应含 sqrt 错误：{t}");
    }

    #[test]
    fn math_display_requires_double_dollar_end() {
        // $$x$ 的 $ 按 $$ 处理关闭公式（TeX 恢复语义），公式正常产出
        assert_math_transcript(r"$$x$", "Display math should end with $$.");
        let main = typeset(r"$$x$").unwrap();
        assert!(!main.is_empty(), "公式应产出：{main:?}");
    }

    #[test]
    fn math_unclosed_formula_relief() {
        // 刀K：EOF 残留数学列表走 final_cleanup 救济（警告进转录 + 就地丢弃），
        // 作业不再拒收；严格拒收仍在 incremental 路径（M4-7 宿主对齐）。
        let mut ts = Typesetter::with_metrics(metrics);
        ts.typeset(r"$x").unwrap();
        let t = ts.take_transcript();
        assert!(
            t.contains("(end occurred inside a math list)"),
            "残留数学列表应警告收尾：{t}"
        );
    }

    #[test]
    fn math_script_without_base_rejected() {
        // ^/_ 前缺原子：TeX "Missing { inserted" 恢复（不终止；参考 trip.log L2851）
        assert_math_transcript(r"$^2$", "Missing { inserted");
        assert_math_transcript(r"$_2$", "Missing { inserted");
    }

    #[test]
    fn math_double_superscript_rejected() {
        assert!(typeset(r"$x^2^3$").is_err(), "双重上标应报错");
    }

    #[test]
    fn math_empty_inline_is_fine() {
        // 空行内公式 $ $ 不产生节点
        let main = typeset(r"a $ $ b").unwrap();
        let line = as_box(&main[0]);
        let chars: Vec<u32> = line
            .children
            .iter()
            .filter_map(|n| match n {
                Node::Char { charcode, .. } => Some(*charcode),
                _ => None,
            })
            .collect();
        assert_eq!(chars, vec![b'a' as u32, b'b' as u32]);
    }

    #[test]
    fn math_fraction_over_builds_vbox() {
        let (b, has_rule) = fraction_box(r"$a\over b$");
        assert!(has_rule, "\\over 应画分式线");
        // num 盒含 a、den 盒含 b
        assert_eq!(b.children.len(), 5);
        let num = as_box(&b.children[0]);
        assert_eq!(as_char(&num.children[0]), b'a' as u32);
        let den = as_box(&b.children[4]);
        assert_eq!(as_char(&den.children[0]), b'b' as u32);
    }

    #[test]
    fn math_atop_has_no_rule() {
        let (_, has_rule) = fraction_box(r"$a\atop b$");
        assert!(!has_rule, "\\atop 无线");
    }

    #[test]
    fn math_fraction_in_group() {
        // 组 = sub_mlist 核：分式壳盒（null 定界符 + vlist）先并入组盒（hpack），
        // 再进外层横列表
        let a = math_line_children(r"${a\over b}$");
        assert_eq!(a.len(), 1);
        let g = as_box(&a[0]);
        assert_eq!(g.kind, BoxKind::HBox, "组内分式收进组盒");
        assert_eq!(g.children.len(), 1);
        let shell = as_box(&g.children[0]);
        assert_eq!(shell.kind, BoxKind::HBox, "make_fraction 壳 = hpack[定界符, v, 定界符]");
        let b = math_line_children(r"$a\over b$");
        assert_eq!(b.len(), 1, "裸分式直接进外层");
        let frac = as_box(&b[0]);
        assert_eq!(frac.kind, BoxKind::HBox);
        assert_eq!(frac.children.len(), 3, "null 定界符 + vlist + null 定界符");
        let core_v = as_box(&shell.children[1]);
        assert_eq!(core_v.children, as_box(&frac.children[1]).children, "两种写法分式体一致");
    }

    #[test]
    fn math_fraction_with_scripts_in_sup() {
        // x^{a\over b}：上标字段内含分式
        let children = math_line_children(r"$x^{a\over b}$");
        assert_eq!(children.len(), 2);
        let sup = as_box(&children[1]);
        // 上标字段 = make_fraction 壳盒 [null 定界符, vlist, null 定界符]
        assert_eq!(sup.children.len(), 3, "上标字段 = 壳盒三件");
        assert!(matches!(sup.children[1], Node::Box(_)), "中间为分式 vlist");
        let frac = as_box(&sup.children[1]);
        assert_eq!(frac.kind, BoxKind::VBox);
        assert!(frac.children.iter().any(|n| matches!(n, Node::Rule { .. })));
    }

    #[test]
    fn math_sqrt_radical_box() {
        // tex.web make_radical：外层 hbox = [√ 字形盒(shifted), 覆盖线 vbox]
        let children = math_line_children(r"$\sqrt{x}$");
        assert_eq!(children.len(), 1);
        let b = as_box(&children[0]);
        assert_eq!(b.kind, BoxKind::HBox);
        assert_eq!(b.children.len(), 2, "[√ 字形盒, 根号体 vbox]");
        let over = as_box(&b.children[1]);
        assert_eq!(over.kind, BoxKind::VBox);
        // [kern, 横线 rule, kern, 内容盒]
        assert!(matches!(over.children[1], Node::Rule { .. }));
        let base = as_box(&over.children[3]);
        assert_eq!(as_char(&base.children[0]), b'x' as u32);
    }

    #[test]
    fn math_sqrt_single_atom() {
        let children = math_line_children(r"$\sqrt x$");
        assert_eq!(children.len(), 1);
        assert_eq!(as_box(&children[0]).kind, BoxKind::HBox);
    }

    /// 根式外层盒 = [定界符字形盒(shifted), 覆盖线 vbox]（tex.web make_radical）。
    /// 返回（定界符字符码, 覆盖线盒）。
    fn radical_parts(n: &Node) -> (u32, &BoxNode) {
        let b = as_box(n);
        assert_eq!(b.children.len(), 2, "根式 = [定界符盒, 覆盖线 vbox]：{b:?}");
        let delim = as_box(&b.children[0]);
        let ch = match delim.children.as_slice() {
            [Node::Char { charcode, .. }] => *charcode,
            other => panic!("定界符盒应含单字形，得到 {other:?}"),
        };
        (ch, as_box(&b.children[1]))
    }

    fn mathsy_fonts() -> &'static str {
        "\\font\\tensy=cmsy10 \\font\\tenex=cmex10 \\textfont2=\\tensy \\textfont3=\\tenex "
    }

    fn display_formula_children(text: &str) -> Vec<Node> {
        let main = typeset(text).unwrap();
        assert_eq!(main.len(), 5, "显示公式应落为 penalty/glue/box/penalty/glue：{main:?}");
        let display = as_box(&main[2]);
        display
            .children
            .iter()
            .filter(|n| !matches!(n, Node::Glue { .. }))
            .cloned()
            .collect()
    }

    #[test]
    fn math_radical_delimiter_glyph() {
        if cmmi10_metrics().is_none() {
            eprintln!("未找到 cmmi10.tfm，跳过");
            return;
        }
        // \sqrt 原语默认码 = plain.tex `\def\sqrt{\radical"270370}`：
        // small=(fam 2,'p')=cmsy10 根号，h+d 足够即停（tex.web var_delimiter）
        let kids = math_tfm_children(&format!("{}$\\sqrt{{x}}$", mathsy_fonts()));
        assert_eq!(kids.len(), 1);
        let (ch, over) = radical_parts(&kids[0]);
        assert_eq!(ch, 112, "根号字形 = cmsy10 'p'（fam 2 small 变体）：{kids:?}");
        let base = as_box(&over.children[3]);
        assert_eq!(as_char(&base.children[0]), b'x' as u32, "radicand 位置");

        // 显式 \radical 同码：定界符码驱动渲染（此前只出 radicand）
        let kids = math_tfm_children(&format!("{}$\\radical\"270370{{x}}$", mathsy_fonts()));
        assert_eq!(kids.len(), 1);
        let (ch, _) = radical_parts(&kids[0]);
        assert_eq!(ch, 112, "\\radical\"270370 应与 \\sqrt 同根号字形");
    }

    #[test]
    fn math_radical_large_variant_from_delcode() {
        if cmmi10_metrics().is_none() {
            eprintln!("未找到 cmmi10.tfm，跳过");
            return;
        }
        // large=(fam 3, 0x70) 沿 cmex10 char list 逐级放大。
        let src = format!(
            "{}$\\radical\"270370{{\\vrule height 9pt depth 3pt}}$",
            mathsy_fonts()
        );
        let kids = math_tfm_children(&src);
        assert_eq!(kids.len(), 1);
        let (ch, over) = radical_parts(&kids[0]);
        assert_eq!(ch, 0x71, "大变体沿 TFM char list 放大：{kids:?}");
        let base = as_box(&over.children[3]);
        assert_eq!(base.children.len(), 1, "radicand = 规则原子");
        assert!(matches!(base.children[0], Node::Rule { .. }));
    }

    #[test]
    fn math_radical_null_delimiter_null_box() {
        // 码 0 = null delimiter（tex.web `(z<>0)or(x<>min_quarterword)` 排除位
        // → null 分支）：空盒宽 \nulldelimiterspace（1.2pt = 78643sp）
        let kids = math_line_children(r"$\radical0 x$");
        assert_eq!(kids.len(), 1);
        let b = as_box(&kids[0]);
        let delim = as_box(&b.children[0]);
        assert!(delim.children.is_empty(), "null 定界符无字形：{delim:?}");
        assert_eq!(delim.width, 78643, "宽 = \\nulldelimiterspace");
    }

    #[test]
    fn math_left_right_delimited() {
        // INITEX 初表 delcode 全空（tex.web 同）：字符定界符走 delcode 表，
        // 须先赋码——`\left(` 的 delcode = small(fam0,"() large(fam3,")
        let children =
            math_line_children(r#"\delcode`(="028300 \delcode`)="029301 $\left(x\right)$"#);
        // \\left...\\right 物化为单个 hbox（tex.web：定界符与内容同盒）
        assert_eq!(children.len(), 1, "\\left(\\right) 应封装为单个 hbox");
        let b = as_box(&children[0]);
        assert_eq!(b.children.len(), 3, "盒内 = 定界符 + body + 定界符");
        assert_eq!(as_char(&as_box(&b.children[0]).children[0]), b'(' as u32);
        assert_eq!(as_char(&b.children[1]), b'x' as u32);
        assert_eq!(as_char(&as_box(&b.children[2]).children[0]), b')' as u32);
    }

    #[test]
    fn math_left_delimiter_uses_extensible_recipe_for_tall_body() {
        let fm = ntex_font::parse_tfm(&std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"), "/../../assets/tfm/cmex10.tfm"
        )).expect("cmex10.tfm")).expect("解析 cmex10.tfm");
        let setup = r#"\font\tenrm=cmr10 \font\tenex=cmex10 \textfont0=\tenrm \textfont3=\tenex \delcode`(="028300 "#;
        let body_height = 20 * 65_536;
        let body_depth = 20 * 65_536;
        let nodes = math_tfm_children(&format!(
            r"{setup}$\left(\vrule height 20pt depth 20pt\right.$"
        ));
        let outer = as_box(&nodes[0]);
        let delim = as_box(&outer.children[0]);
        assert_eq!(delim.kind, BoxKind::VBox, "应按 TFM recipe 拼装：{delim:?}");
        let recipe = fm.extensible[48].expect("char list 末端的 recipe");
        let pieces: Vec<u32> = delim.children.iter().map(|n| {
            as_char(&as_box(n).children[0])
        }).collect();
        assert_eq!(pieces.first(), Some(&(recipe.top as u32)));
        assert_eq!(pieces.last(), Some(&(recipe.bot as u32)));
        assert!(pieces[1..pieces.len()-1].iter().all(|&ch| ch == recipe.rep as u32));
        assert!(delim.height + delim.depth >= body_height + body_depth);

        // 带 mid 的 recipe（cmex10 char 56）：mid 只出现一次，rep 在两侧等数。
        let brace_setup = r#"\font\tenrm=cmr10 \font\tenex=cmex10 \textfont0=\tenrm \textfont3=\tenex \delcode`[="05B338 "#;
        let brace_nodes = math_tfm_children(&format!(
            r"{brace_setup}$\left[\vrule height 20pt depth 20pt\right.$"
        ));
        let brace = as_box(&as_box(&brace_nodes[0]).children[0]);
        assert_eq!(brace.kind, BoxKind::VBox);
        let brace_recipe = fm.extensible[56].expect("带 mid 的 recipe");
        let brace_pieces: Vec<u32> = brace.children.iter()
            .map(|n| as_char(&as_box(n).children[0])).collect();
        let middle = brace_pieces.iter().position(|&ch| ch == brace_recipe.mid as u32)
            .expect("中部字形");
        assert_eq!(brace_pieces[0], brace_recipe.top as u32);
        assert_eq!(*brace_pieces.last().unwrap(), brace_recipe.bot as u32);
        assert_eq!(middle - 1, brace_pieces.len() - middle - 2);
        assert!(brace_pieces[1..middle].iter().all(|&ch| ch == brace_recipe.rep as u32));
        assert!(brace_pieces[middle+1..brace_pieces.len()-1].iter().all(|&ch| ch == brace_recipe.rep as u32));
    }

    #[test]
    fn box_register_in_math_is_box_atom_for_aftergroup_array_body() {
        fn collect_chars(nodes: &[Node], out: &mut Vec<u32>) {
            for n in nodes {
                match n {
                    Node::Char { charcode, .. } => out.push(*charcode),
                    Node::Box(b) => collect_chars(&b.children, out),
                    _ => {}
                }
            }
        }

        let children = math_line_children(concat!(
            r"\def\vcauxi{\aftergroup\vcauxii}",
            r"\def\vcauxii{\box0}",
            r"$\left(",
            r"\afterassignment\vcauxi",
            r"\setbox0\vbox{\halign{\hfil$#$&$#$\hfil\cr x,&y\cr z,&w\cr}}",
            r"\right.$",
        ));
        let mut chars = Vec::new();
        collect_chars(&children, &mut chars);
        for ch in *b"xyzw" {
            assert!(
                chars.contains(&(ch as u32)),
                "\\aftergroup\\box0 的 array/vbox 主体应留在 \\left...\\right 数学层：{children:?}"
            );
        }
    }

    #[test]
    fn math_left_right_dot_empty_delims() {
        let children = math_line_children(r"$\left.x\right.$");
        // 空定界符不产生字符；\left.\right. 仍封装为单个 hbox（盒内仅 body）
        assert_eq!(children.len(), 1, "\\left.\\right. 封装为单个 hbox");
        let b = as_box(&children[0]);
        assert_eq!(b.children.len(), 1, "盒内仅 body（空定界符无字符）");
        assert_eq!(as_char(&b.children[0]), b'x' as u32);
    }

    #[test]
    fn math_style_affects_scale() {
        let children = math_line_children(r"$x{\scriptstyle y}$");
        assert_eq!(children.len(), 2);
        // y 在 script 样式：宽度 7/10 × (1000+121)
        assert_eq!(children[1].dimensions().width, xn_over_d(1121, 7, 10));
    }

    #[test]
    fn math_bin_class_inserts_medskip() {
        // 默认 `+` 是 Ord → 无间距；\mathbin+ → Bin → 两侧 medmuskip
        // （fn 指针模式 quad=0 → 胶水宽 0，但 Glue 节点仍插入）
        let plain = math_line_all_children(r"$a+b$");
        let bin = math_line_all_children(r"$a\mathbin+b$");
        assert_eq!(plain.len(), 3, "全 Ord 无胶水");
        assert_eq!(bin.len(), 5, "\\mathbin+ 两侧插入 medmuskip 胶水");
        assert!(matches!(bin[1], Node::Glue { .. }));
        assert!(matches!(bin[3], Node::Glue { .. }));
        // \mathbin{+} 组形式等价
        let bin_group = math_line_all_children(r"$a\mathbin{+}b$");
        assert_eq!(bin_group.len(), 5);
        assert!(matches!(bin_group[1], Node::Glue { .. }));
    }

    #[test]
    fn math_rel_class_inserts_thickmuskip() {
        let rel = math_line_all_children(r"$a\mathrel=b$");
        assert_eq!(rel.len(), 5, "ord+rel+ord → 两侧 thickmuskip");
        assert!(matches!(rel[1], Node::Glue { .. }));
        assert!(matches!(rel[3], Node::Glue { .. }));
    }

    /// ETRIP P0 \muexpr 校准：layout 端 muskip_params 按 mu 数值存，
    /// math_to_hlist 内部按当前 style 的 family-2 em/18 转 sp（tex.web
    /// `math_glue`/`mu_mult`：cur_mu = em/18 **整数截断**，再 round(x·cur_mu/65536)）。
    /// 测试用 `with_metrics`（fn 指针模式，font_param 全 0 → math_em fallback
    /// 10pt = 655360 sp → cur_mu = 36408），验证 `\thinmuskip=18mu` 触发 Bin 后
    /// medmuskip 节点 width = 18 × 36408 = 655344 sp。
    /// 截断值有 TinyTeX 实测铁证：plain 下 `\thickmuskip=5mu`（em=10pt）官方 DVI
    /// `E = mc^2` 产物为 `right182040` = 5 × 36408（精确除法得 182044，不匹配）。
    #[test]
    fn math_thinmuskip_em_scaled_in_layout() {
        // \thinmuskip=18mu → muskip_params[0].width = 18 * 65536；
        // 但 Bin 触发的是 medmuskip（idx=1）——为对照, 同时重设 medmuskip=18mu plus 3.6mu
        // 这样 medmuskip 节点 width 与 stretch 都可验证。
        let src = r"\thinmuskip=18mu\medmuskip=18mu plus 3.6mu$a\mathbin+b$";
        let main = typeset(src).unwrap();
        let line = as_box(&main[0]);
        // 行盒 children：mathon, a, Gl_prespacing, mathbin_node, Gl_postspacing, b, mathoff, parfillskip
        // 找 Bin 附近的两个 medmuskip Glue 节点
        let mut inserts = 0;
        let mut found_width = 0i64;
        let mut found_stretch = 0i64;
        for n in line.children.iter() {
            if let Node::Glue {
                name: Some("medmuskip"),
                width,
                stretch,
                stretch_order,
                ..
            } = n
            {
                assert_eq!(*stretch_order, 0, "medmuskip stretch 阶应为 0");
                inserts += 1;
                found_width = *width;
                found_stretch = *stretch;
            }
        }
        assert_eq!(inserts, 2, "Bin 两侧应插 medmuskip 各一：{line:?}");
        // tex.web mu_mult：cur_mu = 655360/18 = 36408（截断）；18mu = 18 × 36408
        // = 655344 sp = 9.99976pt（TeXbook 的 mu 换算本就有截断误差，非精确 10pt）。
        assert_eq!(
            found_width, 655344,
            "medmuskip 实际 sp 应为 tex.web mu_mult:18mu × cur_mu(36408)"
        );
        // 3.6mu plus：mu 存 235930（3.6 × 65536 = 235929.6 四舍五入）
        // → round(235930 × 36408 / 65536) = 131069 sp
        assert_eq!(
            found_stretch, 131069,
            "medmuskip stretch 应按 tex.web mu_mult 转 sp:3.6mu × cur_mu(36408)"
        );
    }

    /// P1（demo1 对照）：行内公式 `E = mc^2` 的 `=` 两侧须插入 thickmuskip，
    /// 宽度按 tex.web `math_glue`/`mu_mult`（cur_mu = em/18 截断）换算。
    /// TinyTeX 实测（plain 格式，cmex10 quad=10pt → cur_mu=36408）：
    /// `=` 两侧 `right219813`（= E 斜体修正 0.57637pt + 5mu）/`right182040`（= 5mu）。
    /// 此前引擎 mu→sp 用精确除法得 182044，且 muskip 寄存器缺省为 0（INITEX 语义）
    /// 导致胶水宽 0、DVI 中完全无间距。
    #[test]
    fn math_thickmuskip_inserted_around_rel_with_texweb_mu_mult() {
        let src = r"\thickmuskip=5mu plus 5mu$a\mathrel=b\mathrel=c$";
        let main = typeset(src).unwrap();
        let line = as_box(&main[0]);
        let mut found = Vec::new();
        for n in line.children.iter() {
            if let Node::Glue {
                name: Some("thickmuskip"),
                width,
                stretch,
                ..
            } = n
            {
                found.push((*width, *stretch));
            }
        }
        assert_eq!(found.len(), 4, "rel 原子两侧各插 thickmuskip：{line:?}");
        // 5mu → 5 × 36408 = 182040（TinyTeX 官方 DVI 实测值）
        assert!(
            found.iter().all(|&(w, s)| w == 182040 && s == 182040),
            "thickmuskip 应为 182040sp（5mu × cur_mu 36408）：{found:?}"
        );
    }

    /// P2（demo1 对照）：上标抬升量按 tex.web make_scripts —— clr 取
    /// family-2（math symbols）字体的 sup1/sup2（fontdimen 13/14），再与
    /// depth(sup 盒)+x_height/4 竞争；nucleus 为单字符时基准 0。
    /// TinyTeX 实测：plain 下 `mc^2` 的 `2` → `down-237825` =
    /// -\sup2（cmex10 fontdimen 14 = 0.362890em × 10pt）。修前用
    /// current_font 的 fontdimen 11（denom1，cmr10 无 → 回退 x_height
    /// 4.30554pt = 282168）——机制错位。
    #[test]
    fn math_sup_shift_uses_mathsy_sup2() {
        let mut ts = Typesetter::with_tfm();
        let src = concat!(
            "\\font\\tenrm=cmr10 \\font\\tenmi=cmmi10 \\font\\tensy=cmsy10 \\font\\tenex=cmex10 ",
            "\\textfont0=\\tenrm \\textfont1=\\tenmi \\textfont2=\\tensy \\textfont3=\\tenex ",
            "\\tenrm $mc^2$"
        );
        let main = ts.typeset(src).unwrap();
        let line = as_box(&main[0]);
        let shifts: Vec<i64> = line
            .children
            .iter()
            .filter_map(|n| match n {
                Node::Box(b) => Some(b.shift),
                _ => None,
            })
            .collect();
        assert_eq!(shifts, vec![-237825], "上标盒 shift 应为 -\\sup2：{line:?}");
    }

    /// P4（demo1 对照）：sub/sup 盒宽须加 \scriptspace（tex.web make_scripts
    /// `width(x):=width(x)+script_space`，盒宽加大但字形不移动）。
    /// TinyTeX 实测铁证：`{1\over n^2}` 分式规则宽 = max(分子,分母盒宽)，
    /// 官方 DVI `putrule w=687373`（分母 n² 盒含 0.5pt scriptspace），
    /// 修前 654605 = 687373-32768。`{π^2\over 6}` 同样 623731 vs 590963。
    #[test]
    fn math_script_box_width_includes_scriptspace() {
        let children = math_line_all_children(r"$x^2$");
        // children：[Char x, Box(sup)]（mathon/mathoff/parfillskip 已剥离）
        let sup = children
            .iter()
            .find_map(|n| match n {
                Node::Box(b) => Some(b),
                _ => None,
            })
            .expect("上标应打包为 hbox");
        // 测试度量：'2' 在 scriptscript 阶宽度缩放为 735；盒宽须再加 \scriptspace=32768
        let inner = match sup.children.last() {
            Some(Node::Char { width, .. }) => *width,
            other => panic!("上标盒内应为字形节点：{other:?}"),
        };
        assert_eq!(
            sup.width,
            inner + 32768,
            "sup 盒宽应含 \\scriptspace：{children:?}"
        );
        // shift（垂直位移）不受 scriptspace 影响：符号在盒内不移动
        assert_eq!(sup.children.len(), 1, "盒内仍只有一个字形节点");
    }

    #[test]
    fn math_over_outside_math_rejected() {
        // TeX 报错并恢复：消息入转录，执行继续
        let mut ts = Typesetter::with_metrics(metrics);
        ts.typeset(r"a\over b").unwrap();
        let t = ts.take_transcript();
        assert!(t.contains("! You can't use \\over in"), "转录应含 over 模式错误：{t}");
    }

    #[test]
    fn math_over_ambiguous_rejected() {
        // TeX 恢复式（参考 trip l.257）：连续 \over 报 Ambiguous 后继续，
        // 不中断（原实现硬错误 Err，已按参考改为恢复）
        let mut ts = Typesetter::with_metrics(metrics);
        let _ = ts.typeset(r"$a\over b\over c$");
        let t = ts.take_transcript();
        assert!(
            t.contains("Ambiguous; you need another { and }"),
            "转录应含 Ambiguous：{t}"
        );
    }

    #[test]
    fn math_left_without_right_rejected() {
        // TeX 恢复式：公式末尾未闭合 \left 报 "Extra } or forgotten \right."
        // 后继续（math.rs 收尾恢复）；作业不再因残留数学列表拒收（刀K 救济）。
        let mut ts = Typesetter::with_metrics(metrics);
        let _ = ts.typeset(r"$\left(x$");
        let t = ts.take_transcript();
        assert!(
            t.contains("Extra } or forgotten \\right."),
            "转录应含 \\right 恢复：{t}"
        );
    }

    #[test]
    fn math_right_without_left_rejected() {
        // TeX 语义：\\right 前无 \\left → 恢复式 "Extra \\right."（不中断，
        // 参考 trip.log L256；旧实现是硬错误，已按参考改为恢复）
        let mut ts = Typesetter::with_metrics(metrics);
        let _ = ts.typeset(r"$x\right)$");
        let t = ts.take_transcript();
        assert!(
            t.contains("Extra \\right."),
            "\\right 前无 \\left 应报 Extra \\right：{t}"
        );
    }

    #[test]
    fn math_over_empty_denominator_is_fine() {
        // TeX 允许空分母：$a\over$ → 分式盒（只有分子）
        let (_, has_rule) = fraction_box(r"$a\over$");
        assert!(has_rule);
    }

    // ---------- M4-3 数学字体族 + fontdimen ----------

    #[test]
    fn math_textfont_family_uses_family_font() {
        let Some(fm) = cmr10_metrics() else {
            eprintln!("未找到 cmr10.tfm，跳过");
            return;
        };
        // \textfont1=\twelve（12pt）→ $x$ 的 x 走 fam 1（字母 mathcode x+"7100"），
        // 用族 1 的 12pt 字体度量（修正后语义：字母默认 cmmi 斜体族）
        let mut ts = Typesetter::with_tfm();
        let main = ts
            .typeset(r"\font\tenrm=cmr10\font\twelve=cmr10 at 12pt\textfont1=\twelve\tenrm $x$")
            .unwrap();
        let line = as_box(&main[0]);
        // 行盒含 \mathon/\mathoff 边界节点（tex.web math_node）与行尾 \parfillskip：
        // 过滤后 children[0] 即公式首原子（惯例同 math_line_children）
        let x = line
            .children
            .iter()
            .find(|n| matches!(n, Node::Char { charcode: c, .. } if *c == b'x' as u32))
            .expect("公式内应有字符 x");
        let (w10, _, _) = fm.char_metrics(b'x' as u32);
        let w12 = xn_over_d(w10, 12 * SP_PER_PT, 10 * SP_PER_PT);
        assert_eq!(x.dimensions().width, w12, "族 1 字体应为 12pt cmr10");
    }

    #[test]
    fn math_eqno_number_right_flushed_at_displaywidth() {
        // tex.web finish_display（L22521-22632）：\eqno 后的材料独立 mlist
        // （after_math hpack natural 成编号盒 a），行 = 公式 + kern(z-w-e-d) +
        // 编号盒（e=编号自然宽），hpack(natural) 后 shift=s+d——编号右缘落在
        // displaywidth 右缘，公式照 half(z-w) 居中。leqno 反序且 d 归 0
        // （编号左缘落在 displayindent）。
        let main = typeset(r"\hsize 400sp $$x\eqno(1)$$").unwrap();
        let b = as_box(&main[2]);
        // 行 = x + kern + ( 1 ) ：kern 使编号右缘 = z = 400sp
        let mut kern: Option<i64> = None;
        let mut chars: Vec<u32> = Vec::new();
        for n in b.children.iter() {
            match n {
                Node::Kern { width } => kern = Some(*width),
                Node::Char { charcode, .. } => chars.push(*charcode),
                Node::Glue { .. } => {}
                other => panic!("意外节点 {other:?}"),
            }
        }
        assert_eq!(chars, vec![b'x' as u32, b'(' as u32, b'1' as u32, b')' as u32],
            "公式后跟编号字符：{b:?}");
        // mock 字体：x=1120sp、(=1040sp、1=1049sp、)=1041sp（Char 节点实测）
        let (z, w) = (400_i64, 1120_i64);
        let e = 1040 + 1049 + 1041;
        // d=half(z-w)=-360 < 2e → 编号太近，公式左移 d=half(z-w-e)（tex.web L22578）
        assert_eq!(
            kern,
            Some(z - w - e - half(z - w - e)),
            "kern = z-w-e-d：{b:?}"
        );
        assert_eq!(b.shift, half(z - w - e), "行盒 shift = s+d（displayindent=0）");
        // leqno：编号在最左（行首即编号字符），kern 在编号与公式之间
        let main = typeset(r"\hsize 400sp $$x\leqno(2)$$").unwrap();
        let b = as_box(&main[2]);
        let mut seq: Vec<String> = Vec::new();
        for n in b.children.iter() {
            match n {
                Node::Kern { .. } => seq.push("kern".into()),
                Node::Char { charcode, .. } => {
                    seq.push(((*charcode as u8) as char).to_string());
                }
                Node::Glue { .. } => {}
                other => panic!("意外节点 {other:?}"),
            }
        }
        assert_eq!(seq.first().map(String::as_str), Some("("), "leqno 编号在行首：{b:?}");
        assert_eq!(seq.last().map(String::as_str), Some("x"), "公式在编号之后：{b:?}");
    }

    #[test]
    fn displaywidth_stays_live_after_grouped_equation() {
        // tex.web init_math eq_word_define(display_width, hsize) is global.
        // A local group around one display must not leave the layout mirror at 0
        // when the next display enters with the same hsize.
        let z = 40_000;
        let main = typeset(r"\hsize 40000sp {$$x\eqno(1)$$} $$x\eqno(2)$$").unwrap();
        let lines: Vec<&BoxNode> = main.iter().filter_map(|n| match n {
            Node::Box(b) if b.children.iter().any(|c| matches!(c,
                Node::Char { charcode, .. } if *charcode == b'x' as u32)) => Some(b),
            _ => None,
        }).collect();
        assert_eq!(lines.len(), 2, "two numbered displays: {main:?}");
        for line in lines {
            assert!(line.shift > 0, "formula should start inside display: {line:?}");
            assert_eq!(line.shift + line.width, z,
                "eqno right edge must be displaywidth: {line:?}");
        }
    }

    #[test]
    fn math_fam_substitution_replaces_var_class_family() {
        let Some(fm) = cmr10_metrics() else {
            eprintln!("未找到 cmr10.tfm，跳过");
            return;
        };
        // tex.web scan_math（L21906-21908）：class ≥ var_code(0x7000) 且
        // cur_fam ∈ 0..15 时，数学字符的 fam 字段被 cur_fam **无条件替换**——
        // plain 的 \rm/\it（`\def\rm{\fam\z@\tenrm}`）全靠这一条改道字族。
        // 探针：\textfont0=cmr10，fam1 未定义（nullfont）——`\fam0 x` 的 x
        // 若落 fam0，宽度取 cmr10 度量；替换缺失则落 mathcode 自带的 fam1
        // → nullfont 宽 0。
        let children =
            math_tfm_children(r"\font\tenrm=cmr10\textfont0=\tenrm$\fam0 x$");
        let x = children
            .iter()
            .find(|n| matches!(n, Node::Char { charcode: c, .. } if *c == b'x' as u32))
            .expect("公式内应有字符 x");
        let (w, _, _) = fm.char_metrics(b'x' as u32);
        assert_eq!(x.dimensions().width, w, r"\fam0 后 x 应落 fam0（cmr10）度量");
        // 对照：新公式进入时 cur_fam 复位 -1（tex.web init_math L21721），
        // 后一公式的 x 回落 mathcode 自带 fam1 → nullfont 宽 0（不是 cmr10）。
        let children =
            math_tfm_children(r"\font\tenrm=cmr10\textfont0=\tenrm$\fam0 x$ $x$");
        let xs: Vec<&Node> = children
            .iter()
            .filter(|n| matches!(n, Node::Char { charcode: c, .. } if *c == b'x' as u32))
            .collect();
        assert_eq!(xs.len(), 2, "两公式各一个 x：{children:?}");
        assert_eq!(xs[0].dimensions().width, w, "首公式 x 落 fam0");
        assert_eq!(
            xs[1].dimensions().width,
            0,
            "次公式 x 应复位回落 fam1（nullfont），证明 \\fam 不跨公式"
        );
    }

    #[test]
    fn math_sup_rise_uses_fontdimen_sup1() {
        let Some(fm) = cmr10_metrics() else {
            eprintln!("未找到 cmr10.tfm，跳过");
            return;
        };
        // cmr10 的 sup1 = 参数 11（font_params[10]）；上标提升量应取该值
        let sup1 = fm.font_params.get(10).copied().unwrap_or(0);
        if sup1 == 0 {
            eprintln!("cmr10 无 sup1 参数，跳过");
            return;
        }
        let mut ts = Typesetter::with_tfm();
        let main = ts.typeset(r"\font\tenrm=cmr10\tenrm $x^2$").unwrap();
        let line = as_box(&main[0]);
        let sup = as_box(&line.children[1]);
        assert_eq!(sup.shift, -sup1, "上标提升量应为 fontdimen sup1");
    }

    // ---- 数学原语内容保留（KNOWN-SIMPLIFICATIONS §1 存在性测试）----

    #[test]
    fn math_underline_keeps_content() {
        // tex.web math_ac：\underline 是 Under 原子——内容必须保留在数学列表。
        // 此前 scan_group_contents(None) 收集即丢（primitive.rs:860）。
        let main = typeset(r"\hbox{$\underline{A}$}").unwrap();
        let mut chars = Vec::new();
        collect_chars(&main, &mut chars);
        assert!(
            chars.contains(&(b'A' as u32)),
            "underline 内容 A 丢失: {chars:?}"
        );
    }

    #[test]
    fn math_overline_keeps_content() {
        let main = typeset(r"\hbox{$\overline{B}$}").unwrap();
        let mut chars = Vec::new();
        collect_chars(&main, &mut chars);
        assert!(
            chars.contains(&(b'B' as u32)),
            "overline 内容 B 丢失: {chars:?}"
        );
    }

    #[test]
    fn math_penalty_kept_in_formula() {
        // tex.web：数学模式 \penalty 是断行点——必须出现在公式输出（M4-1；
        // 此前 sink 数学模式直接忽略）。"2D = '-' 字符必须出现在渲染输出。此前 scan_number 即丢。
        let main = typeset(r"\hbox{$\penalty-50 x$}").unwrap();
        let mut has_penalty = false;
        fn walk(ns: &[Node], found: &mut bool) {
            for n in ns {
                if matches!(n, Node::Penalty { penalty: -50 } if !*found) {
                    *found = true;
                }
                if let Node::Box(b) = n {
                    walk(&b.children, found);
                }
            }
        }
        walk(&main, &mut has_penalty);
        assert!(has_penalty, "数学内 \\penalty-50 丢失：{main:?}");
    }

    #[test]
    fn math_penalty_inline_between_chars() {
        // 债务表项 1 的验收探针：`$a\penalty100 b$`——penalty 落在 a/b 之间
        // （tex.web math list 的 penalty 节点，公式内断行候选）
        let children = math_line_children(r"$a\penalty100 b$");
        let kinds: Vec<&str> = children
            .iter()
            .map(|n| match n {
                Node::Char { .. } => "char",
                Node::Penalty { .. } => "penalty",
                _ => "other",
            })
            .collect();
        assert_eq!(
            kinds,
            vec!["char", "penalty", "char"],
            "penalty 应在 a/b 之间：{children:?}"
        );
        let pd = children[1].dimensions();
        assert_eq!((pd.width, pd.height, pd.depth), (0, 0, 0));
        match &children[1] {
            Node::Penalty { penalty } => assert_eq!(*penalty, 100),
            other => panic!("预期 penalty 节点：{other:?}"),
        }
    }

    #[test]
    fn math_vrule_kept_in_formula() {
        // tex.web：数学模式 \vrule 是规则原子（M4-1；此前忽略）
        let main = typeset(r"\hbox{$\vrule width 5pt x$}").unwrap();
        let mut has_rule = false;
        fn walk2(ns: &[Node], found: &mut bool) {
            for n in ns {
                if matches!(n, Node::Rule { .. }) {
                    *found = true;
                }
                if let Node::Box(b) = n {
                    walk2(&b.children, found);
                }
            }
        }
        walk2(&main, &mut has_rule);
        assert!(has_rule, "数学内 \\vrule 丢失：{main:?}");
    }

    #[test]
    fn math_vrule_dimensions() {
        // 债务表项 2 的验收探针：`$\vrule width 2pt height 10pt$` →
        // 规则节点按扫描说明取宽高；**未说明的 depth 保持 null_flag**
        // （tex.web scan_rule_spec：`\vrule` 只定 width，height/depth 留 null，
        // 出货时按 hlist_out L12422 取包含盒高深——2026-10-13 修正：此前按
        // 简化落 0，表格竖线与行内竖线因此整条消失/短一截）
        let children = math_line_children(r"$\vrule width 2pt height 10pt$");
        assert_eq!(children.len(), 1, "单规则原子：{children:?}");
        let d = children[0].dimensions();
        assert_eq!(d.width, 2 * SP_PER_PT, "宽度 2pt");
        assert_eq!(d.height, 10 * SP_PER_PT, "高度 10pt");
        assert_eq!(
            d.depth,
            ntex_core::NULL_FLAG,
            "未说明的 depth 应保持 null 哨兵（出货端解析）"
        );
    }


    /// `\limits`/`\nolimits`（tex.web limit_switch → make_op subtype）：
    /// Op 原子的上下标摆放。`\int`=`\intop\nolimits`：上下标走**普通脚本位**
    /// （算符右侧两件并排；GT showbox：op 盒 + combo vbox 两件并排）；
    /// `\sum`（无标志 = displaylimits）display 下堆叠为单 vbox。
    /// 现场（2026-09-25）：`\nolimits` 被忽略 → `\int_0^1` 的 0/1 堆到积分号
    /// 上下左侧（用户截图"积分渲染有问题"）。
    /// 不依赖 plain 预载：用 `\mathchardef` 内联定义 Op 字符
    ///（"1352 = `\intop`、"1350 = `\sum`，largesymbols）。
    #[test]
    fn op_limit_switch_controls_script_placement() {
        // \intop + \nolimits：上下标走普通脚本位 → 算符盒 + 脚本盒并排
        let children = math_line_children(
            r#"$\mathchardef\intop="1352 \intop\nolimits_0^1$"#,
        );
        assert_eq!(children.len(), 2, r"nolimits 应为算符盒+脚本盒并排：{children:?}");
        // \intop + \limits：恒堆叠 → 单 vbox
        let children = math_line_children(
            r#"$\mathchardef\intop="1352 \intop\limits_0^1$"#,
        );
        assert_eq!(children.len(), 1, r"limits 应堆叠为单 vbox：{children:?}");
        // \sum 文本样式（$$ 之外）：不堆叠 → 两件并排。
        let children = math_line_children(
            r#"$\mathchardef\sum="1350 \sum_0^1$"#,
        );
        assert_eq!(children.len(), 2, r"text 样式 displaylimits 不堆叠：{children:?}");
        // \sum display 样式：displaylimits 生效 → 上下限堆叠为单个 vbox。
        let children = display_formula_children(
            r#"$$\mathchardef\sum="1350 \sum_0^1$$"#,
        );
        assert_eq!(children.len(), 1, r"display 样式 displaylimits 应堆叠：{children:?}");
        assert_eq!(as_box(&children[0]).kind, BoxKind::VBox);
        // \intop + \nolimits 即使在 display 样式仍走右侧脚本位。
        let children = display_formula_children(
            r#"$$\mathchardef\intop="1352 \intop\nolimits_0^1$$"#,
        );
        assert_eq!(children.len(), 2, r"display nolimits 应为算符盒+脚本盒并排：{children:?}");
    }

    #[test]
    fn classed_operator_accepts_limit_controls_and_keeps_their_subtype() {
        // amsmath's operator names use \mathop{...}\nolimits. The nucleus is
        // a Classed(Op) noad, not a MathChar. tex.web §1184 accepts both.
        let no_limits = math_line_children(r"$\mathop{X}\nolimits_1^2$");
        assert_eq!(no_limits.len(), 2, "scripts should sit beside the operator: {no_limits:?}");
        let limits = math_line_children(r"$\mathop{X}\limits_1^2$");
        assert_eq!(limits.len(), 1, "limits should stack around the operator: {limits:?}");
        assert_eq!(as_box(&limits[0]).kind, BoxKind::VBox);

        let mut ts = Typesetter::with_metrics(metrics).plain_params();
        ts.typeset(r"$\mathop{X}\nolimits_1$ $x\nolimits$").unwrap();
        let transcript = ts.take_transcript();
        assert_eq!(
            transcript.matches("Limit controls must follow a math operator").count(),
            1,
            "valid classed operator must be accepted, invalid ordinary atom rejected: {transcript}"
        );
    }

    #[test]
    fn display_math_runs_everydisplay_before_equation_body() {
        // tex.web init_math runs the display hook before the first math token.
        // amsmath sets \if@display here; split checks it on entry.
        let mut ts = Typesetter::with_metrics(metrics).plain_params();
        ts.typeset(r"\everydisplay={\message{DISPLAY-HOOK-YES}} \everymath={\message{INLINE-HOOK-RAN}} $$x$$")
        .unwrap();
        let transcript = ts.take_transcript();
        assert!(transcript.contains("DISPLAY-HOOK-YES"), "{transcript}");
        assert!(!transcript.contains("INLINE-HOOK-RAN"), "{transcript}");
    }

    #[test]
    fn display_big_op_width_includes_italic_correction() {
        if cmmi10_metrics().is_none() {
            eprintln!("未找到 Computer Modern TFM，跳过");
            return;
        }
        let prefix = "\\font\\tenrm=cmr10 \\font\\sevenrm=cmr7 \\font\\tenex=cmex10 \
                      \\textfont0=\\tenrm \\scriptfont0=\\sevenrm \
                      \\textfont3=\\tenex ";
        let bare = math_tfm_children(&format!(
            r#"{prefix}$\displaystyle\mathchardef\intop="1352 \intop$"#
        ));
        let op = as_box(&bare[0]);
        assert!(
            (op.width - 10 * SP_PER_PT).abs() <= 2,
            r"display \intop 盒宽应含 italic correction，约 10pt：{}sp {:?}",
            op.width,
            op
        );
        let scripted = math_tfm_children(&format!(
            r#"{prefix}$\displaystyle\mathchardef\intop="1352 \intop\nolimits_0^1$"#
        ));
        let op = as_box(&scripted[0]);
        assert!(
            op.width > 5 * SP_PER_PT && op.width < 6 * SP_PER_PT,
            r"有下标且 nolimits 时算符盒宽应扣回字符宽（约 5.55557pt）：{}sp {:?}",
            op.width,
            op
        );
        let scripts = as_box(&scripted[1]);
        assert!(
            scripts.width > 8 * SP_PER_PT && scripts.width < 9 * SP_PER_PT,
            r"nolimits 脚本组合盒宽应计上标 delta、忽略竖向 kern 宽（GT 约 8.93057pt）：{}sp {:?}",
            scripts.width,
            scripts
        );
    }
    /// tex.web init_math `@<Go into display math mode@>`（L21774）：
    /// `display_width := l`（`l:=hsize`）。LaTeX `\displaylines` 与 amsmath
    /// `multline`/`gather` 的 `\hbox to\displaywidth` 全赖这个值；此前
    /// `\displaywidth` 按"只读内部量、恒 0"读 → 行盒宽 0、公式溢出。
    #[test]
    fn displaywidth_reads_hsize_inside_display() {
        let mut ts = Typesetter::with_metrics(metrics).plain_params();
        let _ = ts
            .typeset(r"\hsize 10000sp $$\message{DW=\number\displaywidth}x$$")
            .unwrap();
        let tr = ts.take_transcript();
        assert!(
            tr.contains("DW=10000"),
            "display 内 \\displaywidth 应为 \\hsize（10000sp）：{tr}"
        );
    }

    /// amsmath `multline` 的对齐机制：单元模板 `\hfil … \hfil` 与行首
    /// `\hfilneg`（-1fil）在 mlist 里同阶相消 → 首行左齐。胶水阶若被压成
    /// normal，两者变成有限拉伸不抵消，行内容退回居中。
    #[test]
    fn math_hfilneg_cancels_template_hfil() {
        let main = typeset(r"\hbox to 100pt{$\hfil X\hfilneg$}").unwrap();
        let hb = as_box(&main[0]);
        assert_eq!(hb.width, 100 * SP_PER_PT);
        // 行内数学边界标记 `\mathon` 在最前，其后才是模板/内容节点。
        assert!(matches!(hb.children[0], Node::MathOn { .. }));
        match &hb.children[1] {
            Node::Glue {
                width,
                stretch_order,
                ..
            } => {
                assert_eq!(*stretch_order, crate::node::GLUE_ORDER_FIL, "\\hfil 应保留 fil 阶");
                assert_eq!(*width, 0, "+1fil 与 -1fil 同阶相消，首胶水宽度 0");
            }
            other => panic!("预期 Glue，得到 {other:?}"),
        }
    }
