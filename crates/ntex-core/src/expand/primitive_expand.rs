// 可展开原语 dispatcher。
//
// 主题：表达式原语（NumExpr/Dimexpr/Glueexpr/Muexpr）+ 整数与版本
// （Number/ETeXVersion/ETeXRevision）+ 文本转换（String_/Meaning/JobName/
// Csname/EndCsname）+ e-TeX 控制（Protected/Unless/Scantokens/Detokenize/
// Unexpanded）+ 只读整数与胶水分量（InputLineNo/CurrentGroupLevel/.../
// PageTotal/.../GlueStretchOrder/.../LastPenalty/InsertPenalties）+ Mu↔Glue
// 转换（MuToGlue/GlueToMu）+ 报错（ErrMessage）。
//
// 维护约定（与 expand/mod.rs 既有 include! 链一致）：
// - 仅 `impl Expander { ... }` 块，无 use / 无模块声明；
// - 入口 `dispatch_expandable(prim: Primitive)` 由 `primitive.rs` 主 match 委托；
// - 函数 1:1 来自 `exec_primitive` 主 match，零行为变化。

impl Expander {
    /// 可展开原语 dispatcher。
    pub(super) fn dispatch_expandable(&mut self, prim: Primitive) -> Result<()> {
        match prim {
            Primitive::NumExpr => {
                // 裸用（`\numexpr \dimexpr ...` 错误用例）：TeX 报错并恢复
                let t = self
                    .fetch()?
                    .ok_or_else(|| Error::invalid_input("\\numexpr 后缺少参数"))?
                    .0;
                if !self.expr_start_ok(ExprKind::Num, t)? {
                    self.unread(t);
                    self.report_error("You can't use \\numexpr in vertical mode.");
                    return Ok(());
                }
                self.unread(t);
                let v = self.eval_int_expression()?;
                self.emit_tokens(emit_count(v))
            }
            // M4-5 e-TeX 扩展：\dimexpr/\glueexpr 可展开求值（\the 上下文由 the_tokens 直接读取）
            Primitive::Dimexpr => {
                let t = self
                    .fetch()?
                    .ok_or_else(|| Error::invalid_input("\\dimexpr 后缺少参数"))?
                    .0;
                if !self.expr_start_ok(ExprKind::Dim, t)? {
                    self.unread(t);
                    self.report_error("You can't use \\dimexpr in vertical mode.");
                    return Ok(());
                }
                self.unread(t);
                let v = self.eval_dimen_expression()?;
                self.emit_tokens(emit_dimen(v))
            }
            Primitive::Glueexpr => {
                let t = self
                    .fetch()?
                    .ok_or_else(|| Error::invalid_input("\\glueexpr 后缺少参数"))?
                    .0;
                if !self.expr_start_ok(ExprKind::Glue, t)? {
                    self.unread(t);
                    self.report_error("You can't use \\glueexpr in vertical mode.");
                    return Ok(());
                }
                self.unread(t);
                let g = self.eval_glue_expression(false)?;
                self.emit_tokens(emit_glue(g))
            }
            Primitive::Muexpr => {
                let t = self
                    .fetch()?
                    .ok_or_else(|| Error::invalid_input("\\muexpr 后缺少参数"))?
                    .0;
                if !self.expr_start_ok(ExprKind::Mu, t)? {
                    self.unread(t);
                    self.report_error("You can't use \\muexpr in vertical mode.");
                    return Ok(());
                }
                self.unread(t);
                let g = self.eval_glue_expression(true)?;
                self.emit_tokens(emit_glue(g))
            }
            // \csname...\endcsname：构造控制序列（TeX 可展开原语）
            Primitive::Csname => self.exec_csname(),
            Primitive::EndCsname => {
                self.report_error("Extra \\endcsname.");
                Ok(())
            }
            // \number<number>：整数十进制展开（TeX 可展开原语）
            Primitive::Number => {
                let v = self.scan_number()?;
                self.emit_tokens(emit_count(v))
            }
            // 内部量：\eTeXversion/\eTeXrevision 可展开（\the 上下文由 the_tokens 读取）
            Primitive::ETeXVersion => self.emit_tokens(emit_count(2)),
            Primitive::ETeXRevision => {
                // e-TeX 2.6：revision 展开为 ".6"（版本号"2.6"的后半段，前导点用于 etrip.tex
                // 的 `\def\1.#1#2\relax` 分隔参数解析）
                self.emit_tokens(
                    ".6"
                        .bytes()
                        .map(|b| Token::char(Catcode::Other, u32::from(b)))
                        .collect(),
                )
            }
            // LaTeX 兼容第八刀：pdfTeX 探测原语。只读整数单独出现展开为数字
            // （仿 \eTeXversion；数字上下文另有 scan.rs 直读臂）。
            p @ (Primitive::XeTeXVersion | Primitive::XeTeXRevision | Primitive::Ucharcat | Primitive::XeTeXFontType | Primitive::XeTeXCountVariations | Primitive::XeTeXOTCountScripts | Primitive::XeTeXOTCountLanguages | Primitive::XeTeXOTCountFeatures | Primitive::XeTeXOTScriptTag | Primitive::XeTeXOTLanguageTag | Primitive::XeTeXOTFeatureTag | Primitive::XeTeXFeatureName | Primitive::XeTeXSelectorName | Primitive::XeTeXIsExclusiveFeature) => {
                let tokens = self.xetex_tokens(p)?;
                self.emit_tokens(tokens)
            }
            Primitive::PdfTeXVersion => self.emit_tokens(emit_count(140)),
            Primitive::PdfTeXRevision => self.emit_tokens(emit_count(25)),
            Primitive::PdfShellEscape => self.emit_tokens(emit_count(0)),
            // \shellescape：pdfTeX restricted 模式=1（GT 对齐；l3kernel
            // \c_sys_shell_escape_int 依赖，单独出现可展开为数字）
            Primitive::ShellEscape => self.emit_tokens(emit_count(1)),
            Primitive::PdfElapsedTime => self.emit_tokens(emit_count(0)),
            Primitive::PdfRandomSeed => {
                self.emit_tokens(emit_count(self.params.misc[PDF_RANDOM_SEED_IDX]))
            }
            // 字符串量：\pdftexbanner/\pdfcreationdate（pdfTeX 可展开字符串）
            Primitive::PdfTeXBanner => self.emit_tokens(pdf_banner_tokens()),
            Primitive::PdfCreationDate => {
                let p = |q: Primitive| self.params.misc[int_param_index(q).expect("日期时间参数在 misc 表")];
                self.emit_tokens(pdf_creation_date_tokens(
                    p(Primitive::Day),
                    p(Primitive::Month),
                    p(Primitive::Year),
                    p(Primitive::Time),
                ))
            }
            // \pdfstrcmp{<text1>}{<text2>}：字符串比较 → -1/0/1（pdfTeX 可展开；
            // l3kernel L5129 无条件别名 \tex_strcmp:D，expl3 字符串比较全走这里）
            Primitive::PdfStrCmp => {
                let a = self.scan_group_contents_xpand(true)?;
                let b = self.scan_group_contents_xpand(true)?;
                let v = pdf_strcmp_value(
                    &a,
                    &b,
                    &self.intern,
                    self.params.misc[34],
                    &self.catcodes,
                    &self.font_cs_names,
                );
                self.emit_tokens(emit_count(v))
            }
            // 刀H：\pdfmatch{<pattern>}{<subject>} → 1=匹配 / 0=不匹配 /
            // -1=pattern 非法（GT 对拍 p1/p2 探针；microtype 用作
            // `\ifcase\pdfmatch{...}{...}\relax` 布尔门）。正则子集见
            // primitive_pdf_match.rs。
            Primitive::PdfMatch => {
                let pat = self.scan_group_contents_xpand(true)?;
                let subj = self.scan_group_contents_xpand(true)?;
                let esc = self.params.misc[34];
                let v = pdf_match_value(
                    &pdf_detokenize_bytes(
                        &pat,
                        &self.intern,
                        esc,
                        &self.catcodes,
                        &self.font_cs_names,
                    ),
                    &pdf_detokenize_bytes(
                        &subj,
                        &self.intern,
                        esc,
                        &self.catcodes,
                        &self.font_cs_names,
                    ),
                );
                self.emit_tokens(emit_count(v))
            }
            // \pdffilesize{<file>}：文件字节数；文件不存在展开为空
            // （l3kernel \file_full_name:n 以空返回判定"未找到"，pdfTeX 同语义）
            Primitive::PdfFileSize => {
                let name = self.scan_file_name()?;
                match self.vfs.read(&name) {
                    Ok(Some(bytes)) => self.emit_tokens(emit_count(bytes.len() as i64)),
                    Ok(None) => Ok(()),
                    Err(e) => Err(Error::io("VFS 读取", &name, e)),
                }
            }
            // standalone.cls/filemod 闭环（2026-10-26）：`\pdffilemoddate{<file>}`
            // → PDF 时间串（UTC + Z，GT 偏差见 free.rs 函数注）；文件不存在 →
            // 空展开（GT MISS=[] 实测，pdfTeX 同语义）。
            Primitive::PdfFileModDate => {
                let name = self.scan_file_name()?;
                match self.vfs.file_mtime(&name) {
                    Ok(Some(secs)) => self.emit_tokens(pdf_file_moddate_tokens(secs)),
                    Ok(None) => Ok(()),
                    Err(e) => Err(Error::io("VFS 读取", &name, e)),
                }
            }
            // minted/pdftexcmds 闭环（2026-10-25）：`\pdfmdfivesum{<text>}` /
            // `\pdfmdfivesum file <name>` → 32 字符大写 hex MD5。GT 语义
            // （pdflatex 健康通道 gt9/gta 探针实测）：实参展开后取字节摘要、
            // 单相直接产出（早期「两段式」判读出自 undefined-cs 错误恢复
            // 垃圾，已废弃）；file 变体文件不存在 → 空展开。
            Primitive::PdfMdfiveSum => {
                let is_file = self
                    .scan_keyword(|kw| kw == "file")?
                    .is_some();
                if is_file {
                    let name = self.scan_file_name()?;
                    match self.vfs.read(&name) {
                        Ok(Some(bytes)) => {
                            self.emit_tokens(pdf_text_tokens(&md5_hex_upper(&bytes)))
                        }
                        Ok(None) => Ok(()),
                        Err(e) => Err(Error::io("VFS 读取", &name, e)),
                    }
                } else {
                    let toks = self.scan_group_contents_xpand(true)?;
                    let text = pdf_detokenize_bytes(
                        &toks,
                        &self.intern,
                        self.params.misc[34],
                        &self.catcodes,
                        &self.font_cs_names,
                    );
                    self.emit_tokens(pdf_text_tokens(&md5_hex_upper(&text)))
                }
            }
            // \pdfuniformdeviate<n>：0 ≤ r < n（n ≤ 0 → 0）。确定性 LCG 推进
            // misc 64 种子（真 pdfTeX 为随机源；确定性可复现——偏差见报告 §15.3）
            Primitive::PdfUniformDeviate => {
                let n = self.scan_number()?;
                let state = self.params.misc[PDF_RANDOM_SEED_IDX] as u32;
                let next = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                self.params.misc[PDF_RANDOM_SEED_IDX] = i64::from(next);
                let r = if n <= 0 {
                    0
                } else {
                    i64::from((next >> 8) % (n as u32))
                };
                self.emit_tokens(emit_count(r))
            }
            // \string<token>：token 转文本（字符序列；TeX 可展开原语）。
            // 用 string_token（tex.web sprint_cs：控制词后**不**补空格；
            // \detokenize 才补——expl3 cs_to_str/cs_split 依赖无空格签名）。
            Primitive::String_ => {
                let t = self
                    .fetch()?
                    .ok_or_else(|| Error::invalid_input("\\string 后无 token"))?
                    .0;
                let mut buf = Vec::new();
                string_token(
                    t,
                    &self.intern,
                    self.params.misc[34],
                    &self.font_cs_names,
                    &mut buf,
                );
                self.emit_tokens(buf)
            }
            // \inputlineno 单独出现：no-op（恒 0；数字上下文由 scan_number 处理）
            Primitive::InputLineNo => Ok(()),
            // e-TeX 只读整数单独出现：no-op（数字上下文由 scan_number 读取）
            Primitive::CurrentGroupLevel
            | Primitive::CurrentGroupType
            | Primitive::LastNodeType
            | Primitive::CurrentIfLevel
            | Primitive::CurrentIfType
            | Primitive::CurrentIfBranch => Ok(()),
            // tex.web `alter_page_so_far`（L23249）：页面内部量在命令位是赋值
            // （scan_optional_equals + scan_normal_dimen + 写 page_so_far）——
            // longtable.sty L243/L289 `\pagegoal\dimen@` 即此形态，旧 no-op 泄
            // `\dimen@` 回主循环。`\predisplaysize` 仍按旧只读占位。
            Primitive::PageTotal | Primitive::PageGoal => self.exec_alter_page_so_far(prim),
            Primitive::PreDisplaySize => Ok(()),
            // ETRIP 冲刺：\errmessage{...} 报错到转录（plain.tex \error 宏的底层原语）。
            // tex.web issue_message（L23543）：scan_toks(false,true)——实参在
            // **扫描位**就地展开（xpand 臂每 token 位 get_x_token），undefined
            // cs 在扫描中即报错丢弃 → 先于消息本体（GT err1.tex 两错序：
            // Undefined control sequence → Custom failure；旧实现 scan 后经
            // expand_to_string 展开层静默吞掉坏 cs、只报一错）。条件机在扫描
            // 位步进、幸存不可展开 cs 按 detokenize 语义印名（scrbase
            // \scr@show@key@state@error 的 ifx/else/fi 分支文本仍按此印出）。
            // e-TeX：\errmessage 属 protected 抑制语境（与 \write 同——
            // expand_region 亦置此位），protected 宏不展开照旧印名。
            // 消息本体走 tex.web error() 全格式（两行上下文）；errhelp 内容
            // 仅 errorstopmode 停等打印（use_err_help 语义，GT 实测 nonstop
            // 转录无 help 行）。
            Primitive::ErrMessage => {
                self.suppress_expansion += 1;
                let scanned = self.scan_group_contents_xpand(true);
                self.suppress_expansion -= 1;
                let msg = scanned?;
                let text = self.expand_to_string(&msg)?;
                let help = if self.params.misc[crate::param::MISC_INTERACTION_MODE] == 3 {
                    self.errhelp_text()
                } else {
                    String::new()
                };
                self.write_error_stop_aware(&format!("{text}."), &help);
                Ok(())
            }
            // ETRIP 冲刺：\meaning<token>（可展开：token 含义文本）
            Primitive::Meaning => self.exec_meaning(),
            // e-TeX 胶水分量查询原语裸用（\gluestretchorder/\glueshrinkorder/
            // \gluestretch/\glueshrink）：TeX 报 "You can't use `\x' in <mode>
            // mode." 并恢复、不扫参数——etrip gluestretchorder 段 l.932/l.933
            // 各 2 个模式错（垂直模式裸用）。数值/\the/\ifnum 上下文由 scan.rs
            // /save.rs 先行处理，不达此分支；报错无 `<to be read again>` 段。
            Primitive::GlueStretchOrder
            | Primitive::GlueShrinkOrder
            | Primitive::GlueStretch
            | Primitive::GlueShrink => {
                let name = match prim {
                    Primitive::GlueStretchOrder => "gluestretchorder",
                    Primitive::GlueShrinkOrder => "glueshrinkorder",
                    Primitive::GlueStretch => "gluestretch",
                    _ => "glueshrink",
                };
                self.write_error_help_no_read_again(
                    &format!(
                        "You can't use `\\{name}' in {}.", self.sink.mode_name()
                    ),
                    "Sorry, but I'm not programmed to handle this case;\n\
                     I'll just pretend that you didn't ask for it.\n\
                     If you're in the wrong mode, you might be able to\n\
                     return to the right one by typing `I}' or `I$' or `I\\par'.\n",
                );
                Ok(())
            }
            // ETRIP 第二波：\mutoglue/\gluetomu 裸用（非胶水/数字上下文）——
            // TeX 报 "You can't use `\mutoglue' in vertical mode." 并恢复
            // （etrip L905：不扫参数；此前简化实现直接 scan 参数会吞掉后续
            // 输入，污染下一行 \skip1= 等赋值）。胶水上下文由 scan_glue_inner
            // 前导量分支先行处理，不达此分支。
            Primitive::MuToGlue | Primitive::GlueToMu => {
                let name = if matches!(prim, Primitive::MuToGlue) {
                    "mutoglue"
                } else {
                    "gluetomu"
                };
                self.write_error_help_no_read_again(
                    &format!(
                        "You can't use `\\{name}' in {}.",
                        self.sink.mode_name()
                    ),
                    "Sorry, but I'm not programmed to handle this case;\n\
                     I'll just pretend that you didn't ask for it.\n\
                     If you're in the wrong mode, you might be able to\n\
                     return to the right one by typing `I}' or `I$' or `I\\par'.\n",
                );
                Ok(())
            }
            // ETRIP 第二波：\lastpenalty 单独出现：no-op（数字上下文由 scan_number 读取）
            Primitive::LastPenalty => Ok(()),
            // ETRIP 冲刺：\jobname：作业名（宿主未设置时为 texput）。
            Primitive::JobName => self.emit_tokens(
                self.job_name
                    .bytes()
                    .map(|b| Token::char(Catcode::Other, u32::from(b)))
                    .collect(),
            ),
            // M4-5 e-TeX 展开扩展
            Primitive::Protected => {
                self.protected_pending = true;
                Ok(())
            }
            Primitive::Unless => {
                if diag_enabled("NTEX_IFX_TRACE") {
                    self.dump_input_stack("unless-expanded");
                }
                self.unless_pending = true;
                Ok(())
            }
            Primitive::Scantokens => self.exec_scantokens(),
            Primitive::Detokenize => self.exec_detokenize(),
            Primitive::Unexpanded => self.exec_unexpanded(),
            // TRIP 冲刺：\insertpenalties（int 只读——数字上下文由 scan_number 读取）
            Primitive::InsertPenalties => Ok(()),
            other => Err(Error::internal(format!(
                "未接入 dispatch_expandable 的原语 {other:?}"
            ))),
        }
    }

    /// tex.web `alter_page_so_far`（L23249）：页面 dimen 内部量赋值
    /// （`\pagegoal` / `\pagetotal` / `\pagefilllstretch` / `\pageshrink` /
    /// `\pagedepth`）：`scan_optional_equals` + `scan_normal_dimen` 后写
    /// `page_so_far[c]`（下标同 [`crate::sink::PageSink::page_dimen`]）。
    /// 实参必须消费——旧 no-op 把 dimen（如 `\z@`）泄回主循环。
    fn exec_alter_page_so_far(&mut self, prim: Primitive) -> Result<()> {
        let index = match prim {
            Primitive::PageGoal => 0,
            Primitive::PageTotal => 1,
            Primitive::PageFillLStretch => 5,
            Primitive::PageShrink => 6,
            Primitive::PageDepth => 7,
            _ => return Ok(()),
        };
        self.expect_equals()?;
        let v = self.scan_dimen()?;
        self.sink.set_page_dimen(index, v);
        Ok(())
    }
}
