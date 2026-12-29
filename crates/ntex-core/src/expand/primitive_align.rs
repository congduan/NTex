// 对齐与特殊节点原语 dispatcher。
//
// 主题：对齐（Valign/Halign/NoAlign/Cr/CrCr/MathChoice/DiscMinus/Span/Omit）、
// marks 族（Mark/Marks/TopMarks/.../TopMark/...）、特殊节点
// （Special/Discretionary/Insert/VAdjust）。
//
// 维护约定（与 expand/mod.rs 既有 include! 链一致）：
// - 仅 `impl Expander { ... }` 块，无 use / 无模块声明；
// - 入口 `dispatch_align(prim: Primitive)` 由 `primitive.rs` 主 match 委托；
// - 函数 1:1 来自 `exec_primitive` 主 match，零行为变化。

impl Expander {
    /// 对齐与特殊节点原语 dispatcher。
    pub(super) fn dispatch_align(&mut self, prim: Primitive) -> Result<()> {
        match prim {
            // M4-5 对齐：\halign/\valign（tex.web init_align + scan_spec）。
            // scan_box_spec 取 `to`/`spread`；`{` 由 scan_left_brace 消费并开
            // 对齐帧（preamble 扫描；见 align.rs）。sink 侧 align_begin 设
            // pending_kind=Align，随 `{`…… 实际由 align_start 静默开组、
            // 组关闭走 end_group（layout 在 group_end(Align) 做 fin_align）。
            Primitive::Valign | Primitive::Halign => {
                // S6 模式合法性（tex.web main_control 的大 case 键是
                // `abs(mode)+cur_cmd`）：合法位 vmode/hmode(mmode)+halign、
                // hmode(mmode)+valign；其余是**路由**而非直接开对齐。
                if self.align_mode_route(prim)? {
                    return Ok(());
                }
                // 可选 `to <dimen>`/`spread <dimen>` 规格（同 \hbox 的 scan_box_spec；
                // TRIP L332 `\halign to 0pt{...}`、L407 `\halign to 1truemm...`）
                let (to, spread) = self.scan_box_spec()?;
                self.sink.box_spec(to, spread)?;
                let is_h = prim == Primitive::Halign;
                self.sink.align_begin(is_h)?;
                // `{`（tex.web scan_spec 的 scan_left_brace：缺失报
                // "Missing { inserted"）
                self.align_scan_left_brace()?;
                self.align_start(is_h)
            }
            // M4-5：\noalign 到达 dispatcher = 非行边界（合法位由
            // align_peek_next 消费；tex.web no_align case 的错误路径）
            Primitive::NoAlign => {
                self.write_error_help(
                    "Misplaced \\noalign.",
                    "\\noalign only allowed right between rows of an alignment.\n",
                );
                Ok(())
            }
            // M4-5：\cr 到达 dispatcher = 模板注入阶段或非对齐上下文
            // （raw 扫描的 \cr 由 align_on_token 拦截做 Insert v_j）
            Primitive::Cr => {
                self.write_error_help(
                    "Misplaced \\cr.",
                    "I'm guessing that you meant to end an alignment.\n\
                     Sorry... The \\cr that I just found was not preceded by\n\
                     an appropriate \\halign or \\valign.\n",
                );
                Ok(())
            }
            // M4-5：\span 到达 dispatcher = 模板注入阶段或非对齐上下文
            // （raw 扫描的 \span 由 align_on_token 拦截）
            Primitive::Span => {
                self.write_error_help(
                    "Misplaced \\span.",
                    "I'm guessing that you meant to end an alignment.\n\
                     Sorry... The \\span that I just found was not in an\n\
                     appropriate \\halign or \\valign.\n",
                );
                Ok(())
            }
            // \mathchoice{D}{T}{S}{SS}：扫描后把四个组重新送入主循环，
            // 让各分支在独立数学组中执行，再由排版器保存四份 mlist。
            // TeX 语义（tex.web scan_left_brace + build_choices）：每个分支强制以
            // `{` 开头，非 `{`（含 `}`/单 token）报 "Missing { inserted." 并把
            // token 放回、隐含插入 `{` 后收集到下一个 `}`（TRIP L438
            // `\mathchoice{}a}{A|{}}{\mathchoice}`）。
            Primitive::MathChoice => {
                let mut branches = Vec::with_capacity(4);
                for _ in 0..4 {
                    branches.push(self.scan_mathchoice_branch()?);
                }
                let in_math = self.sink.math_code_applies();
                self.sink.math_choice_begin()?;
                if !in_math {
                    return Ok(());
                }
                let mut tokens = Vec::new();
                for branch in branches {
                    tokens.push(Token::char(Catcode::BeginGroup, b'{' as u32));
                    tokens.extend(branch);
                    tokens.push(Token::char(Catcode::EndGroup, b'}' as u32));
                }
                self.emit_tokens(tokens)
            }
            // ETRIP 冲刺：\special{<general text>}：whatsit 节点（内容只收集不排版）。
            // 走 `special()` 通道与延迟 \write 的 whatsit 分型：前者 shipout 经
            // DVI xxx 落后端，后者写流不进 DVI（tex.web 两套出口）。
            Primitive::Special => {
                let toks = self.scan_group_contents(None)?;
                // TeX expands a special's general text when it is shipped out.
                // Resolve it here while the current macro state is available;
                // merely keeping character tokens strips every control sequence
                // from graphicx's `pdf:image ...` payload.
                let text = self.expand_to_string(&toks)?;
                self.sink.special(text)
            }
            // ETRIP 冲刺：\discretionary{pre}{post}{replace}（断字节点）
            Primitive::Discretionary => {
                let pre = self.scan_group_contents(None)?;
                let post = self.scan_group_contents(None)?;
                let replace = self.scan_group_contents(None)?;
                self.sink
                    .discretionary(pre, post, replace, self.intern.lookup("kern"))
            }
            // \insert<regnum>{...}（tex.web begin_insert_or_adjust）：类号扫入
            // saved(0)，开 insert_group 后**组体由主循环在内部垂直模式排版**——
            // 此前体按 general text 收集不执行，脚注文本永远进不了字体排版管线
            // （广度测试 P0 #2）。`{` 由主循环读、begin_group 消费 pending_kind。
            Primitive::Insert => {
                let class = self.scan_register_index()?;
                self.sink.insert_begin(class)
            }
            // \vadjust{<vertical material>}（tex.web begin_insert_or_adjust）：
            // 不在 VM 侧吞 general text，交给排版器开内部垂直组执行组体。
            Primitive::VAdjust => self.sink.vadjust(Vec::new()),
            // M4-5：\crcr 到达 dispatcher = Misplaced（raw 的 \crcr 由
            // align_on_token 拦截；行边界冗余 \crcr 由 align_peek_next 忽略）
            Primitive::CrCr => {
                self.write_error_help(
                    "Misplaced \\crcr.",
                    "I'm guessing that you meant to end an alignment.\n\
                     Sorry... The \\crcr that I just found was not preceded by\n\
                     an appropriate \\halign or \\valign.\n",
                );
                Ok(())
            }
            // \-（断字断点）：tex.web disc_node；pre 为当前字体的 hyphenchar，
            // post/replace 为空。hyphenchar 越界/负数时仍插入空 discretionary。
            Primitive::DiscMinus => {
                let hyphen = self
                    .hyphenchars
                    .get(&self.cur_font)
                    .copied()
                    .unwrap_or(self.params.defaulthyphenchar);
                let pre = if (0..=i64::from(crate::token::MAX_CHARCODE)).contains(&hyphen) {
                    vec![Token::char(Catcode::Other, hyphen as u32)]
                } else {
                    Vec::new()
                };
                self.sink.discretionary(pre, Vec::new(), Vec::new(), None)
            }
            // M4-5：\omit 到达 dispatcher = 非列首（合法位由 align_init_col
            // 的 peek 消费；tex.web omit case）
            Primitive::Omit => {
                self.write_error_help(
                    "Misplaced \\omit.",
                    "I expect to see \\omit only after tab marks or the\n\
                     cr of an alignment. Presumably, I just found one\n\
                     somewhere else.\n",
                );
                Ok(())
            }
            // ETRIP 冲刺：\mark{<text>}（mark 节点）；e-TeX \marks<n>{<text>}
            Primitive::Mark | Primitive::Marks => {
                let class = if prim == Primitive::Marks {
                    let mut class = self.scan_number()?;
                    // e-TeX：marks class 走 register-code 语义（etrip.tex L208
                    // `\marks-1{-1}\marks32768{32768}`）：越界报 "! Bad register
                    // code (N)." 并钳 0（同 countdef 五连——write_error_help 错误块：
                    // ! 消息 / read-again token（数字后下一个 token `{`）/ l.N 两行 /
                    // help 2 行，逐行对齐参考 etrip.log l.153-167）。
                    if !(0..REGISTER_COUNT as i64).contains(&class) {
                        self.write_error_help(
                            &format!("Bad register code ({class})."),
                            "A register number must be between 0 and 32767.\n\
                             I changed this one to zero.\n",
                        );
                        class = 0;
                    }
                    Some(class)
                } else {
                    None
                };
                // tex.web make_mark uses scan_toks(false,true): expand during
                // scanning, then retain the resulting tokens and their catcodes.
                self.scan_left_brace()?;
                self.unread(Token::char(Catcode::BeginGroup, b'{' as u32));
                let toks = self.scan_group_contents_xpand(true)?;
                // The text is only for showbox diagnostics; never expand again.
                let mut shown = Vec::new();
                for &tok in &toks {
                    detokenize_token(
                        tok,
                        &self.intern,
                        self.params.misc[34],
                        &self.catcodes,
                        &self.font_cs_names,
                        &mut shown,
                    );
                }
                let text: String = shown
                    .into_iter()
                    .filter_map(|t| t.charcode().and_then(char::from_u32))
                    .collect();
                self.sink.mark_tokens(class, toks, text)
            }
            // ETRIP 冲刺：e-TeX marks 族查询原语（可展开）。主循环/\edef 等执行上下文
            // 走此处（emit_tokens 压回输入流）；扫描上下文（宏参数收集/\edef 等）由
            // expand_once 的同构分支处理——两处语义一致：scan_number 取 class →
            // sink 查询 → 原样回流所存 token 列表。
            Primitive::TopMarks
            | Primitive::FirstMarks
            | Primitive::BotMarks
            | Primitive::SplitFirstMarks
            | Primitive::SplitTopMarks
            | Primitive::SplitBotMarks => {
                let class = self.scan_number()?;
                let tokens = match prim {
                    Primitive::TopMarks => self.sink.topmarks_tokens(class),
                    Primitive::FirstMarks => self.sink.firstmarks_tokens(class),
                    Primitive::BotMarks => self.sink.botmarks_tokens(class),
                    Primitive::SplitFirstMarks => self.sink.splitfirstmarks_tokens(class),
                    Primitive::SplitTopMarks => self.sink.splittopmarks_tokens(class),
                    Primitive::SplitBotMarks => self.sink.splitbotmarks_tokens(class),
                    _ => unreachable!("marks 族已在上层 match 穷举"),
                };
                self.emit_tokens(tokens)
            }
            // TRIP 补全批次：TeX 版 marks 查询（\topmark 等，无 class 参数，class 0）
            Primitive::TopMark
            | Primitive::FirstMark
            | Primitive::BotMark
            | Primitive::SplitFirstMark
            | Primitive::SplitBotMark => {
                let tokens = match prim {
                    Primitive::TopMark => self.sink.topmarks_tokens(0),
                    Primitive::FirstMark => self.sink.firstmarks_tokens(0),
                    Primitive::BotMark => self.sink.botmarks_tokens(0),
                    Primitive::SplitFirstMark => self.sink.splitfirstmarks_tokens(0),
                    _ => self.sink.splitbotmarks_tokens(0),
                };
                self.emit_tokens(tokens)
            }
            other => Err(Error::internal(format!(
                "未接入 dispatch_align 的原语 {other:?}"
            ))),
        }
    }
}
