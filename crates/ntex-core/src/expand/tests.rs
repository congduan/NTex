#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashSet;
    use std::rc::Rc;
    use ntex_io::MemVfs;
    use crate::sink::{AlignSink, BoxSink, CoreSink, FontSink, IoSink, MathSink, PageSink};

    #[test]
    fn font_tables_are_compared_exactly_outside_runtime_digest() {
        let mut e = Expander::new();
        let before = e.value_state();

        e.font_loads.push(Some(("cmr10".into(), None, None)));
        assert_eq!(e.runtime_digest(), before.runtime_digest);
        assert_ne!(e.value_state(), before);
        e.font_loads.clear();

        e.font_names.push(Some("cmr10".into()));
        assert_eq!(e.runtime_digest(), before.runtime_digest);
        assert_ne!(e.value_state(), before);
        e.font_names.clear();

        e.font_cs_names.push(Some("tenrm".into()));
        assert_eq!(e.runtime_digest(), before.runtime_digest);
        assert_ne!(e.value_state(), before);
        e.font_cs_names.clear();

        e.math_fonts[0][0] = 1;
        assert_eq!(e.runtime_digest(), before.runtime_digest);
        assert_ne!(e.value_state(), before);
    }

    /// 第十刀迁移锁：\fontdimen/凸出量写入**不进指纹**（`runtime_digest` 不变）
    /// 但必被 ValueState 精确比较捕获（`value_state` ≠ before）。
    ///
    /// 双向防回退：写路径若退回逐项哈希 → 第一组断言红（性能回退不报错）；
    /// 字段若从比较面漏掉 → 第二组断言红（缓存错复用 = 正确性洞）。
    /// protrusions 段在第十刀前的 HEAD 上即红：该表当时**两处都不在**——
    /// 只改 \rpcode 的段被增量判定为「状态未变」，属预存盲区，本刀收口。
    #[test]
    fn fontdimens_and_protrusions_compared_exactly_outside_runtime_digest() {
        let mut e = Expander::new();
        let _ = e.run_source("\\fontdimen12\\nullfont=13pt");
        let before_fd = e.value_state();
        let digest_with_fd = e.runtime_digest();

        // \fontdimen 写入：指纹不变，精确比较面必变。
        let _ = e.run_source("\\fontdimen12\\nullfont=14pt");
        assert_eq!(
            e.runtime_digest(),
            digest_with_fd,
            "fontdimens 已迁出指纹（第十刀）——退回逐项哈希即性能回退"
        );
        assert_ne!(e.value_state(), before_fd, "fontdimens 必须留在比较面");

        // \rpcode 写入（此前比较面盲区）：同理。
        let before_pc = e.value_state();
        let _ = e.run_source("\\rpcode\\nullfont 97=50");
        assert_eq!(
            e.runtime_digest(),
            digest_with_fd,
            "protrusions 走精确比较面（第十刀）"
        );
        assert_ne!(e.value_state(), before_pc, "protrusions 写入必须被比较面看到");

        // 深比较兜底：内容等价的两份独立分配仍判等（Rc::ptr_eq 只是快路径，
        // 不是唯一判据——fork/restore 各自写回同值时不得误判失效）。
        let mut f = Expander::new();
        let _ = f.run_source("\\fontdimen12\\nullfont=13pt");
        let mut g = Expander::new();
        let _ = g.run_source("\\fontdimen12\\nullfont=13pt");
        assert_eq!(f.value_state().fontdimens, g.value_state().fontdimens);
    }

    /// 第十四刀迁移锁：`\mathcode`/`\delcode` 覆盖表迁入 `ValueState` 精确比较
    /// ——写入**不进指纹**（`runtime_digest` 不变，削掉逐项哈希 ~48µs/段），
    /// 但必被 `value_state` 精确比较看到（漏了即缓存错复用 = 正确性洞）。
    /// 另钉 CoW 语义：段边界捕获 = 引用计数共享（ptr_eq），写入经
    /// `Rc::make_mut` 隔离既有快照。
    #[test]
    fn mathcodes_delcodes_compared_exactly_outside_runtime_digest() {
        let mut e = Expander::new();
        let digest0 = e.runtime_digest();
        let before = e.value_state();

        // \mathcode 写入：指纹不变，精确比较面必变。
        let _ = e.run_source("\\mathcode`x=1234");
        assert_eq!(
            e.runtime_digest(),
            digest0,
            "mathcodes 已迁出指纹（第十四刀）——退回逐项哈希即性能回退"
        );
        let after_mc = e.value_state();
        assert_ne!(after_mc, before, "mathcodes 必须留在比较面");
        assert_eq!(after_mc.mathcodes.get(&u32::from('x')), Some(&1234));

        // \delcode 写入：同理（两张表同一迁移面，分别防回退）。
        let _ = e.run_source("\\delcode`y=4321");
        assert_eq!(
            e.runtime_digest(),
            digest0,
            "delcodes 已迁出指纹（第十四刀）"
        );
        let after_dc = e.value_state();
        assert_ne!(after_dc, after_mc, "delcodes 必须留在比较面");
        assert_eq!(after_dc.delcodes.get(&u32::from('y')), Some(&4321));

        // 捕获 = 引用计数共享：快照与活引擎指向同一张表（O(1) 捕获）。
        let snap = e.value_state();
        assert!(
            snap.mathcodes.shares_allocation(&after_dc.mathcodes),
            "捕获必须共享 mathcodes 分配（Rc::clone 而非深拷贝）"
        );

        // 写入走 Rc::make_mut：既有快照内容不被后续写改到（fork 隔离）。
        let _ = e.run_source("\\mathcode`x=2222");
        assert_eq!(
            snap.mathcodes.get(&u32::from('x')),
            Some(&1234),
            "写后快照必须保旧值（CoW 隔离）"
        );
        assert_eq!(e.mathcodes.get(&u32::from('x')), Some(&2222));

        // 深比较兜底：内容等价的两份独立分配仍判等（ptr_eq 只是快路径）。
        let mut f = Expander::new();
        let _ = f.run_source("\\mathcode`x=1234");
        let mut g = Expander::new();
        let _ = g.run_source("\\mathcode`x=1234");
        assert_eq!(f.value_state().mathcodes, g.value_state().mathcodes);
        assert_eq!(f.value_state().delcodes, g.value_state().delcodes);
    }

    /// 第十四刀 review 补锁（非阻塞建议）：`\delcode` 与 `\mathcode` 同表同语义
    /// ——共享/写后隔离不能只测 mathcodes，否则 delcodes 的 `make_mut` 缺失
    /// （例如误写成裸 `insert` 共享表）不会被抓到。
    #[test]
    fn delcodes_share_and_isolate_on_write_like_mathcodes() {
        let mut e = Expander::new();
        let _ = e.run_source("\\delcode`|=111");
        let snap = e.value_state();
        assert!(
            snap.delcodes.shares_allocation(&e.value_state().delcodes),
            "捕获必须共享 delcodes 分配（Rc::clone 而非深拷贝）"
        );
        let _ = e.run_source("\\delcode`|=222");
        assert_eq!(
            snap.delcodes.get(&u32::from('|')),
            Some(&111),
            "写后快照必须保旧 delcode（CoW 隔离）"
        );
        assert_eq!(e.delcodes.get(&u32::from('|')), Some(&222));
    }

    /// 第十四刀 review 补锁（非阻塞建议）：检查点**可重复还原**——同一
    /// `EngineCheckpoint` 还原两次、中间经活引擎写入（触发 `make_mut` 分离）
    /// 后再还原，仍必须回到捕获值。还原若归还了会被后续写污染的共享表，
    /// 这里必红。
    #[test]
    fn checkpoint_repeated_restore_keeps_mathcode_snapshot() {
        let mut e = Expander::new();
        let _ = e.run_source("\\mathcode`x=1234 \\delcode`y=4321");
        let cp = e.capture_checkpoint();
        // 第一次还原后改写（make_mut 应分离，cp 不受影响）。
        e.restore_checkpoint(&cp);
        let _ = e.run_source("\\mathcode`x=9999 \\delcode`y=8888");
        // 第二次还原必须回到捕获值。
        e.restore_checkpoint(&cp);
        assert_eq!(e.mathcodes.get(&u32::from('x')), Some(&1234));
        assert_eq!(e.delcodes.get(&u32::from('y')), Some(&4321));
        // 再次改写 + 第三次还原：cp 始终是权威旧值（未被前几次写污染）。
        let _ = e.run_source("\\mathcode`x=1");
        e.restore_checkpoint(&cp);
        assert_eq!(e.mathcodes.get(&u32::from('x')), Some(&1234));
    }

    /// 第十四刀量化探针（`#[ignore]`，手工跑）：`capture_checkpoint` 的段成本
    /// 是否与 `\mathcode` 表规模无关（迁出指纹前，每段要对全表逐项哈希）。
    /// `cargo test -p ntex-core --lib bench_capture_with_large_mathcodes -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_capture_with_large_mathcodes() {
        let time_capture = |entries: u32| -> f64 {
            let mut e = Expander::new();
            for c in 0..entries {
                e.mathcodes.insert(0x4E00 + c, 0x7100 + c % 16);
            }
            let n = 500;
            let t = std::time::Instant::now();
            for _ in 0..n {
                std::hint::black_box(e.capture_checkpoint());
            }
            t.elapsed().as_secs_f64() * 1e6 / f64::from(n)
        };
        let empty = time_capture(0);
        let large = time_capture(3000);
        println!("capture µs: 空表 {empty:.2} / 3000 条 mathcodes {large:.2}");
    }

    /// 运行源码（**双轨等价**）：字节码与解释器轨道各跑一次并断言输出一致，
    /// 返回字节码轨道结果。全部用例自动覆盖 M2 双轨验证。
    fn expand(src: &str) -> Result<String> {
        let bytecode = expand_track(src, true)?;
        let interp = expand_track(src, false)?;
        assert_eq!(bytecode, interp, "双轨输出不一致：{src}");
        Ok(bytecode)
    }

    /// 取字符串末尾 n 字符（调试用）。
    fn tail(s: &str, n: usize) -> String {
        s.chars().rev().take(n).collect::<String>().chars().rev().collect()
    }

    fn expand_track(src: &str, use_bytecode: bool) -> Result<String> {
        let mut e = if use_bytecode {
            Expander::new()
        } else {
            Expander::new_interpreter()
        };
        e.run_source(src)?;
        Ok(e.output()
            .iter()
            .map(|t| t.charcode().and_then(char::from_u32).unwrap_or('\u{FFFD}'))
            .collect())
    }

    /// M5 阶段六第十二刀回归锁：顶层 `\everypar` 反复赋值不得在 `save_stack`
    /// 留下条目。tex.web `eq_define`（L5992-5997）仅在 `cur_level > level_one`
    /// （组内）才 `eq_save`；顶层赋值直接替换、不压栈。此前缺此守卫时 LaTeX
    /// ltpara 段落钩子在顶层按段反复给 `\everypar` 赋值，每条都压一个 level=0
    /// 的 `EveryToks` 存档——`end_group` 只弹与组层同级条目，顶层存档永不回收，
    /// 存档表随段落数单调增长，`boundary_is_clean` 恒 false（增量复用被全量
    /// 禁用），且每文档泄漏 O(段落数) 条目。
    #[test]
    fn toplevel_everypar_assignment_does_not_leak_save_stack() {
        let mut e = Expander::new();
        for _ in 0..64 {
            e.run_source("\\everypar={}").unwrap();
        }
        assert!(
            e.boundary_is_clean(),
            "顶层 \\everypar 反复赋值后边界仍应干净（泄漏 = save_stack 残留 level=0 EveryToks 条目）"
        );
    }

    /// 上一条守卫只豁免**顶层**；组内赋值仍须存档并在 `end_group` 恢复
    /// （tex.web `eq_define` 的 `cur_level > level_one` 另一侧）。防止守卫写宽成
    /// 「永不存档」把组局部 `\everypar`（`\displ@y` 类用法）一并废掉。
    #[test]
    fn group_scoped_everypar_still_restores() {
        assert_eq!(
            expand("\\everypar={A}\\begingroup\\everypar={B}\\endgroup\\the\\everypar")
                .unwrap(),
            "A"
        );
    }

    /// 组内「局部 → 全局」赋值：出组保留全局值（tex.web `unsave` 的
    /// retaining 分支——`\global` 把 eqtb 层级打回 level_one，陈旧存档
    /// 不得覆盖）。GT（`tex` 差分，R1/R6）实测组内 `\global\everypar{C}`
    /// 出组后 `\the\everypar` = C，而非组前 A。
    #[test]
    fn group_global_everypar_is_retained_after_endgroup() {
        assert_eq!(
            expand(
                "\\everypar{A}\\begingroup\\everypar{B}\
                 \\global\\everypar{C}\\endgroup\\the\\everypar"
            )
            .unwrap(),
            "C"
        );
        // 全局赋值后再来一次局部赋值：组末逐层恢复，最终仍回到全局值 C
        //（GT R2=[C]）。
        assert_eq!(
            expand(
                "\\everypar{A}\\begingroup\\global\\everypar{C}\
                 \\everypar{D}\\endgroup\\the\\everypar"
            )
            .unwrap(),
            "C"
        );
    }

    /// `\globaldefs` 两臂对 `\every*` 同样生效：>0 隐式全局（出组保留）、
    /// <0 取消显式 `\global`（按局部恢复）。GT R3=[E] / R5=[A]。
    #[test]
    fn globaldefs_modulates_everypar_scope() {
        assert_eq!(
            expand(
                "\\everypar{A}\\begingroup\\globaldefs=1\
                 \\everypar{E}\\endgroup\\the\\everypar"
            )
            .unwrap(),
            "E"
        );
        assert_eq!(
            expand(
                "\\everypar{A}\\begingroup\\globaldefs=-1\
                 \\global\\everypar{F}\\endgroup\\the\\everypar"
            )
            .unwrap(),
            "A"
        );
    }

    /// `\output` 与 `\every*` 同为 eqtb toks 槽，retaining 规则一致：组内
    /// `\global\output{OC}` 出组后保留 OC（GT R4 实测，旧实现恢复成组前 OA）。
    #[test]
    fn global_output_is_retained_after_endgroup() {
        let out = expand(
            "\\output{OA}\\begingroup\\output{OB}\
             \\global\\output{OC}\\endgroup\\the\\output",
        )
        .unwrap();
        assert!(
            out.contains("OC") && !out.contains("OA"),
            "组内 \\global\\output 出组应保留 OC（实际 {out:?}）"
        );
    }

    // ─── 原语表三向一致性（枚举 ↔ builtins 注册表 ↔ from_u16 编号）─────────
    // 枚举与 from_u16 由 `define_primitives!` 宏生成；这两个测试锁死"新增原语
    // 必须在 builtins 注册、编号连续无空洞"的契约，防止三处再次脱节。

    /// `from_u16` 编号空间自 1 起连续无空洞，且与 `as_u16` 往返一致。
    #[test]
    fn primitive_numbering_contiguous() {
        let count = Primitive::ALL.len() as u16;
        for v in 1..=count {
            let p = Primitive::from_u16(v).unwrap_or_else(|| panic!("编号 {v} 无对应变体（空洞）"));
            assert_eq!(p.as_u16(), v, "from_u16({v}) 与 as_u16 往返不一致");
        }
        // 0 与越界值必须为 None（0 是 eqtb 槽的 Undefined 哨兵）
        assert!(Primitive::from_u16(0).is_none());
        assert!(Primitive::from_u16(count + 1).is_none());
    }

    /// `BUILTINS` 注册表覆盖全部变体、名字唯一；别名只允许出现在值侧
    /// （如 `\muexpr` → `Glueexpr`，故注册项数可多于变体数）。
    #[test]
    fn primitive_builtins_cover_enum() {
        let mut names: HashSet<&str> = HashSet::new();
        let mut seen: Vec<Primitive> = Vec::new();
        for (name, prim) in BUILTINS {
            assert!(names.insert(name), "内建名字重复：\\{name}");
            assert_eq!(
                Primitive::from_u16(prim.as_u16()),
                Some(prim),
                "内建 \\{name} 的编号不在枚举编号空间内"
            );
            if !seen.contains(&prim) {
                seen.push(prim);
            }
        }
        for p in Primitive::ALL {
            // Historical snapshot discriminant: \error is not an engine primitive.
            if *p != Primitive::Error {
                assert!(seen.contains(p), "变体 {p:?} 未注册内建名字");
            }
        }
        assert!(
            BUILTINS.len() + 1 >= Primitive::ALL.len(),
            "注册表少于变体数：{} < {}",
            BUILTINS.len(),
            Primitive::ALL.len()
        );
    }

    #[test]
    fn error_is_undefined_until_a_format_defines_it() {
        assert_eq!(expand("\\ifx\\error\\undefined T\\else F\\fi").unwrap(), "T");
        assert_eq!(expand("\\def\\error{X}\\error").unwrap(), "X");
    }

    #[test]
    fn bgroup_egroup_char_aliases_open_groups() {
        // \let\bgroup={ \let\egroup=}：等价于组定界字符
        assert_eq!(expand("\\let\\bgroup={\\let\\egroup=}\\bgroup a\\egroup").unwrap(), "a");
    }

    #[test]
    fn etrip_version_macro_idiom() {
        // etrip.tex 29-34 行：分隔参数 + \edef/\noexpand 宏重写 + \number
        let src = "\\def\\etripversion{2.6}\
                   \\let\\bgroup={\\let\\egroup=}\
                   \\def\\1.#1#2\\relax{\\bgroup\
                     \\edef\\1{\\egroup\
                       \\def\\noexpand\\2{\\number\\eTeXversion\\eTeXrevision}\
                       \\def\\noexpand\\1{\\number\\eTeXversion.#1}}\\1}\
                   \\expandafter\\1\\eTeXrevision\\relax\
                   \\message{(You are using e-TeX version/revision \\2)}\
                   \\ifx\\1\\etripversion\\message{(VERSION OK)}\\else\\message{(VERSION MISMATCH)}\\fi";
        let mut e = Expander::new();
        e.run_source(src).unwrap();
        assert_eq!(
            e.transcript(),
            "(You are using e-TeX version/revision 2.6)(VERSION OK)"
        );
    }

    #[test]
    fn trip_lines_1_to_19_parse() {
        // trip.tex 第 1-19 行（不含第 20 行 \badness）：验证 \outer/\xdef/\let 恢复后能继续
        let src = "\\immediate\\catcode`{=1\\endlinechar=13\
                   \\catcode`}=2\
                   \\catcode`$=3{\\catcode`$13\\gdef\\dol{$}}\
                   \\catcode`&=4\
                   \\let\\paR=\\par\
                   \\let\\%=\\relax\
                   \\outer\\xdef\\par{\\catcode`\\%14}\
                   \\let\\par=\\paR\\defaulthyphenchar=`-\\defaultskewchar=256\
                   \\ifx\\initex\\undefined\\def\\initex{}\
                   \\catcode`#=6\\catcode`U=\\catcode`#\
                   \\catcode`^=7\\catcode`|=8\
                   \\catcode`~=9\
                   \\catcode`*=10\
                   \\catcode`E=12\
                   \\catcode`\\@=15\
                   \\catcode`^^A=0008\
                   \\catcode`\\^^@=11\\fi\\relax";
        assert_eq!(expand(src).unwrap(), "");
    }

    #[test]
    fn expl3_v_variant_macro_value_via_expandafter_ifx() {
        // l3expan `\__exp_eval_register:N` 机制级复刻：`\ifx\noexpand#1#1` 判别
        // "宏还是寄存器"——宏 → `\use_i_ii:nnn` 去掉 `\the`（结果 `\exp_end: <宏>`，
        // 宏就地展开）；寄存器 → 保留 `\the`。修复前宏被误判为寄存器 →
        // `\the<宏>` 报 "You can't use \the with this"，`\str_if_eq_p:Vn` 全族
        // V 变体失效（expl3 sys/prop/bool 模块级联）。
        let src = concat!(
            "\\chardef\\Z=0 ",
            "\\def\\val{pdftex} ",
            "\\def\\useIIi#1#2#3{#1#2} ",
            "\\def\\evalreg#1{\\expandafter\\ifx\\noexpand#1#1\\ifx\\relax#1\\relax ERR\\fi",
            "\\else\\expandafter\\useIIi\\fi\\expandafter\\Z\\the#1} ",
            "\\edef\\tmp{\\evalreg\\val}\\tmp"
        );
        // 宏被就地展开（`\the` 已被摘除）；寄存器臂会报 "You can't use \the
        // with this"（unwrap 捕获）、判别失败会输出 ERR。
        let out = expand(src).unwrap();
        assert!(out.ends_with("pdftex"), "got {out:?}");
        assert!(!out.contains("ERR"), "got {out:?}");
    }

    #[test]
    fn trip_opening_line_parses() {
        // trip.tex 第 1 行原文：\immediate\catcode `{ = 1 \endlinechar=13
        assert_eq!(expand("\\immediate\\catcode`{=1\\endlinechar=13").unwrap(), "");
    }

    #[test]
    fn muskip_params_assign_and_the() {
        // etrip.tex 78-80 行：mu 胶量参数。tex.web scan_glue 的 mu 单位尾
        // （attach_fraction → done）后跟 scan_optional_space = get_x_token：
        // \the（可展开）在赋值提交**前**被就地展开，打印**赋值前**旧值——
        // 本引擎 INITEX 初表 mu 参数全 0 → "0.0mu"（pdfTeX GT gtf/gf.tex
        // 2026-09-14：plain 里 \thinmuskip=18mu\the\thinmuskip → 盒内
        // "3.0mu" = plain 的旧值 3mu，同一机制）。
        assert_eq!(
            expand("\\thinmuskip=18mu\\the\\thinmuskip").unwrap(),
            "0.0mu"
        );
        assert_eq!(
            expand("\\medmuskip=27mu plus 9mu minus 18mu\\the\\medmuskip").unwrap(),
            "0.0mu"
        );
        assert_eq!(
            expand("\\thickmuskip=36mu minus 7.5mu\\the\\thickmuskip").unwrap(),
            "0.0mu"
        );
    }

    #[test]
    fn muskip_register_and_muskipdef() {
        // \muskip 寄存器 + \muskipdef cs 绑定（fil/fill 无限单位属另一特性，此处用普通单位）
        // 两处 \the 都落在 mu 单位尾的 scan_optional_space（get_x_token）里被
        // 就地展开 → 打印赋值前旧值 "0.0mu"（pdfTeX GT：minus 形带尾空格才
        // 打印新值，见 muskip_order_repro 与 gtf/gf b23）。
        assert_eq!(
            expand("\\muskip5=2.5mu plus 1mu\\the\\muskip5").unwrap(),
            "0.0mu"
        );
        assert_eq!(
            expand("\\muskipdef\\M=7\\muskip\\M=3mu minus 2mu\\the\\muskip7").unwrap(),
            "0.0mu"
        );
        // 组作用域回滚
        assert_eq!(
            expand("\\muskip9=1mu{\\muskip9=9mu}\\the\\muskip9").unwrap(),
            "1.0mu"
        );
    }

    #[test]
    fn dimendef_cs_as_dimen_value() {
        // tex.web scan_dimen `<internal dimen>`：dimendef'd cs 作尺寸值，无需单位
        // （latex.ltx L532 `\boxmaxdepth=\maxdimen` 的最小复现）
        assert_eq!(
            expand("\\dimendef\\m=10 \\m=100pt \\hsize=\\m\\the\\hsize").unwrap(),
            "100.0pt"
        );
        // 值可负；前置 `-` 号与负值合成（tex.web `if cur_val<0` 翻转 negative）
        assert_eq!(
            expand("\\dimendef\\m=10 \\m=-3pt \\dimen20=-\\m\\the\\dimen20").unwrap(),
            "3.0pt"
        );
        // `<factor><internal dimen>`（乘子臂）不受影响：11×5pt
        assert_eq!(
            expand("\\dimendef\\m=10 \\m=5pt \\dimen21=11\\m \\the\\dimen21").unwrap(),
            "55.0pt"
        );
    }

    #[test]
    fn mathchardef_cs_as_dimen_number_factor() {
        // LaTeX 2025 定义 `\@M` 为 \mathchardef，NFSS 的
        // `\ifdim \dimen@<\@M\p@` 依赖其在 scan_dimen 的数字因子位等同
        // 内部整数；scan_int 早已支持，尺寸的 `<number><unit>` 路径也必须支持。
        assert_eq!(
            expand("\\mathchardef\\M=10000 \\ifdim 9999pt<\\M pt T\\else F\\fi").unwrap(),
            "T"
        );
    }

    #[test]
    fn dimension_units_are_case_insensitive_and_stop_at_unit_end() {
        // pdfTeX 对拍：每个比较均为真，单位后的正文不能被扫描吞掉。
        for unit in ["pt", "bp", "in", "cm", "mm", "pc", "cc", "dd", "sp"] {
            let src = format!(
                "\\dimen0=2{unit}\\dimen1=2{}X\\ifdim\\dimen0=\\dimen1 T\\else F\\fi",
                unit.to_ascii_uppercase()
            );
            assert_eq!(expand(&src).unwrap(), "XT", "{unit}");
        }
        assert_eq!(
            expand(
                r"\font\f=cmr10 \f\dimen0=1em\dimen1=1EM\relax\ifdim\dimen0=\dimen1 T\else F\fi"
            )
            .unwrap(),
            "T"
        );
    }

    #[test]
    fn dimen_unit_keyword_accepts_expanded_other_letter() {
        // tex.web scan_keyword compares cur_chr, regardless of catcode.
        // PGF's parser can supply the final 't' of "pt" through a macro whose
        // replacement token has catcode Other.
        assert_eq!(
            expand(
                "\\let\\c=\\catcode \\c116=12 \\def\\q{t}\\c116=11 \\dimen0=16.25082p\\q \\dimen1=16.25082pt \\ifdim\\dimen0=\\dimen1 T\\else F\\fi"
            )
            .unwrap(),
            "T"
        );
    }

    #[test]
    fn advance_register_arithmetic() {
        // etrip.tex 91 行惯用法：\count20=0 \advance\count20 1
        assert_eq!(
            expand("\\count20=0\\advance\\count20 1\\advance\\count20 1\\the\\count20").unwrap(),
            ""
        );
        // 负数增量
        assert_eq!(
            expand("\\count20=10\\advance\\count20 -3\\the\\count20").unwrap(),
            ""
        );
        // \countdef 绑定 + 内部整数参数
        assert_eq!(
            expand("\\countdef\\C=5\\count\\C=3\\advance\\C 4\\the\\count5").unwrap(),
            ""
        );
        assert_eq!(
            expand("\\tracingstats=1\\advance\\tracingstats 2\\the\\tracingstats").unwrap(),
            ""
        );
        // \dimen 与 \skip 增量
        assert_eq!(
            expand("\\dimen0=1pt\\advance\\dimen0 2.5pt\\the\\dimen0").unwrap(),
            "1.0pt"
        );
        assert_eq!(
            expand("\\skip0=1pt plus 2pt\\advance\\skip0 3pt plus 1pt\\the\\skip0").unwrap(),
            // stretch 尾 scan_optional_space（get_x_token）就地展开 \the → 打印
            // 增量前旧值（pdfTeX GT gtf/gf b25 同值）
            "1.0pt plus 2.0pt"
        );
    }

    #[test]
    fn advance_target_csname_constructed() {
        // latex.ltx l.13368（\new@symbolfont 的 \version@elt）：
        //   `\global\advance\csname c@\expandafter\@gobble\string##1\endcsname\@ne`
        // 目标由 \csname 就地构造。tex.web do_register_command 的目标扫描是
        // get_x_token：可展开原语（\csname/\the/\number…）就地展开后重判。
        // 修复前 `\csname` 本身被当目标 → fontmath.ltx l.59
        // `\DeclareSymbolFont{operators}{OT1}{cmr}{m}{n}` 墙。
        // （数字后的 `\relax` 是终结哨兵：否则终结位 get_x_token 展开出
        // 数字 token 会被十进制循环吸收，重演 `\the\count0` 被吞形态。）
        assert_eq!(
            expand(
                "\\catcode`\\@=11 \\countdef\\c@mv@normal=20 \\c@mv@normal=3 \
                 \\advance\\csname c@mv@normal\\endcsname 4 \\relax\\number\\c@mv@normal"
            )
            .unwrap(),
            "7"
        );
        // \let 别名 → 可展开原语（跟随到目标再重判）
        assert_eq!(
            expand(
                "\\let\\cnt=\\csname \\countdef\\mycount=7 \\count7=1 \
                 \\advance\\cnt mycount\\endcsname 2 \\relax\\number\\count7"
            )
            .unwrap(),
            "3"
        );
    }

    #[test]
    fn multiply_divide_register_arithmetic() {
        // ETRIP 惯用法：\multiply/\divide 带可选 by 关键字
        assert_eq!(
            expand("\\count20=5\\multiply\\count20 by3\\the\\count20").unwrap(),
            ""
        );
        assert_eq!(
            expand("\\count20=15\\divide\\count20 2\\the\\count20").unwrap(),
            ""
        );
        // \countdef 绑定 + 负数 + 除以 0（TeX：保持不变）
        assert_eq!(
            expand("\\countdef\\C=5\\count\\C=-4\\multiply\\C 2\\the\\count5").unwrap(),
            ""
        );
        assert_eq!(
            expand("\\count20=7\\divide\\count20 0\\the\\count20").unwrap(),
            ""
        );
        // \dimen 与 \skip 标量乘
        assert_eq!(
            expand("\\dimen0=1.5pt\\multiply\\dimen0 2\\the\\dimen0").unwrap(),
            ".5pt"
        );
        assert_eq!(
            expand("\\skip0=2pt plus 3pt\\multiply\\skip0 2\\the\\skip0").unwrap(),
            // 乘数数字循环 get_x_token 就地展开 \the："2.0pt plus 3.0pt" 的首个
            // "2" 折入乘数（2→21）且不排版，余下字符照排（pdfTeX GT gtf/gf b26 同值）
            ".0pt plus 3.0pt"
        );
        // 内部整数参数
        assert_eq!(
            expand("\\tracingstats=3\\multiply\\tracingstats 2\\the\\tracingstats").unwrap(),
            ""
        );
    }

    #[test]
    fn advance_param_page_arithmetic() {
        // G3（tex.web do_register_command）：page 参数是 \advance 合法目标
        // （survey §2.3 的独立引擎缺口；plain letterformat.tex 死点形态）
        assert_eq!(
            expand("\\hsize=100pt\\advance\\hsize by 10pt\\the\\hsize").unwrap(),
            "100.0pt"
        );
        // \vsize 同通道；负号紧贴 by（无空格）
        assert_eq!(
            expand("\\vsize=100pt\\voffset=24pt\\advance\\vsize by-\\voffset\\the\\vsize").unwrap(),
            "76.0pt"
        );
        // 内部量做增量（\parindent → \hsize）
        assert_eq!(
            expand("\\parindent=10pt\\hsize=100pt\\advance\\hsize by\\parindent\\the\\hsize").unwrap(),
            "110.0pt"
        );
        // 胶参数：逐分量加
        assert_eq!(
            expand("\\baselineskip=12pt plus 2pt\\advance\\baselineskip 3pt\\the\\baselineskip")
                .unwrap(),
            // 增量尾 scan_optional_space 展开内部 \the → 打印增量前旧值
            // （pdfTeX GT gtf/gf b27 同值）
            "12.0pt plus 2.0pt"
        );
        // 整数参数
        assert_eq!(
            expand("\\tolerance=100\\advance\\tolerance 100\\the\\tolerance").unwrap(),
            ""
        );
        // 组作用域：组内增量出组恢复（走 assign_param 的 save 通道）
        assert_eq!(
            expand("\\hsize=100pt{\\advance\\hsize by10pt}\\the\\hsize").unwrap(),
            "100.0pt"
        );
        // mu 胶参数（muskip 0/1/2 槽）
        assert_eq!(
            expand("\\thinmuskip=3mu\\advance\\thinmuskip by 1mu\\the\\thinmuskip").unwrap(),
            // 增量尾 mu 单位尾 scan_optional_space（get_x_token）就地展开 \the →
            // 打印增量前旧值（INITEX 3mu）。（旧值 "3.0m-0.27779u" 是盒内容
            // GT 通道 kern 残留；pdfTeX 机制同款 gtf/gf b27/b28 族）
            "3.0mu"
        );
    }

    #[test]
    fn multiply_divide_param_arithmetic() {
        // G3：乘除同通道（tex.web do_register_command 同一目标集合）
        assert_eq!(
            expand("\\hsize=100pt\\multiply\\hsize by2\\divide\\hsize by4\\the\\hsize").unwrap(),
            ".0pt"
        );
        // 寄存器路径不受影响（回归钉：by 关键字形态）
        assert_eq!(
            expand("\\count0=5\\advance\\count0 by1\\the\\count0").unwrap(),
            ""
        );
    }

    #[test]
    fn current_if_readonly_ints() {
        // 无条件：level 0 / type 0 / branch 0
        assert_eq!(
            expand("\\number\\currentiflevel\\number\\currentiftype\\number\\currentifbranch").unwrap(),
            "000"
        );
        // \iftrue 内：level 1、type 15、branch +1
        assert_eq!(
            expand("\\iftrue\\number\\currentiflevel\\number\\currentiftype\\number\\currentifbranch\\fi").unwrap(),
            "1151"
        );
        // \iffalse\else 内：branch -1
        assert_eq!(
            expand("\\iffalse\\else\\number\\currentifbranch\\fi").unwrap(),
            "-1"
        );
        // \unless 取反类型码（\unless\iftrue → type -15）
        assert_eq!(
            expand("\\unless\\iftrue\\else\\number\\currentiftype\\fi").unwrap(),
            "-15"
        );
    }

    #[test]
    fn dimen_fraction_rounds_to_nearest_sp() {
        // pdfTeX 实测：3.6pt→235930、0.0001pt→7（四舍五入，非截断）
        assert_eq!(
            expand("\\dimen0=3.6pt\\count0=\\dimen0\\the\\count0").unwrap(),
            ""
        );
        assert_eq!(
            expand("\\dimen0=.0001pt\\count0=\\dimen0\\the\\count0").unwrap(),
            ""
        );
    }

    /// em/ex 内部单位（tex.web scan_dimen）：em = quad(cur_font)（fontdimen 6）、
    /// ex = x_height(cur_font)（fontdimen 5）。修复前 em/ex 不在单位表，
    /// `1.5em` 的 "em" 字母会泄漏回排版流（demo 列表 "emem" 字面字符 bug）。
    #[test]
    fn dimen_em_ex_internal_units() {
        let run = |src: &str| -> Result<String> {
            let mut e = Expander::new();
            e.set_font_loader(Box::new(MockLoader::default()));
            e.run_source(src)?;
            Ok(e.output()
                .iter()
                .map(|t| t.charcode().and_then(char::from_u32).unwrap_or('\u{FFFD}'))
                .collect())
        };
        // tex.web scan_dimen 的 em/ex 单位臂：scan_keyword("em") 命中后接
        // scan_eight_bit_int 取**字号**——后续的 `\count0` 被当作字号吸收
        // （\count 内部量 → 0 号字体），`=` 等残留触发 Missing number → 盒空。
        // （pdfTeX GT gtf/gf b20：盒空 + "Missing number, treated as zero"；
        // 简报期"983040"是把 em 当 pt 误解的产物）
        assert_eq!(
            run("\\dimen0=1.5em\\count0=\\dimen0\\the\\count0").unwrap(),
            ""
        );
        // 1ex = 4.3pt = 281744sp。\the\count0 落在 `\dimen0` 的下标数字循环里
        // 被就地展开：count0 旧值首字符 "0" 折入下标（下标不变）、其余字符照排
        // 为空——pdfTeX GT（tf/tg FOLD=[0]、ta box20/box21 盒空）同族；
        // 赋值实际落入下标折入后的 \dimen0=281744，此处只锁字符流。
        assert_eq!(
            run("\\dimen0=1ex\\count0=\\dimen0\\the\\count0").unwrap(),
            ""
        );
        // 无字体加载器 → 参数缺失按 0 计，"ex" 同样不泄漏
        assert_eq!(
            expand("\\dimen0=1ex\\count0=\\dimen0\\the\\count0").unwrap(),
            ""
        );
    }

    /// `cur_font` 随组保存/恢复（tex.web `cur_font_loc` **是 eqtb 字**：
    /// `set_font` 走 `define(cur_font_loc,…)`，组结束回滚）。
    ///
    /// 现场（2026-09-25）：`\LaTeX` 徽标里 `{\sbox\z@ T\vbox…\fontsize\sf@size\z@
    /// \selectfont A…}` 的内层组把 cur_font 设成 cmr8/7 后不收口，第二个徽标起的
    /// `\kern-.36em`/`\kern-.1667em`/`\lower.5ex` 全按内层字体的 quad/x-height
    /// 算 → A/E 位置错、行宽偏。oracle（tex/plain 同名探针）：`\tenrm` 下
    /// `1em`=10.0pt、`{\sevenrm 1em}`=7.97pt、**出组后必须回到 10.0pt**。
    #[test]
    fn cur_font_is_saved_and_restored_by_groups() {
        /// 两个"字体"给可区分的 quad(6)/x_height(5)：首次 load = 10pt 档，之后 = 7pt 档。
        #[derive(Debug, Default)]
        struct TwoSizes {
            loaded: bool,
        }
        impl FontLoader for TwoSizes {
            fn load(&mut self, _name: &str, _at: Option<i64>, _scaled: Option<i64>) -> Result<u32> {
                if self.loaded {
                    Ok(2)
                } else {
                    self.loaded = true;
                    Ok(1)
                }
            }

            fn font_param(&mut self, font: u32, param: usize) -> Option<i64> {
                match (font, param) {
                    (1, 6) => Some(655_360), // 10pt quad
                    (1, 5) => Some(282_168), // 10pt x_height
                    (2, 6) => Some(522_470), // 7pt quad
                    (2, 5) => Some(197_518), // 7pt x_height
                    _ => None,
                }
            }
        }

        let mut e = Expander::new();
        e.set_font_loader(Box::new(TwoSizes::default()));
        e.run_source(
            "\\font\\tenrm=cmr10 \\font\\sevenrm=cmr7 \\tenrm\
             \\message{out=\\the\\dimexpr1em\\relax}\
             {\\sevenrm\\message{in=\\the\\dimexpr1em\\relax}}\
             \\message{after=\\the\\dimexpr1em\\relax}",
        )
        .unwrap();
        let t = e.transcript();
        assert!(t.contains("out=10.0pt"), "外层 em 应为 10pt：{t}");
        assert!(t.contains("in=7.97"), "组内换字体后 em 应取内层 quad：{t}");
        assert!(
            t.contains("after=10.0pt"),
            "出组后 em 必须回到外层字体（cur_font 组回滚）：{t}"
        );
    }

        #[test]
        fn fam_assign_and_the() {
            // \fam 是 misc[46]；注意 tex.web scan_int 的数字续位怪癖：
            // `\fam0\the\fam` 里 \the 的展开值会被并入前一数字，须用
            // `\relax` 隔开再读回。
            assert_eq!(expand("\\fam0\\relax \\the\\fam").unwrap(), "0");
            assert_eq!(expand("\\the\\fam").unwrap(), "-1");
        }
    #[test]
    fn internal_int_params_assign_and_the() {
        // \defaulthyphenchar=`- 与 \defaultskewchar=256；\the 读回
        assert_eq!(
            expand("\\defaulthyphenchar=`-\\the\\defaulthyphenchar").unwrap(),
            "45"
        );
        assert_eq!(
            expand("\\defaultskewchar=256\\the\\defaultskewchar").unwrap(),
            "-1"
        );
        assert_eq!(
            expand("\\newlinechar=13\\the\\newlinechar").unwrap(),
            "-1"
        );
    }

    #[test]
    fn badness_internal_int() {
        // trip.tex 第 20 行：\catcode `\^^? = \badness（无盒子时 badness = 0）
        assert_eq!(
            expand("\\catcode`\\^^?=\\badness\\ifnum\\catcode`\\^^?=0 yes\\else no\\fi").unwrap(),
            "yes"
        );
        assert_eq!(expand("\\the\\badness").unwrap(), "0");
    }

    #[test]
    fn mathchardef_cs_is_internal_integer_for_param_assign() {
        // latex.ltx L328 `\mathchardef\@M=10000`；longtable `\LT@start` 的
        // `\vbadness\@M` 依赖 mathchardef cs 充当 internal integer（tex.web
        // scan_int）。漏认时赋值静默 no-op、`\@M` 回流被当数学字符排版——
        // 垂直模式起段进 hmode，后续 `\MakeLinkTarget` 走 hmode 分支 `\smash{}`
        // 清掉 box 0（longtable 数据行整块蒸发）。修复后值落 eqtb 且无泄漏字符。
        assert_eq!(
            expand("\\mathchardef\\mychar=10000\\vbadness\\mychar\\the\\vbadness").unwrap(),
            "10000"
        );
        // \let 别名同样要追链（deref_alias_chain）后按 internal integer 认。
        assert_eq!(
            expand(
                "\\mathchardef\\mychar=10000\\let\\myalias\\mychar\\hbadness\\myalias\\the\\hbadness"
            )
            .unwrap(),
            "10000"
        );
        // 值被吸收后不得有泄漏 token 起段：赋值后仍处垂直模式。
        assert_eq!(
            expand("\\mathchardef\\mychar=10000\\vbadness\\mychar\\ifvmode v\\else h\\fi").unwrap(),
            "v"
        );
    }

    #[test]
    fn fontdimen_assignment_and_the() {
        // trip.tex 第 21 行：\fontdimen12\nullfont=13pt。单位尾
        // scan_optional_space（get_x_token）就地展开 \the → 打印赋值前旧值
        // 0.0pt（pdfTeX GT gtf/gf b35 同值；pdfTeX 另报 nullfont 只有 7 个
        // fontdimen 参数，属字体数据差非机制差）
        assert_eq!(
            expand("\\fontdimen12\\nullfont=13pt\\the\\fontdimen12\\nullfont").unwrap(),
            "0.0pt"
        );
        // tex.web：字体参数赋值**恒全局**，组内赋值不回滚（pdfTeX GT
        // 2026-09-15 ia2 探针：[in:100][out:100][in-fd:14.0pt][out-fd:14.0pt]；
        // 旧期望 13.0pt 是把局部作用域钉进了门禁）。l3intarray pdftex 回退分支
        // 把 intarray 模拟成字体，expl3 codepoint 装载在组内 finalize 依赖此语义。
        assert_eq!(
            expand(
                "\\fontdimen12\\nullfont=13pt{\\fontdimen12\\nullfont=7pt}\\the\\fontdimen12\\nullfont"
            )
            .unwrap(),
            "7.0pt"
        );
        // \global 前缀冗余但允许（消费旗标不泄漏）
        assert_eq!(
            expand("{\\global\\fontdimen12\\nullfont=7pt}\\the\\fontdimen12\\nullfont").unwrap(),
            "7.0pt"
        );
        // 无覆盖默认 0
        assert_eq!(expand("\\the\\fontdimen1\\nullfont").unwrap(), "0.0pt");
        // 尺寸上下文读取：\dimen0=\fontdimen12\nullfont
        assert_eq!(
            expand("\\fontdimen12\\nullfont=13pt\\dimen0=\\fontdimen12\\nullfont\\the\\dimen0").unwrap(),
            "13.0pt"
        );
    }

    #[test]
    fn message_show_transcribe() {
        // \message：不换行、可拼接
        let mut e = Expander::new();
        e.run_source("\\message{Hello}\\message{ world}").unwrap();
        assert_eq!(e.transcript(), "Hello world");
        // \message 参数展开宏（控制词后空格被吞）
        let mut e = Expander::new();
        e.run_source("\\def\\x{42}\\message{a\\x b}").unwrap();
        assert_eq!(e.transcript(), "a42b");
        // \message 的宏参数替换（ETRIP \def\stop#1{\message{... #1!}} 模式）
        let mut e = Expander::new();
        e.run_source("\\def\\stop#1{\\message{Emergency stop: #1!}}\\stop{x}")
            .unwrap();
        assert_eq!(e.transcript(), "Emergency stop: x!");
        // \show：meaning 行（带换行）
        let mut e = Expander::new();
        e.run_source("\\show\\relax").unwrap();
        assert_eq!(e.transcript(), "> \\relax=\\relax.\n");
        // \show 未定义
        let mut e = Expander::new();
        e.run_source("\\show\\undefinedcs").unwrap();
        assert_eq!(e.transcript(), "> \\undefinedcs=undefined.\n");
        // \showthe：内部量值
        let mut e = Expander::new();
        e.run_source("\\count0=5\\showthe\\count0").unwrap();
        assert_eq!(e.transcript(), "> \\count=5.\n");
        // \write16：写终端（带换行）；非 immediate 延迟写无 shipout 时不落转录
        //（tex.web：whatsit 在 shipout 才 out_what），故此处用 \immediate
        let mut e = Expander::new();
        e.run_source("\\immediate\\write16{hi}").unwrap();
        assert_eq!(e.transcript(), "hi\n");
    }

    #[test]
    fn active_char_can_be_defined() {
        let src = "\\def~{TILDE}\\def\\x{a~b}\\x";
        assert_eq!(expand(src).unwrap(), "aTILDEb");
    }

    #[test]
    fn undefined_control_sequence_reports_and_recovers() {
        // TeX 错误恢复：未定义 cs 报 "! Undefined control sequence." 并当 \relax 继续
        let mut e = Expander::new();
        e.run_source("\\def\\foo{Hi}\\bar x").unwrap();
        assert!(e.transcript().contains("! Undefined control sequence."));
        assert_eq!(
            e.output()
                .iter()
                .map(|t| t.charcode().and_then(char::from_u32).unwrap_or('?'))
                .collect::<String>(),
            "x"
        );
    }

    #[test]
    fn end_stops_processing() {
        // \end 后内容不再处理
        assert_eq!(
            expand("\\def\\foo{Hi}\\foo\\end\\def\\bar{Bad}\\bar").unwrap(),
            "Hi"
        );
    }

    #[test]
    fn countdef_bad_register_code_recovers() {
        // ETRIP L970 稀疏数组：\countdef\1=-1/32768 → "Bad register code" 恢复
        // （不定义、继续），合法值 0/32767 正常绑定。
        let mut e = Expander::new();
        e.set_sink(Box::new(VecSink::default()));
        e.run_source(
            "\\countdef\\1=-1 \\countdef\\1=32768 \\countdef\\1=0 \\countdef\\1=32767 \\relax",
        )
        .unwrap();
        let sink = e.take_sink();
        let mut sink = sink;
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        // read-again 错误块（对齐 etrip.log l.970 参考块）：! 消息 / <to be
        // read again> + token（宏体 #1 再出现的 \countdef）/ l.N 两行光标 /
        // help 2 行 / 空行。
        assert_eq!(
            sink.transcript,
            r#"! Bad register code (-1).
<to be read again> 
                   \countdef
l.1 \countdef\1=-1 \countdef
                            \1=32768 \countdef\1=0 \countdef\1=32767 \relax
A register number must be between 0 and 32767.
I changed this one to zero.

! Bad register code (32768).
<to be read again> 
                   \countdef
l.1 ...ountdef\1=32768 \countdef
                                \1=0 \countdef\1=32767 \relax
A register number must be between 0 and 32767.
I changed this one to zero.

"#,
            "转录：{:?}",
            sink.transcript
        );
        // 越界不改变绑定；合法绑定 \1=count32767 可用
        assert_eq!(
            expand("\\countdef\\1=32767 \\count32767=42 \\the\\1").unwrap(),
            "42"
        );
    }

    #[test]
    fn chardef_texweb_semantics() {
        // 数字后必须带终结空格：tex.web 十进制数字循环以 get_x_token 出环，
        // 无空格时 `\the` 形态就地续数（12*10+v，§445；裸内部量如 `\count5`
        // 则 back_input 不续——pdfTeX GT th6 探针 2026-09-15：
        // `\count0=12\count5\relax` → [bare:12]、`\count0=12\the\count6\relax`
        // → [the-form:120]）。`\chardef\gX=12\the\gX` 更报
        // "You can't use `\relax' after \the."（\gX 此刻是临时 \relax 绑定被
        // \the 扫到当 0 用）→ \gX=120，两引擎一致（th4/th5）。
        assert_eq!(
            expand("\\chardef\\gX=12\\the\\count0\\relax\\the\\gX").unwrap(),
            "120"
        );
        // tex.web scan_char_def 语义钉（pdfTeX GT cd1 探针 2026-09-15：
        // `\chardef\gX=12 \message{[\the\gX]}` → [12]；右端 <number> 走
        // scan_int 展开宏取数：`\def\tl{5}\chardef\gY=\tl\relax` → [5]，
        // 且 \tl 不被展开进绑定（绑定的是字符码 5，不是 token 列表））。
        assert_eq!(expand("\\chardef\\gX=12 \\the\\gX").unwrap(), "12");
        assert_eq!(
            expand("\\def\\tl{5}\\chardef\\gX=\\tl\\relax\\the\\gX").unwrap(),
            "5"
        );
        // \if 不透视 char_given：绑定 cs 是不可展开的 cs token，与字符 token
        // 比较为假（tex.web §520 if_test 只认 letter/other_char；pdfTeX GT
        // th8 探针 2026-09-15：\chardef\gB=66 \if\gB B → [cmpB:no]、
        // \if\gB A → [cmpA:no]，两引擎一致）
        assert_eq!(
            expand("\\chardef\\gB=66 \\if\\gB B yes\\else no\\fi").unwrap(),
            "no"
        );
        assert_eq!(
            expand("\\chardef\\gB=66 \\ifx\\gB\\relax yes\\else no\\fi").unwrap(),
            "no"
        );
        // meaning：tex.web print_cmd_chr char_given 臂 → \char"<十六进制>
        // （pdfTeX GT ia4 探针：\chardef\y=123 \meaning\y → `\char"7B`；
        // 旧实现按字符 catcode 印 "the character {"）
        assert_eq!(
            expand("\\chardef\\y=123 \\meaning\\y").unwrap(),
            "\\char\"7B"
        );
    }

    #[test]
    fn chardef_global_group_scope() {
        // tex.web eqtb 层级：\global\chardef 组内绑定不随组回滚（pdfTeX GT
        // cd2 探针 2026-09-15：[in:the character A][out:the character A]
        // [the:65]）。旧实现 shorthand_def 的临时 \relax 绑定消费了 \global
        // 旗标、最终绑定落局部——出组回滚成 \relax，expl3
        // \g__codepoint_data_ior 系 chardef 全失流 → 第八刀 \??? 死循环主根因。
        assert_eq!(
            expand("\\begingroup\\global\\chardef\\gX=65 \\endgroup\\the\\gX").unwrap(),
            "65"
        );
        // 组内局部 chardef 出组回滚（cs 回到未定义 ≡ \relax 含义）
        assert_eq!(
            expand(
                "\\begingroup\\chardef\\gY=66 \\endgroup\\expandafter\\ifx\\csname gY\\endcsname\\relax rolled\\else alive\\fi"
            )
            .unwrap(),
            "rolled"
        );
        // 组内局部绑定组内可见
        assert_eq!(
            expand("\\begingroup\\chardef\\gZ=66 \\the\\gZ\\endgroup").unwrap(),
            "66"
        );
        // \global 旗标被消费不泄漏：其后的赋值仍按局部处理
        assert_eq!(
            expand("\\begingroup\\global\\chardef\\gX=1 \\count0=7 \\endgroup\\the\\count0")
                .unwrap(),
            "0"
        );
    }

    #[test]
    fn marks_bad_register_code_recovers() {
        // ETRIP L208 `\marks-1{-1}\marks32768{32768}`：e-TeX marks class 走
        // register-code 语义——越界报 "! Bad register code (N)."（read-again
        // token 为数字后下一 token `{`）+ help 2 行，钳 0 后继续收集 general text
        // （对齐参考 etrip.log l.153-167；此前整块缺失——处理器未做范围检查）。
        let mut e = Expander::new();
        e.set_sink(Box::new(VecSink::default()));
        e.run_source("\\marks-1{-1}\\marks32768{32768}\\marks0{ok}\\marks32767{z} ")
            .unwrap();
        let sink = e.take_sink();
        let mut sink = sink;
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        // 错误块含 ! 消息 / read-again { / l.N 两行 / help 2 行
        assert!(
            sink.transcript.contains(
                "! Bad register code (-1).\n<to be read again> \n                   {\n"
            ),
            "转录：{:?}",
            sink.transcript
        );
        assert!(
            sink.transcript.contains("A register number must be between 0 and 32767.\nI changed this one to zero.\n"),
            "转录：{:?}",
            sink.transcript
        );
        assert!(
            sink.transcript.contains("! Bad register code (32768)."),
            "转录：{:?}",
            sink.transcript
        );
        // 越界次数恰为 2（非法值钳 0，合法 0/32767 不报错），恢复后继续执行不 panic
        assert_eq!(
            sink.transcript.matches("! Bad register code").count(),
            2,
            "转录：{:?}",
            sink.transcript
        );
    }

    #[test]
    fn trip_full_standard_primitives_22() {
        // TRIP 补全批次：tex.web 标准原语 22 个的赋值/查询/展开
        // 日期时间（int 参数四件套）
        assert_eq!(expand("\\year=2026\\the\\year").unwrap(), "");
        assert_eq!(expand("\\day=28\\month=8\\time=1200\\the\\day\\the\\month\\the\\time").unwrap(), "");
        // 参数类
        assert_eq!(expand("\\brokenpenalty=77\\the\\brokenpenalty").unwrap(), "");
        assert_eq!(expand("\\exhyphenpenalty=55\\the\\exhyphenpenalty").unwrap(), "");
        assert_eq!(expand("\\tracingpages=1\\the\\tracingpages").unwrap(), "");
        // marks TeX 版（class 0，与 eTeX 版同源）
        assert_eq!(expand("\\topmark\\firstmark\\botmark").unwrap(), "");
        // \skewchar 字体参数（仿 \hyphenchar）
        assert_eq!(expand("\\the\\skewchar\\nullfont").unwrap(), "-1");
        // 只读内部量（无排版状态返回 0）
        assert_eq!(expand("\\the\\displaywidth\\the\\pagedepth").unwrap(), "0.0pt0.0pt");
        // \nullfont 是合法字体标识符（scan_font_ident 接受）
        assert_eq!(expand("\\the\\fontdimen1\\nullfont").unwrap(), "0.0pt");
        // \everydisplay toks 参数
        assert_eq!(
            expand("\\everydisplay={X}\\the\\everydisplay").unwrap(),
            "X"
        );
    }

    #[test]
    fn muskip_order_repro() {
        // etrip.tex L947-948：\muskip5=\gluetomu\skip5 后 \mutoglue\muskip5 应保留胶水阶
        // 注意 \skip5 后必须有空格：无空格时 \ifnum 在 \skip5 寄存器下标扫描中即被
        // 就地求值（tex.web scan_int 的 get_x_token 展开条件；本刀补的十进制循环
        // 条件臂同款）——此刻 \muskip5 尚未赋值（默认 0）→ 恒取 F 分支，非本测试
        // 意图。空格终止数字扫描、赋值完成后主循环才处理 \ifnum（同 etrip 真宏场景）。
        let src = "\\skip5=1ptminus0fil\\muskip5=\\gluetomu\\skip5 \\ifnum\\glueshrinkorder\\mutoglue\\muskip5=1 T\\else F\\fi";
        assert_eq!(expand(src).unwrap(), "T");
        // etrip.tex L948 完整宏场景：\100pt10pt\mutoglue\muskip5
        let src3 = "\\def\\1#1#2pt#3#4pt#5 {\\ifnum\\glueshrinkorder#5=#3 T\\else F\\fi}\\skip5=1ptminus0fil\\muskip5=\\gluetomu\\skip5\\100pt10pt\\mutoglue\\muskip5 ";
        // pdftex GT（/tmp/gt7/cases/m6.log 盒内容）：#3 实参 = 0（\100pt10pt
        // 拆出 #3="0"），shrinkorder(fil)=1 ≠ 0 → F 分支。旧期望 "T" 是
        // 盒内容 GT 通道污染前的手推值。
        assert_eq!(expand(src3).unwrap(), "F");
    }

    #[test]
    fn mutoglue_negative_chain_keeps_all_components() {
        // etrip.tex L906-915（mutoglue/gluetomu 段）语义锁：负号链取负**整个胶水**、
        // 嵌套 \mutoglue/\gluetomu 各自处理参数符号、stretch/shrink 及 fil 阶保留。
        // 2026-09-03 修复前：负号只作用于宽度（stretch/shrink/阶全丢，
        // `\skip3=-\mutoglue\muskip1` 输出 "-1.0pt" 而非 "-1.0pt plus 2.0pt minus 3.0fil"）。
        // 参考：fixtures/etrip/etrip.log L2721-2774（{into ...} 行逐值一致）。
        let pre = r"\skip1=-\mutoglue-\gluetomu9pt\relax";
        assert_eq!(expand(&format!("{pre}\\the\\skip1")).unwrap(), "9.0pt");
        let pre = r"\muskip1=-\gluetomu-\mutoglue9mu\relax";
        assert_eq!(expand(&format!("{pre}\\the\\muskip1")).unwrap(), "9.0mu");
        // L910-915 赋值链 + 负号引用寄存器（三分量取负、阶保留）
        let src = r"\muskip1=\gluetomu1ptplus-2ptminus-3fil\relax\skip3=-\mutoglue\muskip1\relax\the\skip3";
        assert_eq!(
            expand(src).unwrap(),
            "-1.0pt plus 2.0pt minus 3.0fil",
            "\\skip3=-\\mutoglue\\muskip1：负号应作用于整个胶水"
        );
        let src = r"\skip1=\mutoglue1muplus-2muminus-3fil\relax\muskip3=-\gluetomu\skip1\relax\the\muskip3";
        assert_eq!(
            expand(src).unwrap(),
            "-1.0mu plus 2.0mu minus 3.0fil",
            "\\muskip3=-\\gluetomu\\skip1 对称链"
        );
        // 负号在前导量后（\mutoglue-\muskip2）：-\muskip2 取负后 mutoglue 1:1
        let src = r"\muskip2=-4mu plus 5fill minus 6filll\relax\skip4=\mutoglue-\muskip2\relax\the\skip4";
        assert_eq!(
            expand(src).unwrap(),
            "4.0pt plus -5.0fill minus -6.0filll",
            "\\skip4=\\mutoglue-\\muskip2：内层负号由参数扫描处理"
        );
    }

    #[test]
    fn mutoglue_bare_use_reports_mode_error_without_swallowing_input() {
        // etrip.tex L905：裸 \mutoglue \gluetomu（垂直模式）→ 报 "You can't use..."
        // 且**不扫描参数**（2026-09-03 修复前直接 scan_glue_mu 吞掉后续输入，
        // 污染下一行 `\skip1=-\mutoglue-\gluetomu9pt`，使其结果 0.0pt）。
        let mut e = Expander::new();
        e.set_sink(Box::new(VecSink::default()));
        e.run_source(
            r"\mutoglue \gluetomu\skip1=-\mutoglue-\gluetomu9pt\relax\the\skip1",
        )
        .unwrap();
        let mut sink = e.take_sink();
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        // 独立 Expander 无排版模式（mode 名为 "no mode"）——只断言消息前缀与恢复语义
        let t = sink.transcript.clone();
        assert!(
            t.contains("You can't use `\\mutoglue' in ")
                && t.contains("You can't use `\\gluetomu' in "),
            "裸用应报两个模式错：{t:?}"
        );
        let out: String = sink
            .tokens
            .iter()
            .filter_map(|t| t.charcode().and_then(char::from_u32))
            .collect();
        assert_eq!(
            out, "9.0pt",
            "报错后后续赋值应正常执行（不被吞参）而非输出垃圾"
        );
    }

    #[test]
    fn parshape_is_group_scoped_and_global_is_retained() {
        let pre = "\\parshape 1 0pt 100pt ";
        for (assignment, length, indent) in [
            ("{\\parshape 1 50pt 20pt}", "100.0pt", "0.0pt"),
            ("{\\global\\parshape 1 50pt 20pt}", "20.0pt", "50.0pt"),
            ("{\\parshape 0}", "100.0pt", "0.0pt"),
            ("{\\parshape -1}", "100.0pt", "0.0pt"),
            ("{\\parshape 1 10pt 30pt {\\global\\parshape 1 50pt 20pt}}", "20.0pt", "50.0pt"),
            ("{\\parshape 1 10pt 30pt \\global\\parshape 0}", "0.0pt", "0.0pt"),
        ] {
            assert_eq!(expand(&format!("{pre}{assignment}\\the\\parshapelength1")).unwrap(), length);
            assert_eq!(expand(&format!("{pre}{assignment}\\the\\parshapeindent1")).unwrap(), indent);
        }
        // n<=0 也必须消费 global 前缀，后续局部赋值不能泄漏出组。
        assert_eq!(expand("\\count0=7 {\\global\\parshape 0 \\count0=9}\\the\\count0").unwrap(), "7");
    }

    #[test]
    fn the_parshape_internals_read_arm() {
        // 刀J 回归锁：`\the\parshapelength/indent/dimen` 读取臂
        // （the_tokens_after 的 ParshapeLength/Indent/Dimen 臂——任务假设
        // "缺臂" 证伪：臂早已存在，语义=宿主 etex 实测逐值一致）。
        // parshape=2 1pt 2pt 3pt 4pt → dimen1..4=1/2/3/4pt；越界 n>2n_max：
        // 奇→末 indent(d3=3pt)、偶→末 length(d4=4pt)；n<=0 → 0pt；
        // length/indent 越界钳末行。去修复必红。
        let pre = "\\parshape=2 1pt 2pt 3pt 4pt ";
        assert_eq!(
            expand(&format!("{pre}\\the\\parshapedimen4")).unwrap(),
            "4.0pt"
        );
        assert_eq!(
            expand(&format!("{pre}\\the\\parshapelength2")).unwrap(),
            "4.0pt"
        );
        assert_eq!(
            expand(&format!("{pre}\\the\\parshapeindent1")).unwrap(),
            "1.0pt"
        );
        assert_eq!(
            expand(&format!("{pre}\\the\\parshapedimen99")).unwrap(),
            "3.0pt",
            "越界奇数→末 indent（etrip l.755 \\parshapedimen99=22pt 同构）"
        );
        assert_eq!(
            expand(&format!("{pre}\\the\\parshapedimen100")).unwrap(),
            "4.0pt",
            "越界偶数→末 length（etrip l.756 同构）"
        );
        assert_eq!(
            expand(&format!("{pre}\\the\\parshapedimen0")).unwrap(),
            "0.0pt"
        );
        assert_eq!(
            expand(&format!("{pre}\\the\\parshapedimen-5")).unwrap(),
            "0.0pt",
            "负下标→0pt（etrip l.711-712 同构）"
        );
    }

    #[test]
    fn bare_parshape_family_no_arg_consumption() {
        // 刀J：主循环裸用 \parshapelength/\parshapeindent/\parshapedimen → 各自
        // 报 "You can't use `\parshape*′ in <mode>." 且**不吞后续 token**
        // （宿主 etex 实测：报错后下标照常排版进入 hmode）。此前报错后
        // scan_number 把下一原语当下标吞掉——etrip l.701 三连报错被吞成一处
        // Missing number，继而吃掉 l.702 `\def\1#1 {...}`。GT 参照
        // etrip.log L2257-2279：三条独立错误 + Parshape test 1-4 全 OK。
        let mut e = Expander::new();
        e.set_sink(Box::new(VecSink::default()));
        e.run_source("\\parshapelength \\parshapeindent \\parshapedimen \\relax")
            .unwrap();
        let mut sink = e.take_sink();
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        let t = sink.transcript.clone();
        for name in ["parshapelength", "parshapeindent", "parshapedimen"] {
            assert!(
                t.contains(&format!("You can't use `\\{name}' in ")),
                "裸用 \\{name} 应报独立模式错：{t:?}"
            );
        }
        assert!(
            !t.contains("Missing number"),
            "报错后不得吞参（吞参会引发 Missing number 级联）：{t:?}"
        );
    }

    #[test]
    fn bare_fontchar_family_no_arg_consumption() {
        // 刀J：主循环裸用 \fontcharwd 族 → 按当前模式名报错、**不扫字体/字符码
        // 参数**（宿主 etex 实测 vmode/hmode 均报 "You can't use `\fontcharwd'
        // in <mode>."，`\fontcharht` 留在输入流）。此前直接 scan_font_ident+
        // scan_number 把 `\fontcharht` 当字体名吞掉——etrip l.677 四连报错被吞
        // + 吃掉 l.678 `\def\1#1#2{`，`\2` 的 `##1##2` 参数机械化出字面 `#`。
        // GT 参照 etrip.log L2214-2242：四条独立错误。合法读取走扫描臂
        // （\dimen0=\fontcharwd\f\c 与 \the\fontcharwd\f\c），不受影响。
        let mut e = Expander::new();
        e.set_sink(Box::new(VecSink::default()));
        e.run_source("\\fontcharwd \\fontcharht \\fontchardp \\fontcharic \\relax")
            .unwrap();
        let mut sink = e.take_sink();
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        let t = sink.transcript.clone();
        for name in ["fontcharwd", "fontcharht", "fontchardp", "fontcharic"] {
            assert!(
                t.contains(&format!("You can't use `\\{name}' in ")),
                "裸用 \\{name} 应报独立模式错：{t:?}"
            );
        }
        assert!(
            !t.contains("Missing font identifier") && !t.contains("Missing number"),
            "报错后不得吞参（吞参把下一原语当字体名/下标）：{t:?}"
        );
    }

    #[test]
    fn iffontchar_bad_char_code_recovers_false() {
        // 刀J 任务项核对：\iffontchar 非法字符码 → "Bad character code." 报错
        // 恢复、谓词 false（etrip l.675-676 GT：! Bad character code (-1)/(256)
        // 后正常续跑；l.674 缺字体名 → Missing font identifier + Missing
        // number 两报错恢复）。误 fatal/谓词误真均破坏此断言。
        let mut e = Expander::new();
        e.set_sink(Box::new(VecSink::default()));
        e.run_source(
            "\\iffontchar\\textfont2 -1 T\\else F\\fi\\iffontchar\\font 256 T\\else F\\fi",
        )
        .unwrap();
        let mut sink = e.take_sink();
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        assert_eq!(sink.transcript.matches("Bad character code.").count(), 2);
        let out: String = sink
            .tokens
            .iter()
            .filter_map(|t| t.charcode().and_then(char::from_u32))
            .collect();
        assert_eq!(out, "FF", "非法字符码谓词应判 false");
    }

    #[test]
    fn the_bad_operand_recovers_to_zero() {
        // 刀J：\the 后非内部量 → "You can't use `the letter A' after \the."
        // + "I'm forgetting what you said and using zero instead." 取 0 恢复
        // （宿主 etex 实测 \edef\x{\the A} → x="0"）。此前 invalid_input fatal
        // 直穿引擎——etrip pass2 污染组态下 `\edef\2{\2 H}` 展开到污染体里的
        // `\the`+字面 `#` 即整场 Engine error abort。
        assert_eq!(expand("\\edef\\x{\\the A}\\x").unwrap(), "0");
        // 非内部量原语兜底臂同语义
        assert_eq!(expand("\\edef\\x{\\the \\hbox}\\x").unwrap(), "0");
    }

    #[test]
    fn misc_int_param_expands_macro_in_value() {
        // trip.tex L103 `\tracingoutput\on`：内部整数参数赋值后跟**宏**值——
        // TeX scan_int/get_x_token 展开后赋值。2026-09-03 前 \on 未展开直接
        // 当"单独出现 no-op"，\tracingoutput 永不开启（TRIP shipout 转录缺失
        // 根因之一）。同族：\tracingcommands2 直接数字早已可用。
        // 数字循环 get_x_token 就地展开：\on → "1" 折入；紧随的 \the 也被
        // 循环尾展开，打印赋值前旧值 "0" 且再次折入（终值 10/20/30）——
        // 输出为空（pdfTeX GT gtf/gf：write16 证值 TO=10/TOL=2200/TS=30）
        assert_eq!(
            expand(r"\def\on{1}\tracingoutput\on\the\tracingoutput").unwrap(),
            ""
        );
        assert_eq!(
            expand(r"\def\two{2}\tracingcommands\two\the\tracingcommands").unwrap(),
            ""
        );
        // 不可展开 cs（= 号通道同族）
        assert_eq!(
            expand(r"\def\x{3}\tracingstats=\x\the\tracingstats").unwrap(),
            ""
        );
        // 单独出现（无值）仍 no-op 不吞后续（ETRIP $\splitdiscards\noindent 语义）
        assert_eq!(expand(r"\tracingstats A").unwrap(), "A");
    }

    #[test]
    fn non_outer_macro_in_argument_ok() {
        // 非 outer 宏作实参正常
        assert_eq!(
            expand("\\def\\a#1{#1}\\def\\x{A}\\a\\x").unwrap(),
            "A"
        );
    }

    // ---------- M1-10 寄存器 ----------

    #[test]
    fn count_assignment_and_the() {
        assert_eq!(expand("\\count0=5\\the\\count0").unwrap(), "");
        assert_eq!(
            expand("\\count0=42\\count1=\\count0\\the\\count1").unwrap(),
            ""
        );
        assert_eq!(expand("\\count0=-7\\the\\count0").unwrap(), "");
    }

    #[test]
    fn dimen_assignment_and_the() {
        // pt/in 单位尾 scan_optional_space（get_x_token）就地展开 \the →
        // 打印赋值前旧值 0.0pt（pdfTeX GT gtf/gf b34/b35/b36 同机制；
        // b5/b37 证尾空格版才打印新值）
        assert_eq!(expand("\\dimen0=2.5pt\\the\\dimen0").unwrap(), "0.0pt");
        assert_eq!(expand("\\dimen0=1pt\\the\\dimen0").unwrap(), "0.0pt");
        assert_eq!(expand("\\dimen0=1in\\the\\dimen0").unwrap(), "0.0pt");
    }

    #[test]
    fn skip_assignment_and_the() {
        assert_eq!(
            expand("\\skip0=1pt plus 2pt minus 0.5pt\\the\\skip0").unwrap(),
            // minus 尾 scan_optional_space 展开内部 \the → 打印赋值前旧值
            // （pdfTeX GT gtf/gf b36 同值）
            "0.0pt"
        );
    }

    #[test]
    fn toks_assignment_and_the() {
        assert_eq!(expand("\\toks0={Hi}\\the\\toks0").unwrap(), "Hi");
    }

    #[test]
    fn toks_register_copy_via_toksdef_cs() {
        // TRIP L418 场景：\tokens 是 \toksdef 绑定的 cs，RHS 为 \toks1 寄存器复制
        assert_eq!(
            expand("\\toksdef\\tokens=256 \\toks1={abc}\\tokens\\toks1\\the\\tokens").unwrap(),
            ""
        );
    }

    #[test]
    fn output_as_toks_rhs_copies_content() {
        // preview.sty l.375 `\pr@output\output`：`\output` 与 toks 寄存器同族
        // （tex.web `toks_register,assign_toks` 共用分支），RHS 为 `\output` 时
        // 内容复制。此前缺臂报 "RHS 需为 {token list} 或 toks 寄存器" 致命，
        // preview 载入止步 l.375。反向 `\output<toks 寄存器>` 同族复制同锁。
        // pdfTeX GT（plainx，/tmp/ex_faithful.tex）：`\po\output` → `{\plainoutput}`。
        assert_eq!(
            expand("\\output={XY}\\toksdef\\toksA=5\\toksA\\output\\the\\toksA").unwrap(),
            "XY"
        );
        assert_eq!(
            expand("\\toksdef\\toksB=6\\toksB={AB}\\output\\toksB\\the\\toksB").unwrap(),
            "AB"
        );
    }

    #[test]
    fn optional_space_after_value_consumed_before_following_cs_lex() {
        // tex.web 数字常量循环的取 token 节奏：数字后的 optional space 被消费后
        // **不再多取 token**（`@<Scan an optional space@>` L8755：get_x_token +
        // 非 spacer 才 back_input）。此前 skip_trailing_spaces 循环吞光连续空格
        // 后又多取一个 token 放回——多出的那次取 token 在 `\catcode` 赋值执行前
        // 完成，把陈旧 catcode 表烙进后继 cs：
        //   `\catcode`\@=11 \q@=5` 中 `\q@` 被按 @=cat12 切成 `\q`+`@`。
        // GT 对拍（pdfTeX plainx，2026-09-19）：
        //   `\catcode`\@=11 \toks@{A}\message{T:\the\toks@}` → "T: A"（正常）；
        //   无空格变体 `\catcode`\@=11\toks@{A}` → "Missing number"（两引擎一致，
        //   数字循环终止 get_x_token 本就该在赋值执行前完成那次取 token）。
        // INITEX 下 @ 非 letter，用 \csname+\expandafter 预置 cat12 时代的 cs 名
        // （countdef 目标位 get_token 不展开，须先展开好再交接）。
        assert_eq!(
            expand(
                "\\expandafter\\countdef\\csname q@\\endcsname=0 \\catcode`\\@=11 \\q@=5 \\the\\q@"
            )
            .unwrap(),
            "5"
        );
    }

    #[test]
    fn preview_addto_front_idiom_matches_pdftex() {
        // preview.sty l.37-39 的真实宏路径（toks RHS filler 循环内 \expandafter
        // 跳过 `{` 展开 `\the`）；pdfTeX GT（plainx，/tmp/ex_faithful.tex）
        // 同输出 "AX"。单行书写：行尾空格 token 会进排版流（GT 同样如此，
        // 仅 \message 探针看不到）。
        assert_eq!(
            expand(concat!(
                "\\catcode`\\@=11 \\toksdef\\toks@=0 ",
                "\\long\\def\\pr@addto@front#1#2{\\toks@{#2}\\toks@\\expandafter{\\the\\expandafter\\toks@#1}\\xdef#1{\\the\\toks@}}",
                "\\def\\foo{X}\\pr@addto@front\\foo{A}\\foo"
            ))
            .unwrap(),
            "AX"
        );
    }

    #[test]
    fn expandable_primitives_expand_in_scan_context() {
        // 回归（fuzz 挂死 2026-08-28）：\romannumeral/\char/\uppercase/\lowercase/
        // \endinput/\ignorespaces/\fontname 在 is_expandable() 白名单中但
        // expand_once 无分支 → 扫描循环"可展开 → 展开后重试"展开出自己，
        // 无限空转零消费（\box\muexpr\romannumeral 触发，内存随帧 push 爆涨 OOM）。
        // 断言：数字扫描上下文中可正常展开并消费（此前此输入永久挂死）。
        // （box 场景经 layout 层验证挂死消除——ntex-layout fuzz quick_fragments 全绿；
        // 此处用纯 expand 层断言各原语展开语义正确。）
        assert_eq!(expand("\\romannumeral 14").unwrap(), "xiv");
        assert_eq!(expand("\\romannumeral 0").unwrap(), "");
        assert_eq!(expand("\\char65").unwrap(), "A");
        // \char 在数字扫描上下文：\count0=\char65 → 65（A 输出后被 \count 赋值吞作数字 0）
        assert_eq!(expand("\\count0=\\char65 \\the\\count0").unwrap(), "A0");
        assert_eq!(expand("\\count`A=1 ").unwrap(), "");
    }

    #[test]
    fn char_expands_to_character_token() {
        assert_eq!(expand("\\char65").unwrap(), "A");
    }

    #[test]
    fn local_after_global_in_group_restores_global_value() {
        // 反向序：组内先 \global 再局部赋值——组末恢复到全局值（tex.web：局部
        // 赋值压栈存全局值；retain 守卫不适用，因局部赋值后层级回到局部）
        assert_eq!(
            expand("\\global\\def\\a{G}\\begingroup\\def\\a{L}\\endgroup\\a").unwrap(),
            "G"
        );
    }

    #[test]
    fn l3names_primitive_alias_table_header_ok() {
        // l3names 表头最小复现（第十二刀 catcode 归位 + 别名表 + 数项）：
        // 表能建、别名能用（此前 #2 被空格定界 → 实参扫描跑到首个 } 级联）。
        let src = concat!(
            "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode32=9 \\catcode58=11 ",
            "\\catcode95=11 \\endlinechar=32\n",
            "\\let\\tex_global:D\\global\n",
            "\\let\\tex_let:D\\let\n",
            "\\begingroup\n",
            "\\long\\def\\__kernel_primitive:NN #1#2{\\tex_global:D\\tex_let:D#2#1}\n",
            "\\__kernel_primitive:NN\\above\\tex_above:D\n",
            "\\__kernel_primitive:NN\\ifeof\\tex_ifeof:D\n",
            "\\endgroup\n",
            "\\ifx\\tex_ifeof:D\\ifeof OK\\else BAD\\fi"
        );
        assert_eq!(expand(src).unwrap(), "OK");
    }

    #[test]
    fn count_local_and_global_scoping() {
        let local = "\\count0=1\\begingroup\\count0=2\\the\\count0\\endgroup\\the\\count0";
        // 组内数字循环把 \the\count0 的 "2" 折入值（→22）、"1" 非数字……
        // 实际：\the 就地展开打印旧值 "1"，"1" 折入（→21）；\endgroup 还原
        // 后外层 \the 排版 "1"（pdfTeX GT gtf/gf b21 同值 "1"）
        assert_eq!(expand(local).unwrap(), "1");
        let global = "\\count0=1\\begingroup\\global\\count0=2\\endgroup\\the\\count0";
        assert_eq!(expand(global).unwrap(), "2");
    }

    #[test]
    fn toks_assignment_emits_tracingassigns_line() {
        let (result, transcript) = run_transcript(
            "\\tracingassigns=1 \\toks17={AB} \\toks17={AB} \\global\\toks17={CD}",
        );
        result.unwrap();
        assert!(transcript.contains("{into \\toks17=AB}"), "{transcript}");
        assert!(transcript.contains("{reassigning \\toks17=AB}"), "{transcript}");
        assert!(transcript.contains("{into \\toks17=CD}"), "{transcript}");
    }

    #[test]
    fn begingroup_endgroup_primitives() {
        let src = "\\def\\a{X}\\begingroup\\def\\a{Y}\\a\\endgroup\\a";
        assert_eq!(expand(src).unwrap(), "YX");
    }

    #[test]
    fn nested_groups() {
        let src = "\\def\\a{X}\\begingroup\\begingroup\\def\\a{1}\\a\\endgroup\\a\\endgroup\\a";
        assert_eq!(expand(src).unwrap(), "1XX");
    }

    #[test]
    fn too_many_end_groups_recovers() {
        // TRIP：多余的 } → "! Too many }'s." 报错恢复（忽略并继续），不终止
        let (r, t) = run_transcript("\\def\\a{X}\\a}");
        assert!(r.is_ok());
        assert!(t.contains("Too many }'s."));
    }

    // ---------- A3：错误上下文行（l.N） ----------

    /// 读取仓库根下 fixture 文件；缺失时跳过测试（CI 未跑 `make fixtures`
    /// 的环境不可 panic——与 ntex-font `parses_real_cmr10` 同款约定：
    /// eprintln 提示 + None，调用方 `let Some(..) = .. else { return }`）。
    fn read_fixture(rel: &str) -> Option<String> {
        let path = format!("{}/../../{}", env!("CARGO_MANIFEST_DIR"), rel);
        match std::fs::read_to_string(&path) {
            Ok(s) => Some(s),
            Err(_) => {
                eprintln!("fixture {rel} 不存在（先 make fixtures），跳过该测试");
                None
            }
        }
    }

    /// 运行源码并返回转录（错误时返回 Err + 已累积转录）。
    fn run_transcript(src: &str) -> (Result<()>, String) {
        let mut e = Expander::new();
        let sink = VecSink::default();
        e.set_sink(Box::new(sink));
        let r = e.run_source(src);
        let sink = e.take_sink();
        let mut sink = sink;
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        (r, std::mem::take(&mut sink.transcript))
    }

    /// v25：`\everyjob` 作业启动钩子——dump 期赋值进快照（v25 字段，非 toks0
    /// 暂映射），作业启动（`run_everyjob`，tex.web §1322 new_job starts）时
    /// 在用户源**之前**执行。latex.ltx/expl3 载入链靠它在作业期定义
    /// `\c_sys_shell_escape_int` 等 sys 常量族（minted 首错
    /// `Missing number … \c_sys_shell_escape_int` 的根因链）。
    /// 去修复必红：删 `run_everyjob` 调用 / 恢复 toks0 暂映射，两断言皆炸。
    #[test]
    fn everyjob_runs_at_job_start_before_user_source() {
        // ① 语义序：everyjob 先于用户源执行（latex.ltx L727
        // `\everyjob\expandafter{\the\everyjob...}` 读回拼接同构）。
        // ② 执行语义：钩子体真做功（赋值常量 → 用户源可读），非仅「排队」。
        let mut e = Expander::new();
        let sink = VecSink::default();
        e.set_sink(Box::new(sink));
        e.run_source("\\everyjob{\\def\\shellconfig{42}}").unwrap();
        e.run_everyjob().unwrap();
        e.run_source("\\count0=\\shellconfig\\relax").unwrap();
        let sink = e.take_sink();
        let mut sink = sink;
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        let transcript = std::mem::take(&mut sink.transcript);
        assert!(
            !transcript.contains("! Undefined control sequence"),
            "everyjob 钩子须在用户源前执行（\\shellconfig 应已定义）：{transcript}"
        );
        assert_eq!(e.registers.count(0), 42, "钩子体赋值应已生效");
        // 空列表（plain/iniTeX）零开销不注入。
        let mut e2 = Expander::new();
        e2.run_everyjob().unwrap();
    }

    /// TRIP 冲刺调试（临时）。
    #[test]
    fn dbg_trip_l26_mathchardef() {
        let Some(full) = read_fixture("fixtures/trip/trip.tex") else {
            return;
        };
        let lines: Vec<&str> = full.lines().collect();
        // 逐行扩展：找第一个失败行（L2 起；"条件未闭合"是 \ifx 未到 \fi 的干扰）
        for end in [24, 28, 29, 30] {
            let src = lines[1..end].join("\n");
            let (r, t) = run_transcript(&src);
            eprintln!("DBG L2..{}: ok={} err={r:?}", end, r.is_ok());
            if r.is_err() && !r.unwrap_err().to_string().contains("条件未闭合") {
                eprintln!("   tail: {}", tail(&t, 300));
                break;
            }
        }
    }

    #[test]
    fn undefined_cs_reports_line_context() {
        // A3：未定义 cs 报 `! 消息` + `l.N <行内容>`，当 \relax 继续
        let (r, t) = run_transcript("\\def\\x{A}\n\\undefinedzz");
        assert!(r.is_ok(), "未定义 cs 应恢复继续");
        assert!(t.contains("! Undefined control sequence."), "转录：{t}");
        assert!(t.contains("\\undefinedzz"), "转录：{t}");
        assert!(t.contains("l.2 \\undefinedzz"), "应带第 2 行上下文：{t}");
    }

    #[test]
    fn error_reports_line_context() {
        // A3：可恢复错误（非 long 宏参数含 \par）→ "Paragraph ended" 报错后恢复
        // 继续（is_ok），转录带 l.N 上下文行（TRIP L357 / 真实 TeX 同）
        let (r, t) = run_transcript("\\def\\a#1{#1}\n\\a\\par");
        assert!(r.is_ok(), "非 long 参数含 \\par 应报错恢复继续");
        assert!(
            t.contains("! Paragraph ended before \\a was complete."),
            "应报 Paragraph ended：{t}"
        );
        assert!(t.contains("l.2"), "应带第 2 行上下文：{t}");
        assert!(t.contains("\\a\\par"), "上下文行应为出错行内容：{t}");
    }

    #[test]
    fn successful_dimen_scan_does_not_leave_stale_error_anchor() {
        // 根因锁：值扫描（`\vskip 1pt`）成功后不得留下报错锚点。锚点只对
        // `clamp_dimen` 的 "Dimension too large." 回溯有效，生命周期应止于
        // 本次扫描；否则下一行的无关报错（`Extra \fi.`）会用旧锚点反推
        // `l.N`，把上下文行拉回 `\vskip` 所在行（真 TeX 停在报错现场）。
        let (r, t) = run_transcript("\\vskip 1pt\n\\fi");
        assert!(r.is_ok(), "Extra \\fi 应恢复继续：{t}");
        assert!(t.contains("! Extra \\fi."), "应报 Extra \\fi：{t}");
        assert!(
            t.contains("l.2 \\fi"),
            "上下文行应为报错现场第 2 行，而不是值扫描所在第 1 行：{t}"
        );
    }

    #[test]
    fn dimension_too_large_reports_value_line() {
        // 锚点的唯一合法用途：值扫描完成后 pos 可能已越过行尾，clamp_dimen
        // 报错须回溯到值所在行（tex.web l.N 上下文）；生命周期修复不得动它。
        let (r, t) = run_transcript("\\dimen0=16384pt\n\\relax");
        assert!(r.is_ok(), "Dimension too large 应钳制恢复：{t}");
        assert!(t.contains("! Dimension too large."), "应报尺寸超限：{t}");
        assert!(
            t.contains("l.1 \\dimen0=16384pt"),
            "上下文行应回溯到值所在第 1 行：{t}"
        );
    }

    #[test]
    fn undefined_cs_in_macro_reports_caller_line() {
        // A3：宏体内未定义 cs → 回退到最近的源文件行（宏调用处）
        let (r, t) = run_transcript("\\def\\foo{\\noSuchMacro}\n\\foo");
        assert!(r.is_ok(), "未定义 cs 应恢复继续");
        assert!(t.contains("! Undefined control sequence."), "转录：{t}");
        assert!(t.contains("l.2 \\foo"), "应回退到宏调用行：{t}");
    }

    // ---------- M2-6 展开吞吐基准（手动运行：cargo test -p ntex-core -- --ignored） ----------

    #[test]
    #[ignore]
    fn bytecode_vs_interpreter_throughput() {
        use std::time::Instant;

        // 高频宏调用语料：2000 个含参数宏调用 + 常量条件
        let mut src =
            String::from("\\def\\foo#1{#1X}\\def\\bar{\\iftrue Y\\else N\\fi}\\def\\run{");
        for _ in 0..2000 {
            src.push_str("\\foo{a}\\bar\\foo{b}\\bar");
        }
        src.push_str("}\\run");

        let run_track = |use_bytecode: bool| -> f64 {
            let mut e = if use_bytecode {
                Expander::new()
            } else {
                Expander::new_interpreter()
            };
            e.run_source("\\def\\__warm{1}").unwrap(); // 预热（代码路径加载）
            let t0 = Instant::now();
            e.run_source(&src).unwrap();
            let elapsed = t0.elapsed().as_secs_f64();
            e.output().len() as f64 / elapsed
        };

        // 预热各一次后正式计时（各 3 次取最大吞吐）
        let _ = run_track(true);
        let _ = run_track(false);
        let bc = (0..3).map(|_| run_track(true)).fold(0.0f64, f64::max);
        let ip = (0..3).map(|_| run_track(false)).fold(0.0f64, f64::max);

        eprintln!(
            "字节码吞吐：{bc:.0} token/s；解释器吞吐：{ip:.0} token/s；比值 {:.2}x",
            bc / ip
        );
        // 不设硬断言（CI 波动大），仅报告数字
    }

    /// `locate_line`（line_starts 二分）与逐字节扫描的等价性（P1 补课的性能路径
    /// 承载 TRIP `l.N` 上下文行与 `Incomplete \ifxxx after line N` 语义，必须
    /// 与原 O(pos) 线性实现逐位一致）。
    #[test]
    fn locate_line_matches_linear_scan() {
        // 确定性伪随机字节流：含行首/行尾/连续换行/无换行长行
        let mut x = 0x2545F4914F6CDD1Du64;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let mut bytes = Vec::new();
        for _ in 0..4000 {
            let r = next() % 8;
            if r == 0 {
                bytes.push(b'\n');
            } else {
                bytes.push(b'a' + (next() % 26) as u8);
            }
        }
        let line_starts = crate::input::line_starts(&bytes);
        for &end in bytes
            .iter()
            .enumerate()
            .map(|(i, _)| i)
            .chain(std::iter::once(bytes.len()))
            .collect::<Vec<_>>()
            .iter()
        {
            // 原 error_context/error_context_pos 的线性实现（参照实现）
            let lin_no = bytes[..end].iter().filter(|&&b| b == b'\n').count() + 1;
            let lin_start = bytes[..end]
                .iter()
                .rposition(|&b| b == b'\n')
                .map(|i| i + 1)
                .unwrap_or(0);
            let lin_end = bytes[lin_start..]
                .iter()
                .position(|&b| b == b'\n')
                .map(|i| lin_start + i)
                .unwrap_or(bytes.len());

            let (no, start, end_) = Expander::locate_line(&bytes, &line_starts, end);
            assert_eq!((no, start, end_), (lin_no, lin_start, lin_end), "end={end}");
        }
    }

    // ---------- M3-3 折行参数 ----------

    #[test]
    fn hsize_and_tolerance_assignment() {
        assert_eq!(expand("\\hsize 100pt\\the\\hsize").unwrap(), "0.0pt");
        assert_eq!(expand("\\tolerance 300\\the\\tolerance").unwrap(), "");
        // tex.web INITEX：\hsize=0pt、\tolerance=10000；plain.tex 覆盖为 6.5in/200。
        assert!(expand("\\the\\tolerance").unwrap().ends_with("10000"));
    }

    // ---------- M3-4 字体 ----------

    /// 记录事件流的测试 sink（`font_selected` 事件用）。
    #[derive(Debug, Default)]
    struct EventSink {
        chars: Vec<char>,
        fonts: Vec<u32>,
        patterns: Vec<Vec<u8>>,
    }

    impl CoreSink for EventSink {
        fn token(&mut self, tok: Token) -> Result<()> {
            if let Some(c) = tok.charcode().and_then(char::from_u32) {
                self.chars.push(c);
            }
            Ok(())
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
        fn as_any_ref(&self) -> &dyn std::any::Any {
            self
        }
    }
    impl FontSink for EventSink {
        fn font_selected(&mut self, font: u32) -> Result<()> {
            self.fonts.push(font);
            Ok(())
        }
    }
    impl IoSink for EventSink {
        fn patterns(&mut self, patterns: Vec<u8>) -> Result<()> {
            self.patterns.push(patterns);
            Ok(())
        }
    }
    impl TokenSink for EventSink {}
    impl MathSink for EventSink {}
    impl BoxSink for EventSink {}
    impl AlignSink for EventSink {}
    impl PageSink for EventSink {}

    /// 记录加载请求的测试加载器（每次加载返回递增 FontId）。
    /// 调用记录经 `Rc<RefCell>` 共享，移入 Expander 后仍可读取。
    type FontCall = (String, Option<i64>, Option<i64>);

    #[derive(Debug, Clone, Default)]
    struct MockLoader {
        calls: Rc<RefCell<Vec<FontCall>>>,
    }

    impl FontLoader for MockLoader {
        fn load(&mut self, name: &str, at: Option<i64>, scaled: Option<i64>) -> Result<u32> {
            let mut calls = self.calls.borrow_mut();
            calls.push((name.to_owned(), at, scaled));
            Ok(calls.len() as u32 - 1)
        }

        /// em/ex 内部单位测试用（cmr10 量级固定值，忽略 font 参数——
        /// EventSink 的 current_font 恒 0）：quad(6)=655360sp(10pt)、
        /// x_height(5)=281744sp(4.3pt)。
        fn font_param(&mut self, _font: u32, param: usize) -> Option<i64> {
            match param {
                5 => Some(281_744),
                6 => Some(655_360),
                _ => None,
            }
        }
    }

    /// 用 MockLoader 运行源码，返回 (输出字符, 字体选择事件, 加载请求)。
    fn font_run(src: &str) -> Result<(String, Vec<u32>, Vec<FontCall>)> {
        let loader = MockLoader::default();
        let calls = loader.calls.clone();
        let mut e = Expander::new();
        e.set_font_loader(Box::new(loader));
        let sink = EventSink::default();
        e.set_sink(Box::new(sink));
        e.run_source(src)?;
        let mut sink = e.take_sink();
        let sink = sink.as_any_mut().downcast_mut::<EventSink>().unwrap();
        let chars: String = sink.chars.iter().copied().collect();
        let fonts = sink.fonts.clone();
        let loaded = calls.borrow().clone();
        Ok((chars, fonts, loaded))
    }

    #[test]
    fn font_defines_selector_and_emits_selection() {
        let (chars, fonts, calls) = font_run("\\font\\foo=cmr10\\foo a").unwrap();
        assert_eq!(calls, vec![("cmr10".to_owned(), None, None)]);
        assert_eq!(fonts, vec![0], "执行 \\foo 应触发 font_selected");
        assert!(chars.contains('a'));
    }

    #[test]
    fn font_at_and_scaled_variants() {
        let src = r"\font\a=cmr10 at 12pt \font\b=cmr10 scaled 1200";
        let (_, _, calls) = font_run(src).unwrap();
        assert_eq!(
            calls,
            vec![
                ("cmr10".to_owned(), Some(12 * SP_PER_PT), None),
                ("cmr10".to_owned(), None, Some(1200)),
            ]
        );
    }

    #[test]
    fn fontname_result_can_be_reused_as_font_spec() {
        // pdfTeX：`\fontname` 产生的 ` at <size>` 片段可经 `\edef` 后直接
        // 重新喂给 `\font`。空格若按 cat-12 输出，`at` 后尺寸扫描会读到
        // other-space 并报 Missing number；NFSS 的 `\Large` 正踩这条链路。
        let src = r"\font\a=cmr10 at 12pt \edef\x{\fontname\a}\expandafter\font\expandafter\b\x\relax";
        let (_, _, calls) = font_run(src).unwrap();
        assert_eq!(
            calls,
            vec![
                ("cmr10".to_owned(), Some(12 * SP_PER_PT), None),
                ("cmr10".to_owned(), Some(12 * SP_PER_PT), None),
            ]
        );
    }

    #[test]
    fn font_equals_is_optional() {
        let (_, _, calls) = font_run("\\font\\foo cmr10").unwrap();
        assert_eq!(calls, vec![("cmr10".to_owned(), None, None)]);
    }

    #[test]
    fn cat12_space_terminates_names_like_tex_web() {
        // tex.web `more_name(c)`：`if c=" " then more_name:=false` —— 判据是
        // **字符码 32**，与 catcode 无关。修前只认 cat-10，cat-12 空格被吞进
        // 名字；真现场：NFSS `\external@font`（`\edef …\space at\the\@tempdimb`）
        // 让 `\Large`/12pt 字号族名字变 "cmr12 at 14.39999pt" → TFM 查不到。
        // pdftex 三案对拍（/tmp/ntex-repro/{at12,qt,qt2}.tex）：
        // cat-12 空格终止且消费（`at` 照常识别）；cat-10 空格终止且放回；
        // 引号是纯开关（`\input"q"A` → 名字 "qA}"）。
        let (_, _, calls) = font_run("\\catcode`\\ =12 \\font\\a=cmr10 b\\a x").unwrap();
        assert_eq!(
            calls,
            vec![("cmr10".to_owned(), None, None)],
            "cat-12 空格必须终止字体名（字符码 32 判据），'b' 不入名"
        );
        // cat-10 空格判据不变（TRIP/GT 锁）：终止 + 放回，关键字扫描跳过它。
        let (_, _, calls) = font_run("\\font\\a=cmr10 \\a x").unwrap();
        assert_eq!(calls, vec![("cmr10".to_owned(), None, None)]);
        // 文件名同口径（tex.web scan_file_name 走同一 more_name）：
        // cat-12 空格把 "tex" 隔出文件名，报错现场恰为 nosuchfile.tex。
        // 名字扫描**入口**的前导空格跳过按字符码 32、盲于 catcode
        //（`skip_name_leading_blanks`，pdftex GT 2026-09-27 /tmp/geGT：
        // mg45 `\catcode`\ =12\input q7.tex \end` → `(./q7.tex)` 文件装载、
        // mg44 对不存在文件报完整名 `nosuchfile.tex`；mg47/48/49 `\show`
        // 对拍证明 cat-12 空格在普通流仍产出空格 token——吞它只在名字扫描
        // 入口、不在全局 get_next 状态机）。名字循环内 char-32 仍由
        // more_name 终止（消费不回退），"tex" 不入名。
        let mut e = Expander::new();
        let r = e.run_source("\\catcode`\\ =12\\input nosuchfile.tex tex\\relax");
        assert!(r.is_err());
        assert!(
            e.transcript().contains("I can't find file `nosuchfile.tex'"),
            "cat-12 空格后的 'tex' 不应混入文件名，转录：{}",
            e.transcript()
        );
    }

    #[test]
    fn font_without_loader_recovers() {
        // TRIP：字体加载失败 → 报 "! Font ... not loadable" 并恢复（绑定字体 0），不终止
        let mut e = Expander::new(); // 默认 NoFontLoader
        let r = e.run_source("\\font\\foo=cmr10");
        assert!(r.is_ok());
        assert!(e.transcript().contains("not loadable"));
    }

    // ---------- M4-6 断字：\patterns ----------

    /// 运行 `\patterns{...}`，返回 sink 收到的模式文本。
    fn pattern_run(src: &str) -> Result<Vec<u8>> {
        let mut e = Expander::new();
        let sink = EventSink::default();
        e.set_sink(Box::new(sink));
        e.run_source(src)?;
        let mut sink = e.take_sink();
        let sink = sink.as_any_mut().downcast_mut::<EventSink>().unwrap();
        Ok(sink.patterns.last().cloned().unwrap_or_default())
    }

    #[test]
    fn unbounded_macro_recursion_hits_input_stack_limit() {
        // GT（pdfTeX 2026-09-15 实测 /tmp/gtrec4）：能长住输入栈的递归形
        // （条件机包住递归调用）→ "TeX capacity exceeded, sorry [input stack
        // size=10000]"。tex.web `stack_size` 上限语义由此形兑现。
        let e = expand(r"\def\x{\iftrue\x\fi}\x");
        assert!(e.is_err(), "无界递归应报错终止");
        let err = e.unwrap_err().to_string();
        assert!(err.contains("输入栈超限"), "错误信息：{err}");
        assert!(err.contains(r"\x"), "应指明递归宏名：{err}");
    }

    #[test]
    fn pure_tail_macro_recursion_bounded_by_step_cap() {
        // GT（pdfTeX 实测）：纯尾递归 `\def\x{\x}\x` 真TeX **死循环不报错**
        // （token 列表帧耗尽即弹，输入栈不生长）。6172da3 drain_depleted_frames
        // 后本引擎同为平尾（栈深恒 2，旧测期望的"栈超限"是对 GT 的背离钉子）；
        // 批处理引擎以步数上限收束（wasm 侧唯一应用层防线）；测试线程内把
        // 上限收到 20 万步（覆盖钩子是线程局部的，不污染并行测试；默认
        // 6400 万步在本测要跑几十秒）。
        set_max_steps_override(Some(200_000));
        let e = expand(r"\def\x{\x}\x");
        set_max_steps_override(None);
        assert!(e.is_err(), "无终止尾递归应由步数上限收束");
        let err = e.unwrap_err().to_string();
        assert!(err.contains("处理步骤超限"), "错误信息：{err}");
    }

    // ---------- M3 收尾（RFC-3）：VFS 副作用原语 ----------

    /// 运行源码（MemVfs 后端），返回 (输出字符串, VFS)。副作用用例不跑双轨。
    fn expand_vfs(src: &str, vfs: MemVfs) -> Result<(String, MemVfs)> {
        let mut e = Expander::new();
        e.set_vfs(Box::new(vfs));
        e.run_source(src)?;
        let out = e
            .output()
            .iter()
            .map(|t| t.charcode().and_then(char::from_u32).unwrap_or('\u{FFFD}'))
            .collect();
        let mut vfs = e.take_vfs();
        let vfs = vfs
            .as_any_mut()
            .downcast_mut::<MemVfs>()
            .ok_or_else(|| Error::internal("测试 VFS 应为 MemVfs"))?;
        Ok((out, vfs.clone()))
    }

    /// 固定 mtime 的测试 VFS：`\pdffilemoddate` 日期锚点锁（LocalVfs 真
    /// mtime 需宿主文件系统注入，MemVfs 无时间概念恒空展开）。
    #[derive(Debug, Default)]
    struct MtimeVfs {
        mtimes: std::collections::BTreeMap<&'static str, u64>,
    }

    impl ntex_io::Vfs for MtimeVfs {
        fn read(&mut self, _path: &str) -> std::io::Result<Option<Vec<u8>>> {
            Ok(None)
        }
        fn write(&mut self, _path: &str, _bytes: &[u8]) -> std::io::Result<()> {
            Ok(())
        }
        fn append(&mut self, _path: &str, _bytes: &[u8]) -> std::io::Result<()> {
            Ok(())
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
        fn file_mtime(&mut self, path: &str) -> std::io::Result<Option<u64>> {
            Ok(self.mtimes.get(path).copied())
        }
    }

    /// 运行源码（任意 Vfs 后端），只返回输出字符串（不需回收 VFS 的用例）。
    fn expand_vfs_erased(src: &str, vfs: Box<dyn ntex_io::Vfs>) -> Result<String> {
        let mut e = Expander::new();
        e.set_vfs(vfs);
        e.run_source(src)?;
        Ok(e
            .output()
            .iter()
            .map(|t| t.charcode().and_then(char::from_u32).unwrap_or('\u{FFFD}'))
            .collect())
    }

    #[test]
    fn showtokens_displays_expanded_list() {
        let mut e = Expander::new();
        e.run_source("\\showtokens{Hi world}").unwrap();
        assert_eq!(e.transcript(), "> Hi world.\n");
        // ⚠ 已知偏差（KNOWN-SIMPLIFICATIONS）：`\showtokens{\x{} world}` 的
        // 展开深度——pdfTeX `> \x {} world.`（\x 经 noexpand 停止）、
        // NTex `> Hi{} world.`（\x 展开到底）。空组 `{}` 印字面为两者一致，
        // 但宏名展开深度差异未对齐——登记待修，此处不锁 pdfTeX 侧值。
        let mut e = Expander::new();
        e.run_source("\\def\\x{Hi}\\showtokens{\\x{} world}").unwrap();
        let t = e.transcript();
        assert!(
            t.starts_with("> ") && t.contains("{} world."),
            "空组须印字面：{t}"
        );
    }

    #[test]
    fn e_tex_version_and_revision() {
        assert_eq!(expand(r"\the\eTeXversion").unwrap(), "2");
        // e-TeX 2.6：revision 带前导点（版本号"2.6"的后半段）
        assert_eq!(expand(r"\the\eTeXrevision").unwrap(), ".6");
    }

    // ---------- ETRIP 冲刺：e-TeX marks 族查询（可展开原语） ----------

    #[test]
    fn marks_queries_expand_empty_with_default_sink() {
        // 默认 TokenSink 无 marks 状态：六个查询原语展开为空串（不报错、双轨一致）
        for prim in [
            "topmarks",
            "firstmarks",
            "botmarks",
            "splitfirstmarks",
            "splittopmarks",
            "splitbotmarks",
        ] {
            let src = format!("\\{prim}3");
            assert_eq!(expand(&src).unwrap(), "", "\\{prim} 应展开为空");
        }
    }

    #[test]
    fn marks_query_scans_class_number() {
        // class 号按 TeX scan_int 解析（正负号/可选 `=`）
        assert_eq!(expand("\\topmarks -5").unwrap(), "");
        assert_eq!(expand("\\firstmarks=7").unwrap(), "");
        // 缺数字：report_missing_number 恢复为 0，后续 token 照常处理
        let mut e = Expander::new();
        e.run_source("\\botmarks x").unwrap();
        assert!(e.transcript().contains("Missing number"), "转录：{}", e.transcript());
        let out: String = e
            .output()
            .iter()
            .map(|t| t.charcode().and_then(char::from_u32).unwrap_or('\u{FFFD}'))
            .collect();
        assert_eq!(out, "x", "缺数字恢复后 x 继续输出");
    }

    #[test]
    fn mark_event_produces_no_output() {
        // \mark/\marks<n> 是 sink 事件（布局侧记录状态），不产生字符输出
        assert_eq!(expand("\\mark{Hello}").unwrap(), "");
        assert_eq!(expand("\\marks2{Hi world}").unwrap(), "");
        // core 不保存 marks 状态：\mark 后查询仍为空（状态委托给布局 sink）
        assert_eq!(expand("\\mark{Hello}\\topmarks0").unwrap(), "");
    }

    // ---- 错误恢复链回归（fixtures/repro/ 归档；9b0bc69/3a2cb63）----

    /// `\mkern-9mu`/`\mskip9mu`：tex.web mu 上下文（只认 mu 单位）——
    /// 不得报 Illegal unit of measure（8d0a71c muskip 参数化后曾用 pt
    /// 上下文扫描报错；3a2cb63 改 scan_dimen_mu/scan_glue_mu）。
    #[test]
    fn repro_mkern_mskip_mu_context() {
        let mut e = Expander::new();
        e.set_sink(Box::new(VecSink::default()));
        e.run_source("$$\\mkern-9mu\\mskip9mu minus1fil\\mathord x$$").unwrap();
        let mut sink = e.take_sink();
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        assert!(
            !sink.transcript.contains("Illegal unit"),
            "mu 上下文不得报 Illegal unit：{}",
            sink.transcript
        );
    }

    /// 内部整数参数单独出现（无 `=`）一律 no-op（TeX 主循环不读值）：
    /// `$\splitdiscards` 数学模式不报 Missing number（9b0bc69；参考
    /// showbox27 空数学证实不读值不产生原子）。
    #[test]
    fn repro_internal_int_no_value_noop() {
        let mut e = Expander::new();
        e.set_sink(Box::new(VecSink::default()));
        e.run_source("$\\splitdiscards\\noindent$\\pagediscards}").unwrap();
        let mut sink = e.take_sink();
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        assert!(
            !sink.transcript.contains("Missing number"),
            "内部量单独出现不应 Missing number：{}",
            sink.transcript
        );
    }

    /// `\right` 前缺 `\left`：恢复式 "Extra \right."（tex.web；参考 trip
    /// L256 `$\right\relax` 双错误恢复）——不中断（9b0bc69，原硬错误）。
    #[test]
    fn repro_right_without_left_recovers() {
        let mut e = Expander::new();
        e.set_sink(Box::new(VecSink::default()));
        let _ = e.run_source(r"$\right[A$");
        let mut sink = e.take_sink();
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        assert!(
            sink.transcript.contains("Extra \\right."),
            "\\right 无 \\left 应报 Extra \\right：{}",
            sink.transcript
        );
    }

    /// fraction 原语族（\abovewithdelims/\above/\atopwithdelims/\overwithdelims）
    /// 必须挂 sink.math_fraction（tex.web math_fraction；此前只扫参数不挂 →
    /// 分子分母混收当前层，trip l.276 数学状态崩；2026-09-02 修）。
    #[test]
    fn repro_fraction_primitives_hang_fraction() {
        let mut e = Expander::new();
        e.set_sink(Box::new(VecSink::default()));
        let _ = e.run_source(r"$a\abovewithdelims(.2pt b$");
        let mut sink = e.take_sink();
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        assert!(
            !sink.transcript.contains("Ambiguous"),
            "\\abovewithdelims 单 fraction 不应歧义：{}",
            sink.transcript
        );
    }

    /// 同层嵌套 fraction（\over 后 \abovewithdelims，trip l.257）：TeX 恢复式
    /// Ambiguous（丢弃新 fraction 保持原 fraction）——不得 Engine error 中断。
    #[test]
    fn repro_nested_fraction_ambiguous_recovers() {
        let mut e = Expander::new();
        e.set_sink(Box::new(VecSink::default()));
        let r = e.run_source(r"$\left.A\over A\abovewithdelims.?\right($");
        assert!(
            r.is_ok(),
            "嵌套 fraction 歧义应恢复式（不中断）：{r:?}"
        );
    }

    // ---------- LaTeX 兼容第八刀：pdfTeX 引擎探测/兼容原语族 ----------

    #[test]
    fn pdftex_probe_primitives_are_defined_and_engine_fence_holds() {
        // engine-check（latex.ltx L1122）按 `\ifdefined\pdffilesize` 探测；
        // l3kernel `\c_sys_engine_str` 按 `\tex_pdftexversion:D` 存在性取 pdftex 分支。
        // 引擎栅栏：其他引擎标记（luatexversion/kanjiskip/XeTeXversion）必须**保持
        // 未定义**——多引擎同定义会把引擎串拼成无法识别的混合值。
        let src = "\\ifdefined\\pdftexversion T\\else F\\fi\\ifdefined\\pdffilesize T\\else F\\fi\\ifdefined\\pdfstrcmp T\\else F\\fi\\ifdefined\\luatexversion T\\else F\\fi\\ifdefined\\kanjiskip T\\else F\\fi";
        assert_eq!(expand(src).unwrap(), "TTTFF");
    }

    #[test]
    fn pdftex_version_revision_are_number_operands() {
        // latex.ltx L22500 实际用法：`\ifnum\pdftexversion=140 \ifnum\pdftexrevision<22`
        assert_eq!(
            expand(r"\ifnum\pdftexversion=140 \ifnum\pdftexrevision<22 OLD\else NEW\fi\else BAD\fi")
                .unwrap(),
            "NEW"
        );
        assert_eq!(expand(r"\number\pdftexversion.\number\pdftexrevision").unwrap(), "140.25");
    }

    #[test]
    fn pdftex_banner_expands_as_string() {
        // banner 保留 NTex 标识（不冒充真 pdfTeX 产物），版本段与探测值一致
        let out = expand(r"\pdftexbanner").unwrap();
        assert!(out.starts_with("This is pdfTeX, Version 1.40.25"), "banner：{out}");
        assert!(out.contains("NTex"), "banner 须含 NTex 标识：{out}");
    }

    #[test]
    fn pdfoutput_defaults_to_dvi_mode_and_is_assignable() {
        // pdfTeX 默认 \pdfoutput=0（DVI）；expl3 按 `\tex_pdfoutput:D` 作数字读取
        assert_eq!(
            expand(r"\ifcase\pdfoutput DVI\or PDF\or PDF\else PDF\fi").unwrap(),
            "DVI"
        );
        assert_eq!(expand(r"\pdfoutput=1 \the\pdfoutput").unwrap(), "1");
        // 恢复 0：expl3 后端判定（dvips 分支）依赖
        assert_eq!(expand(r"\pdfoutput=1 \pdfoutput=0 \ifnum\pdfoutput>0 P\else D\fi").unwrap(), "D");
    }

    #[test]
    fn pdfmdfivesum_text_form_matches_gt_vectors() {
        // GT（pdflatex 健康通道 2026-10-25 实测）：`\pdfmdfivesum{abc}` →
        // 900150983CD24FB0D6963F7D28E17F72（RFC 1321 向量大写 hex）；实参
        // 先全展开再取字节（`\def\zz{World}\pdfmdfivesum{Hello \zz}` 与
        // GT 同值 D1A7FB5E…）；`\edef` 摘要缓存键依赖就地展开（free.rs
        // is_expandable_prim 白名单）。
        assert_eq!(
            expand(r"\pdfmdfivesum{abc}").unwrap(),
            "900150983CD24FB0D6963F7D28E17F72"
        );
        assert_eq!(
            expand(r"\pdfmdfivesum{}").unwrap(),
            "D41D8CD98F00B204E9800998ECF8427E"
        );
        // GT（pdflatex 健康通道 2026-10-25 实测，gt6/nt6 文件式探针
        // `\def\zz{World}\n\message{EXP=[\pdfmdfivesum{Hello \zz}]}`）：
        // 双侧同值 B10A8DB164E0754105B7A99BE72E3FE5 = md5("Hello World")——
        // 实参先全展开再取字节。⚠ 早前内联形态探针采到 D1A7FB5E 是错误
        // 恢复噪声（\def 在 \message 实参扫描位不执行，GT 同病），勿引用。
        assert_eq!(expand(r"\def\zz{World}\pdfmdfivesum{Hello \zz}").unwrap(), "B10A8DB164E0754105B7A99BE72E3FE5");
        assert_eq!(
            expand(r"\edef\tmp{\pdfmdfivesum{abc}}\tmp").unwrap(),
            "900150983CD24FB0D6963F7D28E17F72"
        );
        // l3kernel L830/L903 探测 `\pdfmdfivesum` 后别名 `\tex_mdfivesum:D`。
        assert_eq!(expand(r"\ifdefined\pdfmdfivesum T\else F\fi").unwrap(), "T");
    }

    #[test]
    fn pdfstrcmp_compares_byte_strings() {
        assert_eq!(expand(r"\ifnum\pdfstrcmp{abc}{abd}=0 E\else \pdfstrcmp{abc}{abd}\fi").unwrap(), "-1");
        assert_eq!(expand(r"\pdfstrcmp{abc}{abc}").unwrap(), "0");
        assert_eq!(expand(r"\pdfstrcmp{b}{a}").unwrap(), "1");
        // 前缀短串小于长串；\pdfstrcmp 可在 \numexpr/\edef 中展开（expl3 \str_compare 用法）
        assert_eq!(expand(r"\ifnum\pdfstrcmp{ab}{abc}>0 B\else S\fi").unwrap(), "S");
        assert_eq!(expand(r"\edef\x{\pdfstrcmp{z}{a}}\x").unwrap(), "1");
    }

    #[test]
    fn endinput_stops_at_line_end_even_from_macro_frame() {
        // ctexhook.sty l.138 \file_input_stop: 现场回归：`\endinput` 在宏体/宏
        // 实参内执行时，截断必须落在**当前行行尾**。修复前只挂 eof_mark 标记，
        // 而标记只在帧边界检查——scan_token 在 InSpace 状态跨行续扫（行尾臂
        // continue），下一行的 token 已交出、文件框下方调用方的遗留 token 流
        // 被在飞的宏当实参吞掉（\cs_new_protected:Npn 把
        // \@expl@@@filehook@file@pop@assign@@nnnn 当 #1 → "already defined"）。
        // tex.web force_eof：本行剩余照常交付，行末关文件。
        // 行 2 以空格收尾：行尾时扫描器恰处 InSpace，正是跨行续扫的那条路径。
        let mut vfs = MemVfs::new();
        vfs.insert("sub.tex", "\\def\\branch{\\endinput}\n\\branch \n\\def\\mark{B}\n");
        let (out, _) = expand_vfs("\\input sub.tex \\def\\mark{A}\\mark", vfs).unwrap();
        assert_eq!(
            out.trim(),
            "A",
            "\\endinput 之后的行不得再读（修复前读入 B 使 \\mark 变 B）"
        );
    }

    #[test]
    fn pdffilesize_reports_bytes_and_empty_for_missing() {
        // 文件不存在 → 空展开：l3kernel \file_full_name:n 以空返回判定"未找到"
        let mut vfs = MemVfs::new();
        vfs.insert("data.bin", "0123456789");
        let (out, _) = expand_vfs(
            "\\def\\sz{\\pdffilesize{data.bin}}\\pdffilesize{missing.bin}|\\sz",
            vfs,
        )
        .unwrap();
        assert_eq!(out, "|10");
    }

    #[test]
    fn pdfmdfivesum_file_form_reads_vfs_and_empty_for_missing() {
        // file 形取文件字节摘要；缺文件 → 空展开（l3kernel \file_mdfive_hash:n
        // 以空返回判定"未找到"）。GT（pdflatex 2026-10-25）：md5("0123456789")
        // 大写 hex；对照 \pdffilesize 测试形态（同类原语 VFS 单测标准）。
        let mut vfs = MemVfs::new();
        vfs.insert("data.bin", "0123456789");
        let (out, _) = expand_vfs(
            "\\def\\fs{\\pdfmdfivesum file{data.bin}}\\pdfmdfivesum file{missing.bin}|\\fs",
            vfs,
        )
        .unwrap();
        assert_eq!(
            out,
            // md5("0123456789")（GT：printf '0123456789' | md5sum 大写）：
            "|781E5E245D69B566979B86E28D23F2C7"
        );
    }

    #[test]
    fn pdfhorigin_vorigin_internal_dimens_preset_and_writable() {
        // preview.sty tightpage 通道（prtightpage.def shipout 收尾
        // `\global\pdfvorigin\dimen@` / `\global\pdfhorigin-…`）硬依赖。初值 =
        // pdftexconfig.tex `1 true in`（4736287sp；真 pdfTeX GT：
        // `\the\pdfhorigin` → 72.26999pt 实测）。format_dimen 舍入后 72.27pt。
        assert_eq!(expand(r"\the\pdfhorigin").unwrap(), "72.27pt");
        assert_eq!(expand(r"\the\pdfvorigin").unwrap(), "72.27pt");
        // 可写可读（preview 的 \global 赋值形态；负偏移合法）：
        assert_eq!(
            expand(concat!(
                r"\global\pdfvorigin 12.5pt ",
                r"\global\pdfhorigin=-3pt ",
                r"\the\pdfvorigin|\the\pdfhorigin"
            ))
            .unwrap(),
            "12.5pt|-3.0pt"
        );
    }

    #[test]
    fn fmt_import_clears_stale_protrusions() {
        // review 4e111af 需修项（review 抓到，主控落码）：凸出量表不随 fmt
        // 持久化，import_state 必须清空同实例已写入的 \rpcode/\lpcode——
        // 否则「同实例先排一篇带 microtype 凸出的文档 → 换载新 fmt 排第二篇」
        // 时第一篇的凸出量泄漏进第二篇。fontdimens 侧既有 clear+重建同款对齐。
        let mut e = Expander::new();
        e.run_source(r"\rpcode\nullfont 97=50 \lpcode\nullfont 98=30").unwrap();
        assert_eq!(e.protrusions.get(ProtrudeSide::Right, 0, 97), 50);

        let state = Expander::new().export_state(); // 新 fmt：不含凸出量
        e.import_state(state);

        assert_eq!(
            e.protrusions.get(ProtrudeSide::Right, 0, 97),
            0,
            "import_state 后旧 \\rpcode 必须清空（不得泄漏过界）"
        );
        assert_eq!(e.protrusions.get(ProtrudeSide::Left, 0, 98), 0);
        // fontdimens 侧语义不回退：fmt 自带条目仍存活。
        assert_eq!(e.fontdimens.get(0, 12), None, "新 fmt 无 fontdimen 覆盖");
    }

    #[test]
    fn fmt_import_keeps_explicit_zero_pdfhorigin() {
        // 锁 a：fmt 自带定义（含合法显式 0）不得被陈旧 fmt 补种守卫改回 1in。
        // 现场：用户 `\pdfhorigin=0pt \pdfvorigin=0pt` 后 dump 的 fmt，装载时
        // 旧守卫以 `dimen(idx) == 0` 判「初值丢失」→ 静默覆写 4_736_287sp。
        let mut e = Expander::new();
        e.run_source(r"\global\pdfhorigin=0pt \global\pdfvorigin=0pt")
            .unwrap();
        let state = e.export_state();
        assert_eq!(state.registers.dimens[32765], 0, "dump 前 pdfhorigin 已显式 0");
        assert_eq!(state.registers.dimens[32764], 0, "dump 前 pdfvorigin 已显式 0");

        let mut e2 = Expander::new();
        e2.import_state(state);
        e2.run_source(r"\the\pdfhorigin|\the\pdfvorigin").unwrap();
        let out: String = e2
            .output()
            .iter()
            .map(|t| t.charcode().and_then(char::from_u32).unwrap_or('\u{FFFD}'))
            .collect();
        assert_eq!(out, "0.0pt|0.0pt", "fmt 显式 0 必须存活（不得补种 1in）");
    }

    #[test]
    fn fmt_import_seeds_pdfhorigin_only_when_slot_absent() {
        // 锁 b：旧发行 fmt（早于 pdfTeX 原语注册）不含 pdfhorigin/pdfvorigin →
        // 装载后槽 Undefined、dimen 恒 0；补注册 + 补种 pdftexconfig 的 1in
        // （4_736_287sp），`\the` 显示 72.27pt。
        let mut state = Expander::new().export_state();
        for (name, idx) in [("pdfhorigin", 32765usize), ("pdfvorigin", 32764)] {
            let csid = state
                .intern_names
                .iter()
                .position(|n| n == name)
                .unwrap_or_else(|| panic!("{name} 未驻留")) as u32;
            state.eqtb[csid as usize] = EqSlot::Undefined;
            state.registers.dimens[idx] = 0;
        }

        let mut e = Expander::new();
        e.import_state(state);
        let out = e
            .run_source(r"\the\pdfhorigin|\the\pdfvorigin")
            .map(|_| {
                e.output()
                    .iter()
                    .map(|t| t.charcode().and_then(char::from_u32).unwrap_or('\u{FFFD}'))
                    .collect::<String>()
            })
            .unwrap();
        assert_eq!(out, "72.27pt|72.27pt", "陈旧 fmt 缺失原语须补种 1in");
        // 补注册确已发生（槽从 Undefined 变寄存器引用）
        for name in ["pdfhorigin", "pdfvorigin"] {
            let csid = e.intern.intern(name);
            assert!(
                matches!(
                    e.eqtb.slot(csid),
                    EqSlot::Register(crate::register::RegKind::Dimen, _)
                ),
                "{name} 装载后应为 dimen 寄存器引用"
            );
        }
    }

    #[test]
    fn pdffilemoddate_epoch_anchor_and_missing_file_empty() {
        // standalone.cls/filemod 闭环（2026-10-26）。格式锚点（Howard Hinnant
        // civil-from-days，UTC）：
        //   epoch 0          → D:19700101000000Z
        //   951782400        → D:20000229000000Z（闰年 2/29）
        //   1769904000       → D:20260201000000Z
        // 缺文件 → 空展开（GT MISS=[] pdflatex 实测；MemVfs 默认无时间 →
        // 空展开，filemod.sty 走 fallback 臂不炸）。
        // LocalVfs 返回真 mtime，日期锚点用固定 MtimeVfs
        // 语义锁在展开路径——时区偏差见 free.rs pdf_file_moddate_tokens 注。
        let mut vfs = MtimeVfs::default();
        vfs.mtimes.insert("a.tex", 0);
        vfs.mtimes.insert("b.tex", 951_782_400);
        vfs.mtimes.insert("c.tex", 1_769_904_000);
        let out = expand_vfs_erased(
            concat!(
                "\\pdffilemoddate{a.tex}|\\pdffilemoddate{b.tex}|",
                "\\pdffilemoddate{c.tex}|\\pdffilemoddate{missing.tex}"
            ),
            Box::new(vfs),
        )
        .unwrap();
        assert_eq!(
            out,
            "D:19700101000000Z|D:20000229000000Z|D:20260201000000Z|"
        );
        // \edef 语境就地展开（standalone.cls L909 比对链依赖）：
        let mut vfs2 = MtimeVfs::default();
        vfs2.mtimes.insert("a.tex", 951_782_400);
        let out2 = expand_vfs_erased(
            "\\edef\\t{\\pdffilemoddate{a.tex}}\\t",
            Box::new(vfs2),
        )
        .unwrap();
        assert_eq!(out2, "D:20000229000000Z");
        // 在场性探测（filemod.sty \iffilemod@direct）：已注册 → defined。
        assert_eq!(expand(r"\ifdefined\pdffilemoddate T\else F\fi").unwrap(), "T");
    }

    #[test]
    fn pdffilemoddate_expandafter_and_edef_boundaries() {
        // filemod 的 expandafter 定界拆参；每个入口均锁 epoch 0 与缺文件。
        for source in [
            r"\def\name{a.tex}\def\parse#1\relax{[#1]}\expandafter\parse\pdffilemoddate{\name}\relax\expandafter\parse\pdffilemoddate{missing.tex}\relax",
            r"\edef\t{[\pdffilemoddate{a.tex}][\pdffilemoddate{missing.tex}]}\t",
        ] {
            let mut vfs = MtimeVfs::default();
            vfs.mtimes.insert("a.tex", 0);
            assert_eq!(expand_vfs_erased(source, Box::new(vfs)).unwrap(), "[D:19700101000000Z][]");
        }
        let mut e = Expander::new();
        let mut vfs = MtimeVfs::default();
        vfs.mtimes.insert("a.tex", 0);
        e.set_vfs(Box::new(vfs));
        e.run_source(r"\pdffilemoddate{a.tex}").unwrap();
        assert!(e.output().iter().all(|t| t.catcode() == Some(Catcode::Other)));
    }

    #[test]
    fn pdfuniformdeviate_stays_in_range_and_seed_is_readable() {
        // r 恒在 [0,n)；\pdfrandomseed 只读（写入走 \pdfsetrandomseed）
        let out = expand(
            r"\count0=\pdfuniformdeviate 7 \ifnum\count0<7 R\else BAD\fi \pdfsetrandomseed 42 \number\pdfrandomseed",
        )
        .unwrap();
        assert_eq!(out, "R42");
        // 同种子 → 同序列（确定性可复现；真 pdfTeX 为随机源——偏差记录报告 §15.3）
        assert_eq!(
            expand(r"\pdfsetrandomseed 9 \pdfuniformdeviate 100 \pdfuniformdeviate 100").unwrap(),
            expand(r"\pdfsetrandomseed 9 \pdfuniformdeviate 100 \pdfuniformdeviate 100").unwrap()
        );
    }

    #[test]
    fn pdfshellescape_and_elapsedtime_are_safe_defaults() {
        // 无 shell escape、无计时器：恒 0（l3kernel \c_sys_shell_escape_int /
        // \sys_timer: 按非 LuaTeX 分支无条件读取）
        assert_eq!(
            expand(r"\ifnum\pdfshellescape=0 SAFE\else SHELL\fi \ifnum\pdfelapsedtime=0 IDLE\else RAN\fi")
                .unwrap(),
            "SAFEIDLE"
        );
    }

    #[test]
    fn shellescape_primitive_restricted_mode_value_one() {
        // \shellescape：pdfTeX 原语（restricted \write18 模式 = 1，log 首行
        // `restricted \write18 enabled` 即此位）。l3kernel \c_sys_shell_escape_int
        // （expl3-code L8309-8318 经 \tex_shellescape:D 定义）与 minted/fvextra
        // 载入链必经——缺注册即 Undefined → Missing number 连锁
        //（2026-10-22 实锤：13 包宏包回归矩阵全 NO-DVI 栈溢出，根因即此）。
        // \tex_shellescape:D 是 l3kernel 改名别名，同槽。
        assert_eq!(expand(r"\number\shellescape").unwrap(), "1");
        assert_eq!(expand(r"\ifnum\shellescape>0 RES\else NOR\fi").unwrap(), "RES");
    }

    #[test]
    fn pdfcreationdate_uses_pdf_datetime_format() {
        // D:YYYYMMDDHHMMSSZ（\time 只有分钟精度 → 秒恒 00）。2026-10-28 与
        // \pdffilemoddate 统一：都写 UTC + `Z`，不再带真 pdfTeX 的 `'00'` 尾段。
        let out = expand(r"\pdfcreationdate").unwrap();
        assert!(out.starts_with("D:2"), "创建日期应为 2xxx 年：{out}");
        assert!(out.ends_with('Z'), "PDF 日期串收尾：{out}");
        assert_eq!(out.len(), 17, "D: + 14 位 + Z：{out}");
    }

    #[test]
    fn pdf_date_strings_share_utc_shape() {
        // 同族形态锁（2026-10-28）：\pdfcreationdate 与 \pdffilemoddate 同构——
        // 均为 D:<14 位数字>Z，无时区偏移尾段（`'00'`）。
        let creation = expand(r"\pdfcreationdate").unwrap();
        let mut vfs = MtimeVfs::default();
        vfs.mtimes.insert("a.tex", 0);
        let moddate = expand_vfs_erased(r"\pdffilemoddate{a.tex}", Box::new(vfs)).unwrap();
        for (name, s) in [
            ("pdfcreationdate", creation.as_str()),
            ("pdffilemoddate", moddate.as_str()),
        ] {
            assert!(s.starts_with("D:"), "{name} 前缀：{s}");
            assert!(s.ends_with('Z'), "{name} 收尾：{s}");
            assert_eq!(s.len(), 17, "{name} 长度（D:+14 位+Z）：{s}");
            assert!(!s.contains('\''), "{name} 不应带偏移尾段：{s}");
            assert!(
                s[2..16].bytes().all(|b| b.is_ascii_digit()),
                "{name} 数字段：{s}"
            );
        }
    }

    #[test]
    fn latex_engine_check_aggregate_gate_passes() {
        // latex.ltx L1122 原形：四探针聚合 >0（NTex 只注册 pdftex 族 → 单探针真）
        let src = "\\ifnum0%\n  \\ifdefined\\pdffilesize 1\\fi\n  \\ifdefined\\filesize 1\\fi\n  \\ifdefined\\luatexversion\\ifnum\\luatexversion>94 1\\fi\\fi\n  \\ifdefined\\kanjiskip 1\\fi\n  >0 PASS\\else REJECT\\fi";
        assert_eq!(expand(src).unwrap(), "PASS");
    }

    #[test]
    fn pdf_primitives_work_in_numexpr_and_the() {
        // expl3 \int_eval:n（= \number\numexpr）与 \the 路径
        assert_eq!(
            expand(r"\number\numexpr\pdftexversion+\pdfoutput\relax").unwrap(),
            "140"
        );
        assert_eq!(expand(r"\the\pdfoutput|\the\pdftexversion").unwrap(), "0|140");
    }

    fn expand_xetex(src: &str) -> Result<String> {
        let mut e = Expander::with_identity(EngineIdentity::XeTeX);
        e.run_source(src)?;
        Ok(e.output()
            .iter()
            .map(|t| t.charcode().and_then(char::from_u32).unwrap_or('\u{FFFD}'))
            .collect())
    }

    #[test]
    fn xetex_identity_gates_primitives_and_keeps_uchar_undefined() {
        // PdfTeX 默认身份：XeTeX 原语与 \Umathcode/\suppressfontnotfounderror 保持未定义
        let probe = concat!(
            r"\ifdefined\XeTeXversion T\else F\fi",
            r"\ifdefined\XeTeXrevision T\else F\fi",
            r"\ifdefined\Ucharcat T\else F\fi",
            r"\ifdefined\Umathcode T\else F\fi",
            r"\ifdefined\suppressfontnotfounderror T\else F\fi",
            r"\ifdefined\Uchar T\else F\fi",
            r"\ifdefined\pdftexversion T\else F\fi",
        );
        assert_eq!(expand(probe).unwrap(), "FFFFFFT");
        // XeTeX 身份：开放 XeTeX 族与 \Umathcode/\suppressfontnotfounderror，
        // 屏蔽 \pdftexversion 族，且刻意保持 \Uchar 未定义（使 load-unicode-data 早退）。
        assert_eq!(expand_xetex(probe).unwrap(), "TTTTTFF");
        assert_eq!(
            expand_xetex(r"\XeTeXversion\XeTeXrevision|\Ucharcat65 11|\the\suppressfontnotfounderror")
                .unwrap(),
            "0.999998|A|0"
        );
    }

    #[test]
    fn umathcode_writes_classic_mathcodes_and_respects_group_scope() {
        // GT (xetex -ini): \Umathcode97=7 2 98 -> \the\mathcode97 = 29282 (0x7262)
        assert_eq!(
            expand_xetex(
                r"\Umathcode97=7 2 98 \the\mathcode97|\begingroup\Umathcode97=0 0 97 \the\mathcode97\endgroup|\the\mathcode97"
            )
            .unwrap(),
            "29282|97|29282"
        );
        // \global\Umathcode 跨组持久；超 8-bit 槽（fam>15 或 slot>255）正常消费参数不破坏经典表
        assert_eq!(
            expand_xetex(
                r"\begingroup\global\Umathcode97=7 2 98 \Umathcode97=7 16 98 \Umathcode97=7 1 300 \endgroup\the\mathcode97"
            )
            .unwrap(),
            "29282"
        );
    }

    #[test]
    fn suppressfontnotfounderror_silences_missing_font_and_binds_nullfont() {
        // NoFontLoader 恒报错；\suppressfontnotfounderror=1 时静默绑定 \nullfont 且随组恢复
        let mut e = Expander::with_identity(EngineIdentity::XeTeX);
        e.run_source(
            r"\begingroup\suppressfontnotfounderror=1 \font\f=nosuchfont\relax \ifx\f\nullfont N\else Y\fi\endgroup|\the\suppressfontnotfounderror",
        )
        .unwrap();
        let out: String = e
            .output()
            .iter()
            .map(|t| t.charcode().and_then(char::from_u32).unwrap_or('\u{FFFD}'))
            .collect();
        let mut sink = e.take_sink();
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        assert_eq!(out, "N|0");
        assert!(
            !sink.transcript.contains("! Font"),
            "suppressfontnotfounderror=1 不得报 Font not loadable：{}",
            sink.transcript
        );

        // 恢复 0 后再次加载缺字应照常报错
        let mut e2 = Expander::with_identity(EngineIdentity::XeTeX);
        e2.run_source(r"\font\f=nosuchfont ").unwrap();
        let mut sink2 = e2.take_sink();
        let sink2 = sink2.as_any_mut().downcast_mut::<VecSink>().unwrap();
        assert!(
            sink2.transcript.contains("! Font nosuchfont not loadable"),
            "suppressfontnotfounderror=0 应报缺字错：{}",
            sink2.transcript
        );
    }

    #[test]
    fn initex_default_sfcode_uppercase_is_999() {
        // tex.web @<Initialize the catcode tables@> & GT (pdftex/xetex -ini): A..Z = 999, 其余 = 1000
        assert_eq!(
            expand(r"\the\sfcode`A|\the\sfcode`Z|\the\sfcode`a").unwrap(),
            "999|999|1000"
        );
    }

    #[test]
    fn xetex_font_name_syntax_strips_brackets_and_features() {
        let (_, _, calls) =
            font_run(r#"\font\a="[lmroman10-regular.otf]:mapping=tex-text;" \font\b="kpse:lmroman10-bold/OT:+liga" "#)
                .unwrap();
        assert_eq!(calls[0].0, "lmroman10-regular.otf");
        assert_eq!(calls[1].0, "lmroman10-bold");
    }

    #[test]
    fn xetex_cjk_primitives_identity_gated() {
        let probe = concat!(
            r"\ifdefined\XeTeXcharclass T\else F\fi",
            r"\ifdefined\XeTeXinterchartokenstate T\else F\fi",
            r"\ifdefined\XeTeXinterchartoks T\else F\fi",
            r"\ifdefined\XeTeXcharglyph T\else F\fi",
            r"\ifdefined\XeTeXglyphbounds T\else F\fi",
            r"\ifdefined\Uchar T\else F\fi",
        );
        assert_eq!(expand(probe).unwrap(), "FFFFFF");
        assert_eq!(expand_xetex(probe).unwrap(), "TTTTTF");
    }

    #[test]
    fn xetex_charclass_write_read_scope_and_bounds() {
        // 默认 0，组内局部赋值出组恢复，\global 穿透并使组内旧存档失效（retaining），支持无 `=` 与数字语境
        assert_eq!(
            expand_xetex(concat!(
                r"\the\XeTeXcharclass`A|",
                r#"\XeTeXcharclass"4E00 = 1 \the\XeTeXcharclass"4E00|"#,
                r#"{\XeTeXcharclass"4E00 = 2 \the\numexpr\XeTeXcharclass"4E00+10\relax}|"#,
                r#"\the\XeTeXcharclass"4E00|"#,
                r"{\XeTeXcharclass`A 5 \global\XeTeXcharclass`A=7 \the\XeTeXcharclass`A}|",
                r"\the\XeTeXcharclass`A",
            ))
            .unwrap(),
            "0|1|12|1|7|7"
        );
        // 越界字符码与越界类号报错恢复，不改变原值（0..=4096 合法，4096 = char_class_ignored）
        let mut e = Expander::with_identity(EngineIdentity::XeTeX);
        e.run_source(
            r"\XeTeXcharclass`A=3 \XeTeXcharclass-1=1 \XeTeXcharclass`A=4097 \XeTeXcharclass`M=4096 \the\XeTeXcharclass`A|\the\XeTeXcharclass`M",
        )
        .unwrap();
        let out: String = e
            .output()
            .iter()
            .map(|t| t.charcode().and_then(char::from_u32).unwrap_or('\u{FFFD}'))
            .collect();
        let mut sink = e.take_sink();
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        assert_eq!(out, "3|4096");
        assert!(sink.transcript.contains("Bad character code (-1)"));
        assert!(sink.transcript.contains("Bad character class (4097)"));
    }

    #[test]
    fn xetex_interchartoks_read_write_scope_and_firing() {
        // 读写、\toks 复制、\XeTeXinterchartoks 互相复制、组作用域与 \global retaining
        assert_eq!(
            expand_xetex(concat!(
                r"[\the\XeTeXinterchartoks 0 1]|",
                r"{\XeTeXinterchartoks 0 1={ab}\the\XeTeXinterchartoks 0 1}|",
                r"[\the\XeTeXinterchartoks 0 1]|",
                r"{\XeTeXinterchartoks 1 2={lo}\global\XeTeXinterchartoks 1 2={hi}}",
                r"\XeTeXinterchartoks 1 3=\XeTeXinterchartoks 1 2 ",
                r"\the\XeTeXinterchartoks 1 3|",
                r"{\XeTeXinterchartokenstate=1 \the\XeTeXinterchartokenstate}|",
                r"\the\XeTeXinterchartokenstate",
            ))
            .unwrap(),
            "[]|ab|[]|hi|1|0"
        );

        // 水平模式字符类转移触发（含 Boundary=4095、类间转移、宏抓取字符重入、\char 连续性）
        #[derive(Debug, Default)]
        struct HModeSink {
            inner: VecSink,
        }
        impl crate::sink::CoreSink for HModeSink {
            fn token(&mut self, tok: Token) -> Result<()> {
                self.inner.token(tok)
            }
            fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
                self
            }
            fn as_any_ref(&self) -> &dyn std::any::Any {
                self
            }
            fn mode_code(&self) -> i64 {
                2
            }
        }
        impl crate::sink::FontSink for HModeSink {}
        impl crate::sink::MathSink for HModeSink {}
        impl crate::sink::BoxSink for HModeSink {}
        impl crate::sink::AlignSink for HModeSink {}
        impl crate::sink::PageSink for HModeSink {}
        impl crate::sink::IoSink for HModeSink {
            fn write16(&mut self, msg: String) -> Result<()> {
                self.inner.write16(msg)
            }
        }
        impl TokenSink for HModeSink {}
        let mut e = Expander::with_identity(EngineIdentity::XeTeX);
        e.set_sink(Box::new(HModeSink::default()));
        e.run_source(concat!(
            r"\XeTeXcharclass`A=1 \XeTeXcharclass`B=2 ",
            r"\def\wrap#1{\immediate\write16{W:#1}#1}",
            r"\XeTeXinterchartoks 4095 1={\immediate\write16{B->1}\begingroup\XeTeXinterchartoks 4095 1={\relax}\wrap}",
            r"\XeTeXinterchartoks 1 2={\immediate\write16{1->2}}",
            r"\XeTeXinterchartoks 2 4095={\immediate\write16{2->B}\endgroup}",
            r"\XeTeXinterchartoks 1 4095={\immediate\write16{1->B}\endgroup}",
            r"\XeTeXinterchartokenstate=1 ",
            r"A\char`B \relax",
        ))
        .unwrap();
        let mut sink = e.take_sink();
        let hs = sink.as_any_mut().downcast_mut::<HModeSink>().unwrap();
        let tr = &hs.inner.transcript;
        assert!(tr.contains("B->1\nW:A\n1->2\n2->B\n"), "unexpected trace: {tr}");
    }

    /// 回归锁（review P1-2，GT 通道：`~/.local/bin/xelatex` TeX Live 2026，
    /// 探针 `/tmp/r4b-probe/probe_a1_a2.tex`、`probe_a1_detail.tex`、`probe_a7_b.tex`、`probe_a8.tex`）：
    /// 1) 仅 `prev_class == Boundary` 按 `backed_up_char` 抑制边界入口重入；
    ///    `1->2={X}`（X=3）、`3->2={\kern1pt\relax}` 排 `AB` 时，注入 `X` 后回放 `B` 仍触发 `3->2` 且不重入 `B->2`；
    /// 2) 边界回放同理：`2->B={X}`、`3->B={\kern1pt}` 排 `B\relax` 依次触发 `2->B`、`B->3`、`3->B`；
    /// 3) 字符转移回推归一化字符 token（`\let\a=A` → letter A，`\let\p=+` / `\chardef\c=`A` / `\char`A` → other），
    ///    钩子内重定义 `\a` 不影响本次回放（`\a\a` 输出 `AZ`）；
    /// 4) 边界后置钩子回推原 cs token（`\let\r=\relax` 在 `1->B` 内 `\def\r{Z}` 后 `A\r` 输出 `AZ`）；
    /// 5) `char_class_ignored = 4096` 不改 `prev_class`，且紧接边界时抑制后置钩子。
    #[test]
    fn xetex_interchartoks_p1_2_backed_up_normalization_and_chains() {
        #[derive(Debug, Default)]
        struct HModeKernSink {
            inner: VecSink,
            kerns: Vec<i64>,
        }
        impl crate::sink::CoreSink for HModeKernSink {
            fn token(&mut self, tok: Token) -> Result<()> {
                self.inner.token(tok)
            }
            fn kern(&mut self, width: i64) -> Result<()> {
                self.kerns.push(width);
                Ok(())
            }
            fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
                self
            }
            fn as_any_ref(&self) -> &dyn std::any::Any {
                self
            }
            fn mode_code(&self) -> i64 {
                2
            }
        }
        impl crate::sink::FontSink for HModeKernSink {}
        impl crate::sink::MathSink for HModeKernSink {}
        impl crate::sink::BoxSink for HModeKernSink {}
        impl crate::sink::AlignSink for HModeKernSink {}
        impl crate::sink::PageSink for HModeKernSink {}
        impl crate::sink::IoSink for HModeKernSink {
            fn write16(&mut self, msg: String) -> Result<()> {
                self.inner.write16(msg)
            }
        }
        impl TokenSink for HModeKernSink {}

        fn run_hmode(src: &str) -> (String, String, Vec<i64>) {
            let mut e = Expander::with_identity(EngineIdentity::XeTeX);
            e.set_sink(Box::new(HModeKernSink::default()));
            e.run_source(src).unwrap();
            let mut sink = e.take_sink();
            let hs = sink.as_any_mut().downcast_mut::<HModeKernSink>().unwrap();
            let out: String = hs
                .inner
                .tokens
                .iter()
                .filter_map(|t| t.charcode().and_then(char::from_u32))
                .collect();
            (out, hs.inner.transcript.clone(), hs.kerns.clone())
        }

        // 1) A1: 1->2={X} (X=3), 3->2={\kern 1pt\relax}, B->2, B->3 on AB
        let (out, tr, kerns) = run_hmode(concat!(
            r"\XeTeXcharclass`A=1 \XeTeXcharclass`B=2 \XeTeXcharclass`X=3 ",
            r"\XeTeXinterchartoks 1 2={\immediate\write16{<1->2>}X}",
            r"\XeTeXinterchartoks 3 2={\immediate\write16{<3->2>}\kern 1pt\relax}",
            r"\XeTeXinterchartoks 4095 2={\immediate\write16{<B->2>}}",
            r"\XeTeXinterchartoks 4095 3={\immediate\write16{<B->3>}}",
            r"\XeTeXinterchartokenstate=1 ",
            r"AB",
        ));
        assert_eq!(out, "AXB");
        assert_eq!(tr, "<1->2>\n<B->3>\n<3->2>\n");
        assert_eq!(kerns, vec![65536]);

        // 2) A2: 2->B={X} (X=3), 3->B={\kern 1pt}, B->3 on B\relax
        let (out, tr, kerns) = run_hmode(concat!(
            r"\XeTeXcharclass`B=2 \XeTeXcharclass`X=3 ",
            r"\XeTeXinterchartoks 2 4095={\immediate\write16{<2->B>}X}",
            r"\XeTeXinterchartoks 3 4095={\immediate\write16{<3->B>}\kern 1pt}",
            r"\XeTeXinterchartoks 4095 3={\immediate\write16{<B->3>}}",
            r"\XeTeXinterchartokenstate=1 ",
            r"B\relax",
        ));
        assert_eq!(out, "BX");
        assert_eq!(tr, "<2->B>\n<B->3>\n<3->B>\n");
        assert_eq!(kerns, vec![65536]);

        // 3a) A3 peek: normalization of \let letter / \let other / \chardef / \char
        let (_, tr, _) = run_hmode(concat!(
            r"\XeTeXcharclass`A=1 \XeTeXcharclass`+=1 ",
            r"\def\peek#1{\immediate\write16{<PEEK:\meaning#1>}}",
            r"\let\a=A \let\p=+ \chardef\c=`A ",
            r"\XeTeXinterchartoks 4095 1={\immediate\write16{<B->1>}\def\a{Z}\peek}",
            r"\XeTeXinterchartokenstate=1 ",
            r"\a\relax\p\relax\c\relax\char`A \relax",
        ));
        assert_eq!(
            tr,
            "<B->1>\n<PEEK:the letter A>\n<B->1>\n<PEEK:the character +>\n<B->1>\n<PEEK:the character A>\n<B->1>\n<PEEK:the character A>\n"
        );

        // 3b) A7 redef: hook redefines \a to Z, backed-up first token still typesets A, second expands to Z
        let (out, tr, _) = run_hmode(concat!(
            r"\XeTeXcharclass`A=1 \let\a=A",
            r"\XeTeXinterchartoks 4095 1={\immediate\write16{<B->1>}\def\a{Z}}",
            r"\XeTeXinterchartokenstate=1 ",
            r"\a\a",
        ));
        assert_eq!(out, "AZ");
        assert_eq!(tr, "<B->1>\n");

        // 4) A4: B->1={X} (X=3), 3->1={\write} on A — fires B->1 then 3->1, does not loop on B->1
        let (out, tr, _) = run_hmode(concat!(
            r"\XeTeXcharclass`A=1 \XeTeXcharclass`X=3 ",
            r"\XeTeXinterchartoks 4095 1={\immediate\write16{<B->1>}X}",
            r"\XeTeXinterchartoks 3 1={\immediate\write16{<3->1>}}",
            r"\XeTeXinterchartokenstate=1 ",
            r"A",
        ));
        assert_eq!(out, "XA");
        assert_eq!(tr, "<B->1>\n<3->1>\n");

        // 5) A5: post-char boundary backs up original cs token (redef takes effect)
        let (out, tr, _) = run_hmode(concat!(
            r"\XeTeXcharclass`A=1 \let\r=\relax ",
            r"\XeTeXinterchartoks 1 4095={\immediate\write16{<1->B>}\def\r{Z}}",
            r"\XeTeXinterchartokenstate=1 ",
            r"A\r",
        ));
        assert_eq!(out, "AZ");
        assert_eq!(tr, "<1->B>\n");

        // 6) A6/A8: char_class_ignored = 4096 preserves prev_class across M, suppresses post-char hook before boundary
        let (out, tr, _) = run_hmode(concat!(
            r"\XeTeXcharclass`A=1 \XeTeXcharclass`B=2 \XeTeXcharclass`M=4096 ",
            r"\XeTeXinterchartoks 1 2={\immediate\write16{<1->2>}}",
            r"\XeTeXinterchartoks 1 4095={\immediate\write16{<1->B>}}",
            r"\XeTeXinterchartoks 4095 2={\immediate\write16{<B->2>}}",
            r"\XeTeXinterchartokenstate=1 ",
            r"AMB\relax AM\relax B",
        ));
        assert_eq!(out, "AMBAMB");
        assert_eq!(tr, "<1->2>\n<B->2>\n");
    }

    #[test]
    fn xetex_charglyph_and_glyphbounds_queries_and_errors() {
        #[derive(Debug)]
        struct MockNativeLoader;
        impl FontLoader for MockNativeLoader {
            fn load(&mut self, name: &str, _at: Option<i64>, _scaled: Option<i64>) -> Result<u32> {
                Ok(if name.ends_with(".otf") { 1 } else { 2 })
            }
            fn char_code_limit(&mut self, font: u32) -> u32 {
                if font == 1 { 0x10_FFFF } else { 255 }
            }
            fn char_glyph(&mut self, font: u32, ch: u32) -> Option<u32> {
                if font != 1 {
                    return None;
                }
                Some(match ch {
                    0xFF0C => 273,
                    65 => 34,
                    _ => 0,
                })
            }
            fn glyph_bound(&mut self, font: u32, edge: u8, gid: u32) -> Option<i64> {
                if font != 1 {
                    return None;
                }
                Some(match (edge, gid) {
                    (1, 273) => 125_829,
                    (3, 273) => 453_509,
                    _ => 0,
                })
            }
        }
        let mut e = Expander::with_identity(EngineIdentity::XeTeX);
        e.set_font_loader(Box::new(MockNativeLoader));
        e.run_source(concat!(
            r"\font\f=mock.otf \f ",
            r#"\the\XeTeXcharglyph"FF0C|\the\XeTeXcharglyph"10FFFE|"#,
            r#"\the\XeTeXglyphbounds 1 \XeTeXcharglyph"FF0C|"#,
            r#"\the\XeTeXglyphbounds 3 \XeTeXcharglyph"FF0C|"#,
            r"\the\XeTeXglyphbounds 0 273|",
            r"\font\t=cmr10 \t \the\XeTeXcharglyph`A",
        ))
        .unwrap();
        let out: String = e
            .output()
            .iter()
            .map(|t| t.charcode().and_then(char::from_u32).unwrap_or('\u{FFFD}'))
            .collect();
        let mut sink = e.take_sink();
        let sink = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
        assert_eq!(out, "273|0|1.92pt|6.92pt|0.0pt273|0");
        assert!(sink.transcript.contains("requires an edge index from 1 to 4"));
        assert!(sink.transcript.contains("not a native platform font"));
    }

    #[test]
    fn xecjk_supporting_fixes_caret_the_font_meaning_and_gluestretch() {
        // 1) \utfinputmode=1 下 ^^^^xxxx / ^^^^^xxxxx 解码为 Unicode 码位
        assert_eq!(
            expand_xetex(r"\utfinputmode=1 \number`^^^^ac00|\number`^^^^^20000").unwrap(),
            "44032|131072"
        );
        // 2) \meaning 遵守 \escapechar，且区分 \chardef 与 \let-to-other
        assert_eq!(
            expand(concat!(
                r"\protected\def\p{}",
                r"{\escapechar=`/ \meaning\p}|",
                r"\chardef\cd=125\expandafter\let\expandafter\lo\string}",
                r"\let\eg=}",
                r"\if\eg\lo T\else F\fi|",
                r"\if\eg\cd T\else F\fi|",
                r"\meaning\cd|\meaning\lo",
            ))
            .unwrap(),
            "/protected macro:->|T|F|\\char\"7D|the character }"
        );
        // 3) \gluestretch / \glueshrink 在整数上下文按 sp 读回
        assert_eq!(
            expand(r"\skip0=1pt plus 2sp minus 3sp \number\gluestretch\skip0|\number\glueshrink\skip0")
                .unwrap(),
            "2|3"
        );
        // 4) \advance 目标扫描位就地步进条件原语
        assert_eq!(
            expand(r"\count0=10 \iftrue\advance\fi\count0 5 \the\count0").unwrap(),
            "15"
        );
        // 5) \the\font 返回当前字体选择器 cs（nullfont / 已加载字体）
        assert_eq!(
            expand(r"\expandafter\ifx\the\font\nullfont N\else Y\fi").unwrap(),
            "N"
        );
    }

    /// 回归锁（review P1-3，GT 通道：`~/.local/bin/xelatex` TeX Live 2026，
    /// 探针 `/tmp/r4b-probe/probe_a7_b.tex`、`probe_b2.tex`）：
    /// `\the\font` / `\the<font>` 返回按 FontId 固定的冻结字体选择器（tex.web `font_id_base+f`）：
    /// 1) 原名 `\f` 重定义（`\font\f=cmr7` / `\def\f{...}`）不影响已保存的 `\saved`；
    /// 2) 组内定义字体、`\xdef\gsaved{\the\font}` 出组后仍可选中该字体并支持 `\fontname`/`\fontdimen`；
    /// 3) 字符串化/显示（`\meaning`/`\string`/`\detokenize`/`\message`/`\escapechar=-1`）
    ///    一律呈现字体标识符名，绝不泄漏 `\u{0}F<id>` 内部槽前缀；
    /// 4) 冻结字体选择器不可被 `\def`/`\let`/`\font` 覆写（报 `! Missing control sequence inserted.`）；
    /// 5) `\nullfont` 被 `\def\nullfont{HACK}` 覆写后，`\the\font` 仍返回固定 `\nullfont` 选择器。
    #[test]
    fn the_font_returns_frozen_font_selector_p1_3() {
        #[derive(Debug, Default)]
        struct MultiFontLoader {
            fonts: Vec<String>,
        }
        impl FontLoader for MultiFontLoader {
            fn load(&mut self, name: &str, _at: Option<i64>, _scaled: Option<i64>) -> Result<u32> {
                if let Some(pos) = self.fonts.iter().position(|n| n == name) {
                    return Ok((pos + 1) as u32);
                }
                self.fonts.push(name.to_owned());
                Ok(self.fonts.len() as u32)
            }
        }

        let run = |src: &str| -> (String, String) {
            let mut e = Expander::new();
            e.set_font_loader(Box::new(MultiFontLoader::default()));
            e.run_source(src).unwrap();
            let out: String = e
                .output()
                .iter()
                .filter_map(|t| t.charcode().and_then(char::from_u32))
                .collect();
            let mut sink = e.take_sink();
            let vs = sink.as_any_mut().downcast_mut::<VecSink>().unwrap();
            (out, vs.transcript.clone())
        };

        // 1) \f 重绑定为 cmr7 后，\saved 仍选中 cmr10，\meaning/\string/\detokenize/\message 均显示 \f
        let (out, tr) = run(concat!(
            r"\font\f=cmr10 \f",
            r"\edef\saved{\the\font}",
            r"\font\f=cmr7 ",
            r"\message{MSG:\the\font}",
            r"M:\meaning\saved|",
            r"S:\expandafter\string\saved|",
            r"D:\detokenize\expandafter{\saved}|",
            r"FN:\expandafter\fontname\saved|",
            r"NEW:\fontname\f|",
            r"SAME:\expandafter\ifx\saved\f T\else F\fi|",
            r"SEL:\saved\fontname\font|",
            r"THEF:\edef\tf{\the\f}\expandafter\fontname\tf",
        ));
        assert_eq!(
            out,
            r"M:macro:->\f |S:\f|D:\f |FN:cmr10|NEW:cmr7|SAME:F|SEL:cmr10|THEF:cmr7"
        );
        assert!(tr.contains(r"MSG:\f "), "unexpected transcript: {tr}");
        assert!(!out.contains('\0') && !tr.contains('\0'), "NUL leaked!");

        // 2) 组内定义 \g=cmr12，\xdef\gsaved{\the\font} 出组后依然生效且不泄 \0F
        let (out, _) = run(concat!(
            r"{\font\g=cmr12 \g \xdef\gsaved{\the\font}}",
            r"\meaning\gsaved|",
            r"\expandafter\fontname\gsaved|",
            r"\gsaved\fontname\font|",
            r"{\escapechar=-1 \expandafter\string\gsaved}",
        ));
        assert_eq!(out, r"macro:->\g |cmr12|cmr12|g");

        // 3) 冻结选择器不可被 \def / \let / \font 覆写（报 Missing control sequence inserted），
        // 且按 tex.web L22802（if cur_cs=0 then back_input）消费丢弃被拒的冻结 cs、不残留后续参数
        let (out, tr) = run(concat!(
            r"\font\f=cmr10 \f \edef\s{\the\font}",
            r"\expandafter\def\s{HACK}",
            r"\expandafter\let\s=\relax",
            r"\expandafter\font\s=cmr7 ",
            r"|\expandafter\fontname\s|",
            r"\s\fontname\font",
        ));
        assert_eq!(out, "|cmr10|cmr10", "unexpected out: {out}");
        assert_eq!(
            tr.matches("! Missing control sequence inserted.").count(),
            3,
            "expected 3 Missing control sequence errors, got: {tr}"
        );
        assert!(
            !tr.contains("not loadable") && !tr.contains("<to be read again>"),
            "frozen cs recovery must consume token cleanly without empty font name or read-again: {tr}"
        );
        assert!(!out.contains('\0') && !tr.contains('\0'), "NUL leaked!");

        // 4) \nullfont 被普通 \def 覆写后，\the\font 仍返回固定 nullfont 选择器，且可切换回 nullfont
        let (out, _) = run(concat!(
            r"\nullfont\def\nullfont{HACK}",
            r"\edef\nf{\the\font}",
            r"\meaning\nf|\expandafter\string\nf|\expandafter\meaning\nf|",
            r"\font\f=cmr10 \f\nf\expandafter\ifx\the\font\f F\else T\fi",
        ));
        assert_eq!(out, r"macro:->\nullfont |\nullfont|select font nullfont|T");
    }

    /// r5 阻塞项 1 回归锁（tex.web L22789-22805 `get_r_token`）：
    /// - 冻结 cs（`cur_cs > frozen_control_sequence`）报错后**消费丢弃**（不回推、无 `<to be read again>`），
    ///   以 `\inaccessible` 完整消费后续参数/赋值源/字体名/数字/宏体，不泄漏残流（对照 xelatex GT `probe_rec.tex`）；
    /// - 负向边界：非 cs（`cur_cs == 0`）仍须**回推**（`<to be read again>` 可见，被拒 token 留在输入流）。
    #[test]
    fn frozen_cs_error_recovery_and_non_cs_boundary_r5() {
        #[derive(Debug, Default)]
        struct MultiFontLoader {
            fonts: Vec<String>,
        }
        impl FontLoader for MultiFontLoader {
            fn load(&mut self, name: &str, _at: Option<i64>, _scaled: Option<i64>) -> Result<u32> {
                if name.contains('=') {
                    return Err(Error::invalid_input("font not found"));
                }
                if let Some(pos) = self.fonts.iter().position(|n| n == name) {
                    return Ok((pos + 1) as u32);
                }
                self.fonts.push(name.to_owned());
                Ok(self.fonts.len() as u32)
            }
        }

        let run = |src: &str| -> (String, String, Expander) {
            let mut e = Expander::new();
            e.set_font_loader(Box::new(MultiFontLoader::default()));
            e.run_source(src).unwrap();
            let out: String = e
                .output()
                .iter()
                .filter_map(|t| t.charcode().and_then(char::from_u32))
                .collect();
            let tr = e.transcript().to_string();
            (out, tr, e)
        };
        // 转录中全部 `! ` 错误首行（有序），用于锁定「错误集合与计数」而不是子串存在性。
        let error_lines = |tr: &str| -> Vec<String> {
            tr.lines()
                .filter(|l| l.starts_with("! "))
                .map(|l| l.trim_end().to_string())
                .collect()
        };
        const MCS: &str = "! Missing control sequence inserted.";

        // --- 正向（冻结 cs 消费丢弃，完整消费参数，零残流泄漏） ---

        // 1) \expandafter\font\s=cmr7：`=cmr7` 被当作字体名吃掉，\f/\the\font 均仍为 cmr10
        let (out, tr, e) = run(concat!(
            r"\font\f=cmr10 \f \edef\s{\the\font}\edef\before{\the\font}",
            r"\expandafter\font\s=cmr7 ",
            r"AFTER1|\fontname\font|\meaning\f|\expandafter\fontname\s",
            r"|\edef\after{\the\font}\ifx\before\after SAME\else DIFF\fi",
        ));
        assert_eq!(out, "AFTER1|cmr10|select font cmr10|cmr10|SAME");
        assert_eq!(error_lines(&tr), vec![MCS.to_string()], "tr={tr}");
        assert!(tr.contains("<inserted text> \n                \\inaccessible \n"), "tr={tr}");
        assert!(!tr.contains("<to be read again>"), "frozen cs must not back_input: {tr}");
        assert!(!tr.contains("not loadable"), "cmr7 must load cleanly: {tr}");
        assert!(!out.contains('\0') && !tr.contains('\0'), "NUL leaked");
        // cmr7 赋给 \inaccessible 后，font_cs_names 中不得含 \0
        assert!(
            e.font_cs_names_ref()
                .iter()
                .flatten()
                .all(|n| !n.contains('\0')),
            "font_cs_names leaked NUL: {:?}",
            e.font_cs_names_ref()
        );
        assert_eq!(
            e.font_cs_names_ref().get(2).and_then(|s| s.as_deref()),
            Some("inaccessible")
        );

        // 2) \expandafter\let\s=\relax：`=\relax` 被完整消费，\f 与 \s 未被改为 \relax
        let (out, tr, _) = run(concat!(
            r"\font\f=cmr10 \f \edef\s{\the\font}",
            r"\expandafter\let\s=\relax ",
            r"AFTER2|\meaning\f|\expandafter\meaning\s",
        ));
        assert_eq!(out, "AFTER2|select font cmr10|select font cmr10");
        assert_eq!(error_lines(&tr), vec![MCS.to_string()], "tr={tr}");
        assert!(!tr.contains("<to be read again>"), "tr={tr}");

        // 3) \expandafter\def\s{X}：`{X}` 被当宏体吃掉，X 不排进版面
        let (out, tr, _) = run(concat!(
            r"\font\f=cmr10 \f \edef\s{\the\font}",
            r"\expandafter\def\s{X}",
            r"AFTER3|\expandafter\fontname\s|\meaning\f",
        ));
        assert_eq!(out, "AFTER3|cmr10|select font cmr10");
        assert_eq!(error_lines(&tr), vec![MCS.to_string()], "tr={tr}");
        assert!(!tr.contains("<to be read again>"), "tr={tr}");

        // 4) \expandafter\chardef\s 65：`65` 被当字符码吃掉
        let (out, tr, _) = run(concat!(
            r"\font\f=cmr10 \f \edef\s{\the\font}",
            r"\expandafter\chardef\s 65 ",
            r"AFTER4|\expandafter\fontname\s",
        ));
        assert_eq!(out, "AFTER4|cmr10");
        assert_eq!(error_lines(&tr), vec![MCS.to_string()], "tr={tr}");
        assert!(!tr.contains("<to be read again>"), "tr={tr}");

        // 5) \expandafter\futurelet\s XY 与 \countdef\s 10
        let (out, tr, _) = run(concat!(
            r"\font\f=cmr10 \f \edef\s{\the\font}",
            r"\expandafter\futurelet\s XY",
            r"\expandafter\countdef\s 10 ",
            r"|AFTER5|\expandafter\fontname\s",
        ));
        assert_eq!(out, "XY|AFTER5|cmr10");
        assert_eq!(error_lines(&tr), vec![MCS.to_string(), MCS.to_string()], "tr={tr}");
        assert!(!tr.contains("<to be read again>"), "tr={tr}");

        // 6) \read / \readline 对冻结 cs 同样消费丢弃：拆成两个独立用例，各自在冻结读取之后
        //    再读一行并断言内容为 line2 —— 证明被拒的冻结读取各消费**恰好一行**（不少读/多读）。
        for (mac, mr) in [("doread", r"\read 0 to #1"), ("doreadline", r"\readline 0 to #1")] {
            let mut vfs = ntex_io::MemVfs::new();
            vfs.insert("r5in.txt", b"line1\nline2\n".to_vec());
            let mut e = Expander::new();
            e.set_vfs(Box::new(vfs));
            e.set_font_loader(Box::new(MultiFontLoader::default()));
            e.run_source(&format!(
                concat!(
                    r"\font\f=cmr10 \f \edef\s{{\the\font}}",
                    r"\def\{mac}#1{{{mr}}}",
                    r"\openin0=r5in.txt\relax",
                    r"\expandafter\{mac}\s",
                    r"\read 0 to \next ",
                    r"\closein0 ",
                    r"AFTER6|\expandafter\meaning\s|\expandafter\meaning\next|\expandafter\fontname\s",
                ),
                mac = mac,
                mr = mr,
            ))
            .unwrap();
            let out: String = e
                .output()
                .iter()
                .filter_map(|t| t.charcode().and_then(char::from_u32))
                .collect();
            let tr = e.transcript().to_string();
            assert_eq!(
                out, "AFTER6|select font cmr10|the letter line2 |cmr10",
                "case {mac}"
            );
            assert_eq!(error_lines(&tr), vec![MCS.to_string()], "case {mac} tr={tr}");
            assert!(!tr.contains("<to be read again>"), "case {mac} tr={tr}");
        }

        // --- 负向边界（非 cs 仍须回推 + <to be read again> 可见） ---

        // 7) \def 123{X}END 与 \def{X}END：被拒非 cs 回推，完成 \inaccessible 定义
        let (out, tr, _) = run(r"\def 123{X}END");
        assert_eq!(out, "END");
        assert_eq!(error_lines(&tr), vec![MCS.to_string()], "tr={tr}");
        assert!(tr.contains("<to be read again> \n                   1\n"), "tr={tr}");

        let (out, tr, _) = run(r"\def{X}END");
        assert_eq!(out, "END");
        assert_eq!(error_lines(&tr), vec![MCS.to_string()], "tr={tr}");
        assert!(tr.contains("<to be read again> \n                   {\n"), "tr={tr}");

        // 8) \let a=xZ：a 回推成为右值，=xZ 留在流里被后续排版
        let (out, tr, _) = run(r"\let a=xZ");
        assert_eq!(out, "=xZ");
        assert_eq!(error_lines(&tr), vec![MCS.to_string()], "tr={tr}");
        assert!(tr.contains("<to be read again> \n                   a\n"), "tr={tr}");

        // 9) \chardef 1=65Z：1 回推成为 charcode，=65Z 留在流里被后续排版（GT probe_noncs）
        let (out, tr, _) = run(r"\chardef 1=65Z");
        assert_eq!(out, "=65Z");
        assert_eq!(error_lines(&tr), vec![MCS.to_string()], "tr={tr}");
        assert!(tr.contains("<to be read again> \n                   1\n"), "tr={tr}");

        // 10) \font 1=cmr7 Z：1 回推并入字体名 1=cmr7（非 cmr7；GT probe_noncs）
        let (out, tr, _) = run(r"\font 1=cmr7 Z");
        assert_eq!(out, "Z");
        assert_eq!(
            error_lines(&tr),
            vec![
                MCS.to_string(),
                "! Font 1=cmr7 not loadable: Metric (TFM) file not found.".to_string(),
            ],
            "tr={tr}"
        );
        assert!(tr.contains("<to be read again> \n                   1\n"), "tr={tr}");
        assert!(tr.contains("Font 1=cmr7 not loadable"), "tr={tr}");
    }

    /// r5 阻塞项 2 回归锁：内部槽身份隔离（`InternTable::intern_internal`）。
    /// 普通用户经 `\catcode0=12 \csname ^^@F<id>\endcsname` 构造的同名 cs 绝不被误判为冻结槽、
    /// 不与已创建的内部字体选择器别名化、不经 `resolve_cs_name` 改写为字体名或 `FONT`；
    /// 并且 `.fmt` v27 `export_state`/`import_state` 往返后二者身份均完整保持。
    #[test]
    fn frozen_font_internal_slot_isolation_and_fmt_compat_r5() {
        #[derive(Debug, Default)]
        struct MultiFontLoader {
            fonts: Vec<String>,
        }
        impl FontLoader for MultiFontLoader {
            fn load(&mut self, name: &str, _at: Option<i64>, _scaled: Option<i64>) -> Result<u32> {
                if let Some(pos) = self.fonts.iter().position(|n| n == name) {
                    return Ok((pos + 1) as u32);
                }
                self.fonts.push(name.to_owned());
                Ok(self.fonts.len() as u32)
            }
        }

        // 1) 构造与不存在的 FontId 123 以及已存在的 FontId 1 / FontId 0 同前缀的用户 cs
        let mut e = Expander::new();
        e.set_font_loader(Box::new(MultiFontLoader::default()));
        e.run_source(concat!(
            r"\font\f=cmr10 \f \edef\s{\the\font}",
            r"\catcode0=12 ",
            r"\expandafter\def\csname ^^@F123\endcsname{OK}",
            r"\expandafter\def\csname ^^@F1\endcsname{USER1}",
            r"\expandafter\def\csname ^^@F0\endcsname{USER0}",
            r"M123:\expandafter\meaning\csname ^^@F123\endcsname|",
            r"U123:\csname ^^@F123\endcsname|",
            r"M1:\expandafter\meaning\csname ^^@F1\endcsname|",
            r"U1:\csname ^^@F1\endcsname|",
            r"M0:\expandafter\meaning\csname ^^@F0\endcsname|",
            r"U0:\csname ^^@F0\endcsname|",
            r"MS:\meaning\s|",
            r"FS:\expandafter\fontname\s|",
            r"THE:\edef\sb{\the\font}\ifx\s\sb SAME\else DIFF\fi",
        ))
        .unwrap();
        let out: String = e
            .output()
            .iter()
            .filter_map(|t| t.charcode().and_then(char::from_u32))
            .collect();
        let tr = e.transcript().to_string();
        assert_eq!(
            out,
            r"M123:macro:->OK|U123:OK|M1:macro:->USER1|U1:USER1|M0:macro:->USER0|U0:USER0|MS:macro:->\f |FS:cmr10|THE:SAME"
        );
        assert!(tr.is_empty(), "expected zero errors for user ^^@F cs, got: {tr}");

        // 2) 未加载任何字体时（cur_font=0 nullfont），\the\font 与用户 ^^@F0 互不干扰
        let mut e0 = Expander::new();
        e0.run_source(concat!(
            r"\catcode0=12 ",
            r"\expandafter\def\csname ^^@F0\endcsname{Z0}",
            r"\edef\nf{\the\font}",
            r"\meaning\nf|\csname ^^@F0\endcsname",
        ))
        .unwrap();
        let out0: String = e0
            .output()
            .iter()
            .filter_map(|t| t.charcode().and_then(char::from_u32))
            .collect();
        assert_eq!(out0, r"macro:->\nullfont |Z0");
        assert!(e0.transcript().is_empty(), "tr={}", e0.transcript());

        // 3) v27 export_state -> import_state 往返：冻结槽仍冻结、用户同名槽仍为普通宏
        let state = e.export_state();
        let mut e2 = Expander::new();
        e2.set_font_loader(Box::new(MultiFontLoader::default()));
        e2.import_state(state);
        e2.run_source(concat!(
            r"\catcode0=12 ",
            r"\expandafter\def\s{FAIL}",
            r"AFTER|\meaning\s|\expandafter\fontname\s|",
            r"\csname ^^@F123\endcsname|\csname ^^@F1\endcsname|",
            r"\expandafter\def\csname ^^@F1\endcsname{REDEF}\csname ^^@F1\endcsname",
        ))
        .unwrap();
        let out2: String = e2
            .output()
            .iter()
            .filter_map(|t| t.charcode().and_then(char::from_u32))
            .collect();
        let tr2 = e2.transcript().to_string();
        assert_eq!(out2, r"AFTER|macro:->\f |cmr10|OK|USER1|REDEF");
        assert_eq!(
            tr2.matches("! Missing control sequence inserted.").count(),
            1,
            "frozen selector must remain frozen after fmt import, tr={tr2}"
        );

        // 4) 已知 v27 线格式边界（见 expand/mod.rs `import_state` 注释）：用户定义的
        //    `\u{0}inaccessible` 槽在 export→import 往返后按名字被认作内部槽，用户
        //    `\csname` 查找入口丢失（内部 eqtb 槽仍是原宏）。v27 线格式无 internal 位图，
        //    这是已知限制；v28 显式携带位图后本断言应改为身份保持。
        let mut eu = Expander::new();
        eu.run_source(concat!(
            r"\catcode0=12 \expandafter\def\csname ^^@inaccessible\endcsname{OK}",
            r"\expandafter\meaning\csname ^^@inaccessible\endcsname",
        ))
        .unwrap();
        let out_before: String = eu
            .output()
            .iter()
            .filter_map(|t| t.charcode().and_then(char::from_u32))
            .collect();
        // 往返前用户槽确实是宏 `\u{0}inaccessible`，且无任何报错
        assert_eq!(out_before, "macro:->OK");
        assert!(!eu.transcript().to_string().contains("! "), "tr={}", eu.transcript());
        let su = eu.export_state();
        let mut eu2 = Expander::new();
        eu2.import_state(su);
        eu2.run_source(r"\catcode0=12 \expandafter\meaning\csname ^^@inaccessible\endcsname")
            .unwrap();
        let outu: String = eu2
            .output()
            .iter()
            .filter_map(|t| t.charcode().and_then(char::from_u32))
            .collect();
        assert!(!eu2.transcript().to_string().contains("! "), "tr={}", eu2.transcript());
        // TeX `\csname` 对未定义名字按 relax 定义（tex.web eq_define text_cs,relax）→ 输出 `\relax`
        assert_eq!(outu, "\\relax", "v27 known limitation changed: {outu:?}");
    }

    /// r5 阻塞项 3 回归锁：所有用户可见诊断/错误上下文/errhelp/tracingcommands 均经
    /// `resolve_cs_name`，绝不把内部槽名 `\0F<id>` 泄入转录或输出。
    #[test]
    fn frozen_font_diagnostics_no_nul_leak_r5() {
        #[derive(Debug, Default)]
        struct SimpleFontLoader;
        impl FontLoader for SimpleFontLoader {
            fn load(&mut self, _name: &str, _at: Option<i64>, _scaled: Option<i64>) -> Result<u32> {
                Ok(1)
            }
        }

        // 1) \expandafter\csname\the\font\endcsname -> Missing endcsname inserted 显示 \f
        let mut e = Expander::new();
        e.set_font_loader(Box::new(SimpleFontLoader));
        e.run_source(concat!(
            r"\font\f=cmr10 \f ",
            r"\expandafter\csname\the\font\endcsname",
        ))
        .unwrap();
        let tr = e.transcript().to_string();
        assert!(
            tr.contains("! Missing endcsname inserted.\n<to be read again>\n \\f\n"),
            "expected \\f in Missing endcsname context, got: {tr:?}"
        );
        assert!(!tr.contains('\0') && !tr.contains("\0F"), "NUL leaked: {tr:?}");

        // 2) \errhelp 含冻结字体选择器（errorstopmode 打出 `? \f `）
        let mut e = Expander::new();
        e.set_font_loader(Box::new(SimpleFontLoader));
        e.set_misc_int(crate::param::MISC_INTERACTION_MODE, 3);
        e.run_source(concat!(
            r"\font\f=cmr10 \f ",
            r"\errhelp=\expandafter{\the\font}",
            r"\errmessage{BOOM}",
        ))
        .unwrap();
        let tr = e.transcript().to_string();
        assert!(tr.contains("! BOOM."), "missing BOOM error: {tr:?}");
        assert!(tr.contains("? \\f \n\n"), "expected \\f in errhelp, got: {tr:?}");
        assert!(!tr.contains('\0') && !tr.contains("\0F"), "NUL leaked: {tr:?}");

        // 3) 通用错误上下文 trace_tok_simple（\count0=\the\font -> Missing number <to be read again> \f）
        let mut e = Expander::new();
        e.set_font_loader(Box::new(SimpleFontLoader));
        e.run_source(concat!(
            r"\font\f=cmr10 \f ",
            r"\count0=\the\font ",
        ))
        .unwrap();
        let tr = e.transcript().to_string();
        assert!(tr.contains("! Missing number, treated as zero."), "tr={tr:?}");
        assert!(
            tr.contains("<to be read again> \n                   \\f\n"),
            "expected \\f in trace_tok_simple read-again, got: {tr:?}"
        );
        assert!(!tr.contains('\0') && !tr.contains("\0F"), "NUL leaked: {tr:?}");

        // 4) 条件关系符报错（cond.rs）+ \tracingcommands（mod.rs）均显示 \f、无 NUL
        let mut e = Expander::new();
        e.set_font_loader(Box::new(SimpleFontLoader));
        e.run_source(concat!(
            r"\font\f=cmr10 \f ",
            r"\ifnum 1 \the\font 2 \fi",
            r"\tracingcommands=1 \the\font \tracingcommands=0",
        ))
        .unwrap();
        let tr = e.transcript().to_string();
        assert!(tr.contains("! Missing = inserted for \\ifnum."), "tr={tr:?}");
        assert!(tr.contains("{\\f}") || tr.contains(": \\f}"), "expected \\f in tracingcommands: {tr:?}");
        assert!(!tr.contains('\0') && !tr.contains("\0F"), "NUL leaked: {tr:?}");
    }

    // ── 按域拆分的测试子模块（R2 纯移动，helper 留主文件走 super::* 链） ──
    mod tests_macro { include!("tests_macro.rs"); }
    // 刀L：halign preamble 展开臂 + 参数文本/定义体 outer 恢复（TRIP l.363 链）。
    mod tests_align_l { include!("tests_alignL.rs"); }
    mod tests_scan { include!("tests_scan.rs"); }
    mod tests_expr { include!("tests_expr.rs"); }
    mod tests_cond { include!("tests_cond.rs"); }
    mod tests_io_write { include!("tests_io_write.rs"); }
    mod tests_insert_alloc { include!("tests_insert_alloc.rs"); }
    mod tests_diag { include!("tests_diag.rs"); }
    mod tests_break17 { include!("tests_break17.rs"); }
    mod tests_bytecode18 { include!("tests_bytecode18.rs"); }
    mod tests_pdf_image { include!("tests_pdf_image.rs"); }

    // 刀H：凸出/字体扩展原语族（rpcode/lpcode/pdfmatch/pdffontexpand）。
    mod tests_protrusion { include!("tests_protrusion.rs"); }
    mod tests_errhelp { include!("tests_errhelp.rs"); }
    // 刀M：\message 必选 `{` 位条件就地求值 + 消息文本 xpand 构成（TRIP l.419）。
    mod tests_message_scan { include!("tests_message_scan.rs"); }
}


