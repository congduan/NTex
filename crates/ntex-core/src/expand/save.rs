impl Expander {
    /// 内部参数赋值（组作用域 + sink 镜像通知）。
    /// 值不变不 push；全局赋值使同槽的旧保存项失效（tex.web retaining）。
    fn assign_param(&mut self, kind: ParamKind, value: ParamValue) -> Result<()> {
        let global = self.is_global();
        if global {
            self.invalidate_saved_param(kind);
        }
        // \interactionmode（MiscInt 19，e-TeX）：全局参数（组内赋值不恢复——
        // etrip.tex L240 `{\interactionmode=3}` 全局生效）；非法值（<0 或 >3）
        // 钳制保持当前（etrip L236-238 \interactionmode=-1/4 后校验 nonstop 通过）。
        // 注意：`current interactionmode (l.N): X` 是 etrip.tex \3 宏的 \typeout，
        // 引擎不自动显示。
        if kind == ParamKind::MiscInt(19) {
            if let ParamValue::Number(v) = value {
                let cur = self.params.misc[19];
                let clamped = if (0..=3).contains(&v) { v } else { cur };
                if clamped != cur {
                    self.params.set(kind, ParamValue::Number(clamped));
                    self.sink.param_changed(kind, ParamValue::Number(clamped))?;
                }
                // 非法值（<0 或 >3）：e-TeX 报错（etrip L237-238 `\interactionmode=-1/4`
                // → `! Bad interaction mode (-1).` + show_context 两行 + help），
                // 然后钳制保持当前。
                if clamped != v {
                    self.sink.report_error(&format!("Bad interaction mode ({v})."));
                    self.report_error_context();
                    self.sink.write16(
                        "Modes are 0=batch, 1=nonstop, 2=scroll, and\n3=errorstop. Proceed, and I'll ignore this case.\n"
                            .to_owned(),
                    )?;
                }
                self.finish_assignment();
                return Ok(());
            }
        }
        // tex.web keeps `dead_cycles` as page-builder state, not a normal eqtb
        // parameter: even an explicit `\deadcycles=...` inside a group survives
        // the group. `\maxdeadcycles` remains a normal scoped integer.
        let always_global = kind == ParamKind::MiscInt(DEAD_CYCLES_IDX);
        if !global && !always_global && self.group_level > 0 && self.params.get(kind) != value {
            self.save_stack.push((
                self.group_level,
                SavedValue::Param {
                    kind,
                    prev: self.params.get(kind),
                    retained: false,
                },
            ));
        }
        // e-TeX \tracingassigns（misc 5）：参数赋值追踪（{changing X=old} 在
        // 赋值前（旧 misc5>0 才输出——\tracingassigns=1 本身只有 into）；
        // {into X=new}/{reassigning X=new} 在赋值后）
        let tracing_assigns = self.tracing_assigns();
        let old = self.params.get(kind);
        if tracing_assigns && old != value {
            let name = param_name(kind);
            if let ParamValue::Number(n) = old {
                let _ = self
                    .sink
                    .write16(format!("{{changing \\{name}={n}}}\n"));
            }
        }
        self.params.set(kind, value);
        self.sink.param_changed(kind, value)?;
        if tracing_assigns || self.tracing_assigns() {
            let name = param_name(kind);
            if let ParamValue::Number(n) = value {
                if old == value {
                    let _ = self
                        .sink
                        .write16(format!("{{reassigning \\{name}={n}}}\n"));
                } else {
                    let _ = self
                        .sink
                        .write16(format!("{{into \\{name}={n}}}\n"));
                }
            }
        }
        self.finish_assignment();
        Ok(())
    }

    fn invalidate_saved_param(&mut self, kind: ParamKind) {
        for (_, saved) in &mut self.save_stack {
            if let SavedValue::Param { kind: old, retained, .. } = saved {
                if *old == kind {
                    *retained = true;
                }
            }
        }
    }

    /// 全局寄存器赋值使同槽旧保存项失效（tex.web retaining；与
    /// [`Self::invalidate_saved_param`] 同构）。
    fn invalidate_saved_register(&mut self, kind: RegKind, idx: usize) {
        for (_, saved) in &mut self.save_stack {
            if let SavedValue::Register { kind: old_kind, idx: old_idx, retained, .. } = saved {
                if *old_kind == kind && *old_idx == idx {
                    *retained = true;
                }
            }
        }
    }

    /// 全局 `\every*` 赋值使同 kind 旧保存项失效（tex.web `unsave` 的
    /// retaining 分支：eqtb 层级回到 level_one 后，组末不得用陈旧值覆盖）。
    fn invalidate_saved_every(&mut self, kind: u8) {
        for (_, saved) in &mut self.save_stack {
            if let SavedValue::EveryToks { kind: old, retained, .. } = saved {
                if *old == kind {
                    *retained = true;
                }
            }
        }
    }

    /// 全局 `\parshape` 赋值使旧保存项失效（tex.web retaining；`\parshape`
    /// 走 `eq_define(par_shape_loc, shape_ref, p)`，组级保存同 eqtb 槽）。
    fn invalidate_saved_parshape(&mut self) {
        for (_, saved) in &mut self.save_stack {
            if let SavedValue::Parshape { retained, .. } = saved {
                *retained = true;
            }
        }
    }

    /// 全局 `\output` 赋值使旧保存项失效（同上，`\output` 亦是 eqtb toks 槽）。
    fn invalidate_saved_output(&mut self) {
        for (_, saved) in &mut self.save_stack {
            if let SavedValue::Output { retained, .. } = saved {
                *retained = true;
            }
        }
    }

    /// 全局 `\XeTeXcharclass` 赋值使同码位旧保存项失效（tex.web retaining）。
    fn invalidate_saved_xetex_charclass(&mut self, code: u32) {
        for (_, saved) in &mut self.save_stack {
            if let SavedValue::XeTeXCharClass {
                code: old,
                retained,
                ..
            } = saved
            {
                if *old == code {
                    *retained = true;
                }
            }
        }
    }

    /// 全局 `\XeTeXinterchartoks` 赋值使同类对旧保存项失效（tex.web retaining）。
    fn invalidate_saved_xetex_interchartoks(&mut self, pair: (u16, u16)) {
        for (_, saved) in &mut self.save_stack {
            if let SavedValue::XeTeXInterCharToks {
                pair: old,
                retained,
                ..
            } = saved
            {
                if *old == pair {
                    *retained = true;
                }
            }
        }
    }

    /// 寄存器赋值压栈（tex.web eq_word_define 同构）：组内局部 → 保存旧值；
    /// 全局 → 先使同槽旧条目失效（retaining）。
    fn save_register_for_assign(&mut self, kind: RegKind, idx: usize, global: bool) {
        if global {
            self.invalidate_saved_register(kind, idx);
        }
        if !global && self.group_level > 0 {
            self.save_stack.push((
                self.group_level,
                SavedValue::Register {
                    kind,
                    idx,
                    prev: self.register_value(kind, idx),
                    retained: false,
                },
            ));
        }
    }

    fn register_value(&self, kind: RegKind, idx: usize) -> RegValue {
        match kind {
            RegKind::Count => RegValue::Count(self.registers.count(idx)),
            RegKind::Dimen => RegValue::Dimen(self.registers.dimen(idx)),
            RegKind::Skip => RegValue::Skip(self.registers.skip(idx)),
            RegKind::Muskip => RegValue::Muskip(self.registers.muskip(idx)),
            RegKind::Toks => RegValue::Toks(self.registers.toks(idx)),
        }
    }

    /// 扫描 `\hbox`/`\vbox`/`\vtop` 的可选规格：`to <dimen>` 或 `spread <dimen>`。
    /// 返回 `(to, spread)`（单位 sp；无规格 = None/None）。
    fn scan_box_spec(&mut self) -> Result<(Option<i64>, Option<i64>)> {
        if let Some(kw) = self.scan_keyword(|w| w == "to" || w == "spread")? {
            let d = self.scan_dimen()?;
            if kw == "to" {
                Ok((Some(d), None))
            } else {
                Ok((None, Some(d)))
            }
        } else {
            Ok((None, None))
        }
    }

    /// 扫描 `\hrule`/`\vrule` 的可选规格：
    /// `height <dimen> depth <dimen> width <dimen>`（任意顺序、可省略）。
    ///
    /// TeX 缺省（tex.web `scan_rule_spec` L9120-9139）：先建 `new_rule`
    /// （**width/height/depth 三件全 null_flag**），再按 cur_cmd 定一件——
    /// - `\hrule`：`height:=default_rule`(0.4pt)、`depth:=0`，**width 留 null**；
    /// - `\vrule`：`width:=default_rule`(0.4pt)，**height/depth 都留 null**。
    ///
    /// null 只在**出货**时解析（hlist_out L12422 取包含盒高深、vlist_out
    /// L12598 取包含盒宽），故这里必须原样保留哨兵：`\vrule` 的 null 高深
    /// 一旦在扫描期落 0，`(rule_ht>0)` 判空就把规则整条跳过——表格
    /// `|c|c|` 的竖线全部消失（2026-10-13 现场）。
    ///
    /// 返回 `[height, depth, width]`。
    fn scan_rule_specs(&mut self, prim: Primitive) -> Result<[i64; 3]> {
        let mut specs = match prim {
            Primitive::HRule => [26214, 0, crate::NULL_FLAG], // 0.4pt
            _ => [crate::NULL_FLAG, crate::NULL_FLAG, 26214], // VRule
        };
        for _ in 0..3 {
            let Some(kw) = self.scan_keyword(|w| matches!(w, "height" | "depth" | "width"))?
            else {
                break;
            };
            let idx = match kw.as_str() {
                "height" => 0,
                "depth" => 1,
                _ => 2,
            };
            specs[idx] = self.scan_dimen()?;
        }
        Ok(specs)
    }

    // ---------- M1-10 寄存器 ----------

    /// `\count/\dimen/\skip/\muskip/\toks` 赋值。
    fn exec_register(&mut self, prim: Primitive) -> Result<()> {
        let kind = match prim {
            Primitive::Count => RegKind::Count,
            Primitive::Dimen => RegKind::Dimen,
            Primitive::Skip => RegKind::Skip,
            Primitive::Muskip => RegKind::Muskip,
            Primitive::Toks => RegKind::Toks,
            _ => unreachable!("exec_register 只处理寄存器原语"),
        };
        let idx = self.scan_register_target(kind)?;
        self.expect_equals()?;
        match prim {
            Primitive::Count => {
                let val = self.scan_number()?;
                self.assign_count(idx, val);
            }
            Primitive::Dimen => {
                let val = self.scan_dimen()?;
                self.assign_dimen(idx, val);
            }
            Primitive::Skip => {
                let val = self.scan_glue()?;
                self.assign_skip(idx, val);
            }
            Primitive::Muskip => {
                // mu 上下文：只认 mu 胶水（\muexpr/\muskip 前导合法；\skip/\glueexpr → Incompatible）
                let val = self.scan_glue_mu()?;
                self.assign_muskip(idx, val);
            }
            Primitive::Toks => {
                // RHS 可为 `{token list}` 或另一 toks 寄存器（内容复制，
                // TRIP L418 `\tokens\toks1`）；见 scan_toks_rhs。
                let val = self.scan_toks_rhs()?;
                self.assign_toks(idx, val);
            }
            _ => unreachable!("exec_register 只处理寄存器原语"),
        }
        Ok(())
    }

    /// `\thinmuskip/\medmuskip/\thickmuskip=<mu glue>`：muskip 寄存器 0/1/2 赋值。
    fn exec_muskip_param(&mut self, idx: usize) -> Result<()> {
        self.expect_equals()?;
        let val = self.scan_glue_mu()?;
        self.assign_muskip(idx, val);
        Ok(())
    }

    /// 扫描寄存器目标：数字下标（`\count0`）或 cs 引用（`\count\foo`，须已分配）。
    fn assign_count(&mut self, idx: usize, val: i64) {
        self.assign_register(RegKind::Count, idx, RegValue::Count(val));
    }

    fn assign_dimen(&mut self, idx: usize, val: i64) {
        self.assign_register(RegKind::Dimen, idx, RegValue::Dimen(val));
    }

    fn assign_skip(&mut self, idx: usize, val: Glue) {
        self.assign_register(RegKind::Skip, idx, RegValue::Skip(val));
    }

    fn assign_muskip(&mut self, idx: usize, val: Glue) {
        self.assign_register(RegKind::Muskip, idx, RegValue::Muskip(val));
    }

    fn assign_toks(&mut self, idx: usize, val: TokenArray) {
        self.assign_register(RegKind::Toks, idx, RegValue::Toks(val));
    }

    /// Five register types share the same scope and assignment lifecycle.
    fn assign_register(&mut self, kind: RegKind, idx: usize, val: RegValue) {
        // The math spacing mirror was historically notified before consuming
        // the global prefix and before updating the register.
        if let (RegKind::Muskip, RegValue::Muskip(v)) = (kind, &val) {
            if idx < 3 {
                let _ = self.sink.muskip_param(idx, *v);
            }
        }
        let global = self.is_global();
        if self.tracing_assigns() {
            let old = self.register_value(kind, idx);
            let display = |v: &RegValue| match v {
                RegValue::Count(n) => n.to_string(),
                RegValue::Dimen(n) => format_dimen(*n),
                RegValue::Skip(g) => format_glue(*g),
                RegValue::Muskip(g) => format_mu_glue(*g),
                RegValue::Toks(t) => self.show_toks(t),
            };
            let old_display = display(&old);
            let new_display = display(&val);
            self.trace_assign_register(reg_kind_name(kind), idx, global, &old_display, &new_display);
        }
        self.save_register_for_assign(kind, idx, global);
        match (kind, val) {
            (RegKind::Count, RegValue::Count(v)) => {
                self.registers.set_count(idx, v);
                // count0..9 supply shipout page labels and insert accounting.
                let _ = self.sink.count_changed(idx, v);
            }
            (RegKind::Dimen, RegValue::Dimen(v)) => {
                self.registers.set_dimen(idx, v);
                let _ = self.sink.dimen_changed(idx, v);
            }
            (RegKind::Skip, RegValue::Skip(v)) => {
                self.registers.set_skip(idx, v);
                let _ = self.sink.skip_changed(idx, v);
            }
            (RegKind::Muskip, RegValue::Muskip(v)) => self.registers.set_muskip(idx, v),
            (RegKind::Toks, RegValue::Toks(v)) => self.registers.set_toks(idx, v),
            _ => unreachable!("register kind/value mismatch"),
        }
        self.finish_assignment();
    }

    /// `\output=<general text>`：设置输出例程 token 列表（M3-5-3）。
    /// 通知排版器：fire_up 改道 box255 + 待执行；组内局部、可 `\global`。
    fn assign_output(&mut self, val: TokenArray) {
        let global = self.is_global();
        if global {
            self.invalidate_saved_output();
        } else if self.group_level > 0 {
            self.save_stack.push((
                self.group_level,
                SavedValue::Output {
                    prev: self.output_toks.clone(),
                    retained: false,
                },
            ));
        }
        // tex.web assign_toks: an empty token list is undefined_cs/null,
        // so fire_up uses the default output routine.
        self.output_toks = (!val.is_empty()).then_some(val);
        let _ = self.sink.output_defined(self.output_toks.is_some());
        self.finish_assignment();
    }

    /// `\the<寄存器>`：把寄存器值展开为 token 流。
    ///
    /// tex.web（L9395-9411）：scan_toks 的 xpand 展开器遇 `\the` **不走**
    /// `ins_the_toks`/`ins_list`，而是把 `the_toks` 产物**直接接进正在收集的
    /// token 表**（"Here we insert an entire token list created by |the_toks|
    /// without expanding it further"）——`\edef/\xdef` 体与 `\write/\message`
    /// 的 general text 里，`\the⟨toks⟩` 的内容原样落表：cs 保持冻结的宏
    /// token、组字符不过配平、条件原语不过条件机、`#` 不做参数处理。
    /// 主循环（非收集语境）才走 ins_list，产物照常展开执行（GT pdftex
    /// 1.40.29：`\edef\x{\the\T}` 体存 `\reinstallA` 且定义期不执行；
    /// `\message{[\the\T]}` 打 `\reinstallA `；主循环 `\the\T` 照常执行）。
    /// NTex 对应：展开收集语境（`suppress_expansion > 0`：\edef/\xdef 体、
    /// expand_region（\write/\message/\errmessage）、`\expanded`）帧位带
    /// noexpand 冻结标记——`scan_edef_body` 的 noexpand 裸推臂与
    /// `process_one` 的 noexpand 输出臂恰为 tex.web 的接表语义。
    fn exec_the(&mut self) -> Result<()> {
        let freeze = self.suppress_expansion > 0;
        let tokens = self.the_tokens()?;
        let items: Vec<(Token, bool)> = tokens.into_iter().map(|t| (t, freeze)).collect();
        self.push_frame(InputFrame::TokenList {
            items: Arc::from(items),
            pos: 0,
        });
        Ok(())
    }

    /// 计算 `\the` 的 token 序列（`\count/\dimen/\skip/\toks`）。
    fn the_tokens(&mut self) -> Result<Vec<Token>> {
        let tok = self
            .fetch()?
            .ok_or_else(|| Error::invalid_input("\\the 后缺少参数"))?
            .0;
        self.the_tokens_after(tok)
    }

    /// `\the` 求值（token 已取出的变体；`\showthe` 复用）。
    fn the_tokens_after(&mut self, tok: Token) -> Result<Vec<Token>> {
        // tex.web the_toks：`\the` 后不是内部量 → back_error 报
        // "You can't use `the letter A' after \the."（token 经 print_cmd_chr 描述）
        // + "I'm forgetting what you said and using zero instead."，取 0 恢复继续。
        // 此前 Error::invalid_input 直穿引擎 abort——etrip pass2 组态被上游
        // 条件恢复污染后 `\1H` 的 `\edef\2{\2 H}` 展开到污染体里的 `\the`+字面
        // 字符，一处本可恢复的错误把整场 run 打成 Engine error fatal。
        let Some(csid) = tok.csid() else {
            let desc = crate::token::meaning(tok, &self.intern);
            let _ = self.sink.write16(format!(
                "! You can't use `{desc}' after \\the.\n\
                 I'm forgetting what you said and using zero instead.\n"
            ));
            return Ok(emit_count(0));
        };
        if matches!(
            self.eqtb.slot(csid),
            EqSlot::Primitive(Primitive::InsertPenalties)
        ) {
            return Ok(emit_count(self.query_sink_ref().insert_penalties()));
        }
        // TeX：`\the` 位置走 get_x_token；宏和可展开原语都先展开（LaTeX
        // `\the\value{section}` 的 `\value` 即宏，展开为 `\c@section` 后才是
        // 内部整数；此前只展开原语，`\section`/`\item`/`\label` 链会在
        // `\the\value{...}` 报 "You can't use \the with this."）。
        let expandable = match self.eqtb.slot(csid) {
            EqSlot::Macro(_) => true,
            EqSlot::Primitive(p) if p.is_expandable() => true,
            _ => false,
        };
        if expandable {
            let mut expansion = Vec::new();
            self.expand_once((tok, false), &mut expansion)?;
            let Some((first, _)) = expansion.first().copied() else {
                return Ok(Vec::new());
            };
            // 展开结果若是普通字符文本（如 `\the\eTeXrevision` → ".6"），
            // 保留整段文本。若首 token 是 cs，则必须把整段回灌输入流再取操作数：
            // `\value{section}` 展开为 `\csname c@section\endcsname`，其中
            // `\csname` 需要从同一展开结果继续读名字和 `\endcsname`。
            if first.csid().is_none() {
                return Ok(expansion.into_iter().map(|(t, _)| t).collect());
            }
            self.push_frame(InputFrame::TokenList {
                items: Arc::from(expansion),
                pos: 0,
            });
            let Some((operand, _)) = self.fetch()? else {
                return Ok(Vec::new());
            };
            return self.the_tokens_after(operand);
        }
        match self.eqtb.slot(csid) {
            EqSlot::Primitive(p) => match p {
                Primitive::PdfLastObj => Ok(emit_count(self.pdf_last_obj)),
                Primitive::PdfLastXForm | Primitive::PdfLastForm => Ok(emit_count(self.pdf_last_xform)),
                Primitive::PdfLastXPos | Primitive::PdfLastYPos => Ok(emit_count(0)),
                Primitive::PdfPageResources => Ok(self.pdf_page_resources.clone()),
                Primitive::Count => {
                    let idx = self.scan_register_index()?;
                    Ok(emit_count(self.registers.count(idx)))
                }
                Primitive::Dimen => {
                    let idx = self.scan_register_index()?;
                    Ok(emit_dimen(self.registers.dimen(idx)))
                }
                Primitive::Skip => {
                    let idx = self.scan_register_index()?;
                    Ok(emit_glue(self.registers.skip(idx)))
                }
                Primitive::Muskip => {
                    let idx = self.scan_register_index()?;
                    Ok(emit_mu_glue(self.registers.muskip(idx)))
                }
                // \the\thinmuskip 等：muskip 寄存器 0/1/2
                Primitive::ThinMuskip => Ok(emit_mu_glue(self.registers.muskip(0))),
                Primitive::MedMuskip => Ok(emit_mu_glue(self.registers.muskip(1))),
                Primitive::ThickMuskip => Ok(emit_mu_glue(self.registers.muskip(2))),
                Primitive::Toks => {
                    let idx = self.scan_register_index()?;
                    // tex.web the_toks（L9395-9411）：`\the⟨toks⟩` 把寄存器内
                    // token 列表**原样接进产物**（app_toks），不转文本。执行/
                    // 冻结由调用方承担：xpand 收集语境（\edef/\message）带
                    // freeze 标志（expr.rs `\the` 冻结位，TRIP L419 参考转录
                    // "不执行"由此而来——冻结 token 经 token_show 串文本，与
                    // 字母 cs 的旧串行化输出逐字一致）；主循环 ins_list 照常
                    // 执行。旧实现把 cs 串行化为 `\`+名字 cat12 字符——对普通
                    // 字母 cs 名重扫描等价、单测全绿，但名字含空格的 cs
                    // （`\csname ...\space\endcsname` 惯用法，latex.ltx
                    // `\SetMathAlphabet@` 的 install 键）重扫描后裂成
                    // `cs(无空格名)+空格字符`，token 身份丢失 → `\in@` 的
                    // 定界匹配永不命中 → amsfonts/amssymb 载入报
                    // "Command `\mathfrak' not defined as a math alphabet."。
                    Ok(self.registers.toks(idx).to_vec())
                }
                // TRIP：\the\textfont/\scriptfont/\scriptscriptfont<n> → 数学族字体
                // （族号越界报 "! Bad number" 钳制 0；expander 侧无 font→cs 名映射，
                // 输出字体 id 文本，值被丢弃的场景足够——L269 `\the\scriptscriptfont-1`）。
                Primitive::TextFont | Primitive::ScriptFont | Primitive::ScriptScriptFont => {
                    let kind = match p {
                        Primitive::TextFont => 0,
                        Primitive::ScriptFont => 1,
                        _ => 2,
                    };
                    let n = self.scan_number()?;
                    if !(0..=15).contains(&n) {
                        let _ = self.sink.write16(format!(
                            "! Bad number ({}).\n\
                             Since I expected to read a number between 0 and 15,\n\
                             I changed this one to zero.\n",
                            n
                        ));
                    }
                    let fam = if (0..=15).contains(&n) { n as usize } else { 0 };
                    let f = self.math_fonts[kind][fam];
                    Ok(emit_count(f as i64))
                }
                Primitive::ParIndent
                | Primitive::BaselineSkip
                | Primitive::LineSkip
                | Primitive::LineSkipLimit
                | Primitive::HSize
                | Primitive::Tolerance
                | Primitive::VSize
                | Primitive::NullDelimiterSpace
                | Primitive::ScriptSpace
                | Primitive::OverfullRule
                | Primitive::VOffset
                | Primitive::HOffset
                | Primitive::PdfLinkMargin
                | Primitive::TopSkip
                | Primitive::MaxDepth
                | Primitive::ParSkip
                | Primitive::AboveDisplaySkip
                | Primitive::BelowDisplaySkip
                | Primitive::AboveDisplayShortSkip
                | Primitive::BelowDisplayShortSkip
                | Primitive::PreDisplayPenalty
                | Primitive::PostDisplayPenalty
                | Primitive::EndlineChar
                | Primitive::NewlineChar
                | Primitive::DefaultHyphenChar
                | Primitive::DefaultSkewChar
                | Primitive::HangIndent
                | Primitive::SpaceSkip
                | Primitive::XSpaceSkip
                | Primitive::TabSkip
                | Primitive::SplitTopSkip
                | Primitive::Hfuzz
                | Primitive::Vfuzz
                | Primitive::BoxMaxDepth
                | Primitive::SplitMaxDepth
                | Primitive::EmergencyStretch
                | Primitive::DisplayWidth
                | Primitive::DisplayIndent
                | Primitive::DelimiterShortfall
                | Primitive::MathSurround
                | Primitive::Mag => {
                    let kind = param_kind_of(*p)
                        .expect("parameter primitive arm is covered by param_kind_of");
                    Ok(match self.params.get(kind) {
                        ParamValue::Dimen(v) => emit_dimen(v),
                        ParamValue::Glue(g) => emit_glue(g),
                        ParamValue::Number(v) => emit_count(v),
                    })
                }
                // These are list items, not assignable parameter snapshots. In outer
                // vmode the sink also handles TeX's emptied contribution list.
                Primitive::LastSkip => Ok(emit_glue(
                    self.query_sink_ref().last_glue().unwrap_or(Glue::ZERO),
                )),
                Primitive::LastKern => Ok(emit_dimen(self.query_sink_ref().last_kern())),
                // ETRIP 冲刺：TeX/e-TeX 内部整数参数（misc 数组）
                p if int_param_index(*p).is_some() => {
                    let idx = int_param_index(*p).expect("已检查 is_some");
                    Ok(emit_count(self.params.misc[idx]))
                }
                // TRIP 冲刺：\the\spacefactor → 活参数实时查询（sink 侧维护；L277/L290/L293）
                Primitive::SpaceFactor => Ok(emit_count(self.query_sink_ref().space_factor())),
                // TRIP：\the\catcode`X → 当前 catcode 值（L295 `\the\catcode`J`）；
                // 刀 4：\utfinputmode=1 时 >255 码位查覆盖表（默认 letter）
                Primitive::Catcode => {
                    let code = self.scan_char_code()?;
                    let utf8 = self.params.misc[crate::param::MISC_UTF_INPUT_MODE] == 1;
                    let in_unicode = utf8
                        && (0..=crate::font::UNICODE_MAX_CHARCODE as i64).contains(&code);
                    if u8::try_from(code).is_err() && !in_unicode {
                        return Err(Error::invalid_input("\\catcode 字符码越界"));
                    }
                    let v = self.catcodes.get_codepoint(code as u32).as_u8();
                    Ok(emit_count(i64::from(v)))
                }
                // ETRIP 冲刺：e-TeX 只读整数（\the/\number 上下文，与 scan_number 对齐）
                Primitive::InputLineNo => Ok(emit_count(self.current_line_no() as i64)),
                Primitive::CurrentGroupLevel => Ok(emit_count(self.group_level as i64)),
                Primitive::CurrentGroupType => Ok(emit_count(self.query_sink_ref().current_group_type())),
                Primitive::LastNodeType => Ok(emit_count(self.query_sink_ref().last_node_type())),
                Primitive::CurrentIfLevel => Ok(emit_count(self.cond_stack.len() as i64)),
                Primitive::CurrentIfType => Ok(emit_count(self.cur_if_type as i64)),
                Primitive::CurrentIfBranch => Ok(emit_count(self.cur_if_branch as i64)),
                // M4-5 e-TeX：\numexpr 表达式、\eTeXversion/\eTeXrevision
                Primitive::NumExpr => Ok(emit_count(self.eval_int_expression()?)),
                Primitive::Dimexpr => Ok(emit_dimen(self.eval_dimen_expression()?)),
                Primitive::Glueexpr => Ok(emit_glue(self.eval_glue_expression(false)?)),
                // \the\muexpr：mu 胶水按 "X.0mu" 显示（对照 etrip.tex \the\muexpr 输出）
                Primitive::Muexpr => Ok(emit_mu_glue(self.eval_glue_expression(true)?)),
                Primitive::ETeXVersion => Ok(emit_count(2)),
                Primitive::ETeXRevision => Ok(".6"
                    .bytes()
                    .map(|b| Token::char(Catcode::Other, u32::from(b)))
                    .collect()),
                // LaTeX 兼容第八刀：pdfTeX 探测原语的 `\the` 读取
                // （\pdftexbanner/\pdfcreationdate 真实 pdfTeX 为可展开字符串量；
                //  \the 路径同样给值，避免 `\the\pdftexbanner` 报 Missing number）
                Primitive::PdfTeXVersion => Ok(emit_count(140)),
                Primitive::PdfTeXRevision => Ok(emit_count(25)),
                Primitive::PdfShellEscape => Ok(emit_count(0)),
                // \shellescape：pdfTeX restricted 模式=1（GT 对齐）
                Primitive::ShellEscape => Ok(emit_count(1)),
                Primitive::PdfElapsedTime => Ok(emit_count(0)),
                Primitive::PdfRandomSeed => {
                    Ok(emit_count(self.params.misc[PDF_RANDOM_SEED_IDX]))
                }
                p @ (Primitive::XeTeXVersion | Primitive::XeTeXRevision | Primitive::Ucharcat | Primitive::XeTeXFontType | Primitive::XeTeXCountVariations | Primitive::XeTeXOTCountScripts | Primitive::XeTeXOTCountLanguages | Primitive::XeTeXOTCountFeatures | Primitive::XeTeXOTScriptTag | Primitive::XeTeXOTLanguageTag | Primitive::XeTeXOTFeatureTag | Primitive::XeTeXFeatureName | Primitive::XeTeXSelectorName | Primitive::XeTeXIsExclusiveFeature) => self.xetex_tokens(*p),
                Primitive::PdfTeXBanner => Ok(pdf_banner_tokens()),
                Primitive::PdfCreationDate => {
                    let p = |q: Primitive| -> i64 {
                        self.params.misc[int_param_index(q).expect("日期时间参数在 misc 表")]
                    };
                    Ok(pdf_creation_date_tokens(
                        p(Primitive::Day),
                        p(Primitive::Month),
                        p(Primitive::Year),
                        p(Primitive::Time),
                    ))
                }
                Primitive::Badness => Ok(emit_count(0)),
                // \the\fontdimen<num><font>：字体参数值（sp）
                Primitive::FontDimen => {
                    let num = self.scan_number()?;
                    let num =
                        u32::try_from(num).map_err(|_| Error::invalid_input("\\fontdimen 参数号越界"))?;
                    let font = self.scan_font_ident()?;
                    // TRIP L404：参数号越界 → 报错并返回 0（TeX "Font \X has only N ..."）
                    if num >= 13 {
                        self.report_error("Font \\FONT? has only 13 fontdimen parameters.");
                        return Ok(emit_dimen(0));
                    }
                    Ok(emit_dimen(self.fontdimen(font, num)))
                }
                // \the\fontcharwd/ht/dp/ic<font><char>：字体字符度量分量（sp）
                //
                // 与 `exec_fontchar_dimen`、`scan_dimen_inner` 同语义：字符码闸门
                // 走 [`Self::fontchar_code`]（按被查字体判上界，M9 中文刀 1）。
                Primitive::FontCharWd
                | Primitive::FontCharHt
                | Primitive::FontCharDp
                | Primitive::FontCharIc => {
                    let component = match p {
                        Primitive::FontCharWd => 0,
                        Primitive::FontCharHt => 1,
                        Primitive::FontCharDp => 2,
                        _ => 3, // FontCharIc
                    };
                    let font = self.scan_font_ident()?;
                    let ch = self.scan_number()?;
                    let Some(ch) = self.fontchar_code(font, ch) else {
                        return Ok(emit_dimen(0));
                    };
                    let m = self.font_loader.char_metric(font, ch);
                    let v = match component {
                        0 => m.map(|x| x.0).unwrap_or(0),
                        1 => m.map(|x| x.1).unwrap_or(0),
                        2 => m.map(|x| x.2).unwrap_or(0),
                        _ => 0,
                    };
                    Ok(emit_dimen(v))
                }
                // \the\hyphenchar<font>：字体断字符（无覆盖 = 默认 45）
                Primitive::HyphenChar => {
                    let font = self.scan_font_ident()?;
                    Ok(emit_count(self.hyphenchars.get(&font).copied().unwrap_or(45)))
                }
                // \the\parshapelength/indent/dimen<n>：段落形状分量（尺寸）
                Primitive::ParshapeLength | Primitive::ParshapeIndent | Primitive::ParshapeDimen => {
                    let kind = match p {
                        Primitive::ParshapeIndent => 0,
                        Primitive::ParshapeLength => 1,
                        _ => 2,
                    };
                    let idx = self.scan_number()?;
                    Ok(emit_dimen(self.parshape_access(idx, kind)))
                }
                // ETRIP 第二波：\the\wd/\the\ht/\the\dp<n>：盒子寄存器尺寸（sp）
                Primitive::Wd | Primitive::Ht | Primitive::Dp => {
                    let dim = match p {
                        Primitive::Wd => 0,
                        Primitive::Ht => 1,
                        _ => 2,
                    };
                    let idx = self.scan_register_index()?;
                    Ok(emit_dimen(self.query_sink_ref().box_dim(idx, dim)))
                }
                // ETRIP 第二波：\the\lastpenalty：当前列表尾 penalty 值（无则 0）
                Primitive::LastPenalty => Ok(emit_count(self.query_sink_ref().last_penalty())),
                // ETRIP 第二波：\the\prevdepth：上一行 depth（sp；未定义 < -1000pt 输出原值）
                Primitive::PrevDepth => Ok(emit_dimen(self.params.prevdepth)),
                // ETRIP 第二波：\the\leftskip/\the\rightskip：段落悬挂胶水
                Primitive::LeftSkip => Ok(emit_glue(self.params.leftskip)),
                Primitive::RightSkip => Ok(emit_glue(self.params.rightskip)),
                // \the\parfillskip：段落末行填充胶水（KOMA setparsizes 的
                // \edef\f@parfillskip{\the\parfillskip} 依赖；载 KOMA 类即触发）
                Primitive::ParFillSkip => Ok(emit_glue(self.params.parfillskip)),
                // ETRIP 第二波：\the\interlinepenalty/\the\clubpenalty/
                // \the\widowpenalty/\the\displaywidowpenalty：行间/孤行/段首断页惩罚
                Primitive::InterLinePenalty => Ok(emit_count(self.params.interlinepenalty)),
                Primitive::ClubPenalty => Ok(emit_count(self.params.clubpenalty)),
                Primitive::WidowPenalty => Ok(emit_count(self.params.widowpenalty)),
                Primitive::DisplayWidowPenalty => Ok(emit_count(self.params.displaywidowpenalty)),
                // ETRIP 第二波：\the\mutoglue<mu 胶水>：mu 胶水转胶水（1mu = 1pt = 65536sp）
                Primitive::MuToGlue => {
                    let g = self.scan_glue_mu()?;
                    Ok(emit_glue(g))
                }
                // ETRIP 第二波：\the\gluetomu<胶水>：胶水转 mu 胶水
                Primitive::GlueToMu => {
                    let g = self.scan_glue()?;
                    Ok(emit_mu_glue(g))
                }
                // \the\delcode<num>：字符定界符码（无覆盖 = 0x500000 默认）
                Primitive::DelCode => {
                    let byte = self.scan_char_code()?;
                    let byte =
                        u8::try_from(byte).map_err(|_| Error::invalid_input("\\delcode 字符码越界"))?;
                    Ok(emit_count(i64::from(
                        self.delcodes.get(&u32::from(byte)).copied().unwrap_or(0x500000),
                    )))
                }
                // TRIP 冲刺：\the\mathcode<num>：字符数学码（无覆盖 = initex 默认）
                Primitive::MathCode => {
                    let byte = self.scan_char_code()?;
                    let byte =
                        u8::try_from(byte).map_err(|_| Error::invalid_input("\\mathcode 字符码越界"))?;
                    Ok(emit_count(i64::from(
                        self.mathcodes.get(&u32::from(byte)).copied().unwrap_or(0x8000),
                    )))
                }
                Primitive::XeTeXCharClass => Ok(emit_count(self.query_xetex_charclass()?)),
                Primitive::XeTeXInterCharToks => {
                    Ok(self.query_xetex_interchartoks()?.to_vec())
                }
                Primitive::XeTeXCharGlyph => Ok(emit_count(self.query_xetex_charglyph()?)),
                Primitive::XeTeXGlyphBounds => Ok(emit_dimen(self.query_xetex_glyphbounds()?)),
                // \the\lccode<char>：字符的小写码
                Primitive::LcCode => {
                    let code = self.scan_char_code()?;
                    let utf8 = self.params.misc[crate::param::MISC_UTF_INPUT_MODE] == 1;
                    let max_code = if utf8 {
                        crate::font::UNICODE_MAX_CHARCODE as i64
                    } else {
                        255
                    };
                    if !(0..=max_code).contains(&code) {
                        return Err(Error::invalid_input("\\lccode 字符码越界"));
                    }
                    Ok(emit_count(self.get_lccode(code as u32)))
                }
                Primitive::Uccode => {
                    let code = self.scan_char_code()?;
                    let utf8 = self.params.misc[crate::param::MISC_UTF_INPUT_MODE] == 1;
                    let max_code = if utf8 {
                        crate::font::UNICODE_MAX_CHARCODE as i64
                    } else {
                        255
                    };
                    if !(0..=max_code).contains(&code) {
                        return Err(Error::invalid_input("\\uccode 字符码越界"));
                    }
                    Ok(emit_count(self.get_uccode(code as u32)))
                }
                Primitive::SfCode => {
                    let byte = self.scan_char_code()?;
                    let byte =
                        u8::try_from(byte).map_err(|_| Error::invalid_input("\\sfcode 字符码越界"))?;
                    Ok(emit_count(i64::from(self.sfcodes[byte as usize])))
                }
                // \the\font：当前字体对应的冻结字体选择器 cs token（tex.web `font_id_base + cur_font`）。
                // 永远指向该 font id、不可被普通赋值覆写、跨组持久；显示/字符串化按 `font_cs_names`
                // 还原字体标识符名（font 0 为 `nullfont`）。
                Primitive::Font => {
                    let fid = self.frozen_font_cs(self.cur_font);
                    Ok(vec![Token::control_sequence(fid)])
                }
                // \\the\\output：输出例程 token 列表（trip.tex L60 `\\message{\\the\\output...}`）
                Primitive::Output => Ok(self.output_toks.clone().unwrap_or_default().to_vec()),
                // \\the\\interlinepenalties<idx> 等：惩罚数组元素（越界 → 0；
                // etrip L1206-1211 `\\the#1-1`/`\\the#10` 稀疏数组读取）
                Primitive::InterLinePenalties
                | Primitive::ClubPenalties
                | Primitive::WidowPenalties
                | Primitive::DisplayWidowPenalties => {
                    let kind: usize = match p {
                        Primitive::InterLinePenalties => 0,
                        Primitive::ClubPenalties => 1,
                        Primitive::WidowPenalties => 2,
                        _ => 3,
                    };
                    let idx = self.scan_number()?;
                    let arr = &self.penalty_arrays[kind];
                    let v = if idx >= 0 && (idx as usize) < arr.len() {
                        arr[idx as usize]
                    } else {
                        0
                    };
                    Ok(emit_count(v))
                }
                // \\the\\pagetotal/\\pagegoal 从排版器取 page_so_far；
                // \\predisplaysize 仍使用旧的独立读路径。
                Primitive::PageTotal | Primitive::PageGoal => {
                    Ok(emit_dimen(self.query_sink_ref().page_dimen(if *p == Primitive::PageGoal { 0 } else { 1 })))
                }
                Primitive::PreDisplaySize => Ok(emit_dimen(0)),
                // \the\everypar 等 toks 参数：输出存储的 token 列表
                Primitive::EveryPar
                | Primitive::EveryHBox
                | Primitive::EveryVBox
                | Primitive::EveryCr
                | Primitive::ErrHelp => Ok(match p {
                    Primitive::EveryPar => self.everypar_toks.clone(),
                    Primitive::EveryHBox => self.everyhbox_toks.clone(),
                    Primitive::EveryVBox => self.everyvbox_toks.clone(),
                    Primitive::EveryCr => self.everycr_toks.clone(),
                    _ => self.errhelp_toks.clone(),
                }),
                // beamer/hyperref 内部 toks 参数（`\the\pdfpageattr` 读回）。
                // hyperref hpdftex.def 每页 shipout 拼接：`\global\pdfpageattr{…}`
                // 写、`\the\pdfpageattr` 读（GT t4 探针 2026-10-24）。
                Primitive::PdfPageAttr => Ok(self.pdf_page_attr_toks.clone()),
                Primitive::PdfPagesAttr => Ok(self.pdf_pages_attr_toks.clone()),
                // \\the\\insertpenalties：页面构建器只读整数；无排版查询 sink 时为 0。
                Primitive::InsertPenalties => {
                    Ok(emit_count(self.query_sink_ref().insert_penalties()))
                }
                // TRIP 补全批次：\\the\\skewchar<font>：字体偏斜字符（无覆盖 = -1）
                Primitive::SkewChar => {
                    let font = self.scan_font_ident()?;
                    Ok(emit_count(self.skewchars.get(&font).copied().unwrap_or(-1)))
                }
                // TRIP 补全批次：\\the\\everymath / \\the\\everydisplay：数学注入 token 列表
                Primitive::EveryMath => Ok(self.everymath.clone()),
                // TRIP 补全批次：\\the\\everydisplay：显示数学注入 token 列表
                Primitive::EveryDisplay => Ok(self.everydisplay_toks.clone()),
                // `\everyjob`：专字段（v25 快照序列化；tex.web `\everyjob` 是
                // 独立 token 表参数非 toks 寄存器——旧 toks0 暂映射不进快照
                // 导致 LaTeX 作业启动钩子恒空，expl3 sys 常量族缺失连锁）。
                Primitive::EveryJob => Ok(self.everyjob_toks.clone()),
                // 页面只读内部量（tex.web page_so_far 同源；空页时除 pagegoal
                // 外全 0，由排版器 page_dimen 统一裁定）。
                // `\displaywidth` 不在此——它走上面的参数表（tex.web assign_dimen）。
                Primitive::PageDepth
                | Primitive::PageFillLStretch
                | Primitive::PageShrink => {
                    let index = match p {
                        Primitive::PageFillLStretch => 5,
                        Primitive::PageShrink => 6,
                        _ => 7,
                    };
                    Ok(emit_dimen(self.query_sink_ref().page_dimen(index)))
                }
                Primitive::PageStretch
                | Primitive::PageFilStretch
                | Primitive::PageFillStretch => {
                    let g = match p {
                        Primitive::PageStretch => self.params.pagestretch,
                        Primitive::PageFilStretch => self.params.pagefilstretch,
                        _ => self.params.pagefillstretch,
                    };
                    Ok(emit_glue(g))
                }
                // \the\relax（shorthand_def 预绑目标的扫描中期读）：tex.web
                // @<Complain...@>——"! You can't use `\relax' after \the." +
                // "I'm forgetting what you said and using zero instead."，按
                // int 0 恢复（数字上下文里 "0" 被数字循环吸走，pdfTeX GT
                // mathchar/global 三案 2026-09-14；此前硬 Err 致测试 unwrap 崩）
                Primitive::Relax => {
                    // \the 操作数是 relax 别名（fp 内部 scan mark `\s__fp` 系）
                    // 时几乎必为 expl3 展开机器走错分支，栈/调用轨迹是唯一
                    // 定位手段（NTEX_STACK_DUMP 门控，见 dump_input_stack）。
                    self.dump_input_stack("the-relax");
                    let _ = self
                        .sink
                        .write16("! You can't use `\\relax' after \\the.\nI'm forgetting what you said and using zero instead.\n".to_owned());
                    Ok(emit_count(0))
                }
                // 其余原语非内部量：tex.web 同 "You can't use `\hbox' after
                // \the." + 取 0 恢复（此前 invalid_input fatal 直穿引擎）。
                _ => {
                    let name = BUILTINS
                        .iter()
                        .find(|(_, q)| q == p)
                        .map(|(n, _)| *n)
                        .unwrap_or("unknown");
                    let _ = self.sink.write16(format!(
                        "! You can't use `\\{name}' after \\the.\n\
                         I'm forgetting what you said and using zero instead.\n"
                    ));
                    Ok(emit_count(0))
                }
            },
            // \chardef'd cs：\the\x → 字符码
            EqSlot::Char { charcode, .. } => Ok(emit_count(*charcode as i64)),
            // \mathchardef'd cs：\the\x → 数学字符码（十进制）
            EqSlot::MathChar(code) => Ok(emit_count(*code as i64)),
            // 寄存器引用 cs（\countdef\cs=<num> 等）：\the\cs → 寄存器值
            EqSlot::Register(k, idx) => Ok(match k {
                RegKind::Count => emit_count(self.registers.count(*idx)),
                RegKind::Dimen => emit_dimen(self.registers.dimen(*idx)),
                RegKind::Skip => emit_glue(self.registers.skip(*idx)),
                RegKind::Muskip => emit_mu_glue(self.registers.muskip(*idx)),
                RegKind::Toks => self.registers.toks(*idx).to_vec(),
            }),
            // 字体选择器 cs（\font\f=... 或冻结字体选择器）：\the\f → 冻结字体选择器
            EqSlot::Font(f) => {
                let f = *f;
                let fid = self.frozen_font_cs(f);
                Ok(vec![Token::control_sequence(fid)])
            }
            // \let 别名：沿链解析
            EqSlot::Alias(target) => {
                let t = Token::control_sequence(*target);
                self.the_tokens_after(t)
            }
            _ => {
                // TeX：\the 对不可用内部量 → 报错恢复（trip.tex L30 `\showthe\pageshrink`——
                // pageshrink 为排版状态量未接线，未定义/不可用恢复为空，不终止）
                let mut msg = "! You can't use \\the with this.\n".to_string();
                if let Some((n, line)) = self.error_context() {
                    msg.push_str(&format!("l.{n} {line}\n"));
                }
                let _ = self.sink.write16(msg);
                Ok(Vec::new())
            }
        }
    }

    /// 组作用域（M1-11）。
    fn begin_group(&mut self) -> Result<()> {
        self.group_level += 1;
        self.scope_stack.push(false);
        self.scope_silent.push(false);
        // 记录组开始时的条件栈深度：组结束时条件必须回到该深度（跨组开条件 → 错误）
        self.group_cond_depth.push(self.cond_stack.len());
        // M3-2：通知 sink 组开始（排版器据此构建盒子内容）；带进入行号
        // （\\tracinggroups 显示 `{entering X (level N) at line L}`；
        // output 例程组优先用 \\shipout 触发行号）
        let line = if self.output_trigger_line != 0 {
            let l = self.output_trigger_line;
            self.output_trigger_line = 0;
            l
        } else {
            self.current_line_no()
        } as u32;
        self.sink.group_begin(line)?;
        // tex.web prefixed_command `done:`：盒子实参（\setbox0=\vbox{…}、
        // \moveleft20pt\hbox{…}）的 `\afterassignment` 在 `scan_spec` 的
        // `new_save_level`+`scan_left_brace` 推入**盒子组**后、体首 token 前
        // 触发——体的排版在主循环，赋值本身到 `\egroup` 才完成（box_end）。
        // 此前该 token 不在此触发，泄漏到下一个无关赋值（LaTeX \vcenter@text
        // 靠它把 \aftergroup\…@auxii 挂到盒子组边界，再以 \box0 追加回数学
        // 列表；泄漏后 array/cases 的盒子从未回到 display 数学）。
        if self.pending_box_arg {
            self.finish_assignment();
        }
        Ok(())
    }

    fn end_group(&mut self) -> Result<()> {
        if self.group_level == 0 {
            // tex.web 组外闭合语义（pdfTeX 实测 2026-09-12）：
            // - `\endgroup` **原语**在组外 → `! Extra \endgroup.`；
            // - `}` **字符**在组外 → `! Too many }'s.`（TRIP L291）。
            // 二者文本不同但恢复动作相同（忽略并继续）。此前 `\endgroup`
            // 误报 Too many }'s.——语义矩阵 scan_toks_begingroup_counts 红即此。
            // 区分：本次闭合由 exec 原语臂进入（primitive=true）还是字符臂。
            let msg = if self.cur_group_close_via_primitive {
                "Extra \\endgroup."
            } else {
                "Too many }'s."
            };
            self.report_error(msg);
            return Ok(());
        }
        // \setbox/\moveleft 的 box 参数组（\vbox{} 等）在组结束时恢复追踪：
        // 参数组内容可能为空（\setbox255\vbox{}），模式变化检测不触发
        if self.pending_box_arg {
            self.trace_suppress -= 1;
            self.pending_box_arg = false;
            self.trace_suppress_defer = false;
        }
        // 条件栈与组栈相互独立（TeX：条件可跨组，如 `\begingroup\iftrue a\egroup\fi`，
        // ETRIP line 433 的 `\begingroup \iftrue \scantokens... \egroup \fi` 即依赖此语义）。
        let _ = self.group_cond_depth.pop();
        // 恢复本层保存的赋值
        while let Some((level, _)) = self.save_stack.last() {
            if *level != self.group_level {
                break;
            }
            let (_, v) = self.save_stack.pop().expect("last() 已检查非空");
            self.restore(v);
        }
        // 输出例程隐式组关闭（tex.web handle_right_brace 的 output_group 臂 →
        // `unsave; output_active:=false`）：在 `\aftergroup` token 执行**之前**
        // 完成激活态复位与例程帧退栈。旧实现把复位推迟到例程帧耗尽的下一次
        // fetch，`\aftergroup\end` 因此被当成「例程内使用 \end」误拒。
        if self.output_group_level == Some(self.group_level) {
            self.close_output_group_event();
        }
        // 触发 \aftergroup（挂最内层作用域 = 本组；数学层同栈计数）
        let scope = self.scope_stack.len() as u32;
        let tokens: Vec<Token> = self
            .aftergroup
            .iter()
            .filter(|(l, _)| *l == scope)
            .map(|(_, t)| *t)
            .collect();
        self.aftergroup.retain(|(l, _)| *l != scope);
        self.scope_stack.pop();
        self.scope_silent.pop();
        if !tokens.is_empty() {
            let items: Vec<(Token, bool)> = tokens.into_iter().map(|t| (t, false)).collect();
            self.push_frame(InputFrame::TokenList {
                items: Arc::from(items),
                pos: 0,
            });
        }
        self.group_level -= 1;
        // M3-2：通知 sink 组结束（排版器封装盒子内容）。
        // 放在 `\aftergroup` 之后：其 token 在组外上下文继续处理，不落入盒子。
        self.sink.group_end()
    }

    /// 输出组闭合事件（tex.web `handle_right_brace` 的 `output_group` 臂 →
    /// `Resume the page builder after an output routine has come to an end`
    /// 的 `unsave; output_active:=false`）。
    ///
    /// 必须在 `\aftergroup` token 执行之前调用：tex.web 里 aftergroup token 属
    /// 例程之外（`\aftergroup\end` 应按普通 `\end` 执行，旧实现在帧耗尽时才
    /// 复位 output_active，`\end` 被误判成「例程内使用」而忽略）。
    ///
    /// 正常闭合 = 闭括号就是例程 token 表末尾的合成 `}`（`OutputRoutine` 帧恰
    /// 已耗尽）。其余形态——例程自行 `\endgroup` 或 `\rb`（`}` 别名，trip.tex
    /// L426）提前关组、闭括号被参数扫描吃掉——走 tex.web 的
    /// `Recover from an unbalanced output routine`：报错并丢弃例程剩余 token
    /// （`repeat get_token until loc=null`），残留闭括号不得泄漏去误闭外层组。
    /// 闭括号被扫描吃掉（例程留下未闭合 `{`）则到帧耗尽时由
    /// [`Self::recover_unbalanced_output_routine`] 收口。
    fn close_output_group_event(&mut self) {
        // 正常闭合 = 例程 token 表已耗尽（合成 `}` 就是表尾 token）。不能只看
        // `stack.last()`：例程末尾原语的数字扫描（`\unvbox0` 扫 `0`）把表尾
        // `}` unread 成一枚已取尽的短 TokenList 帧压在例程帧上方（tex.web 的
        // back_input 同形），闭组时栈顶是那枚残帧而非例程帧。
        let routine_idx = self.stack.iter().rposition(|f| {
            matches!(
                f,
                InputFrame::OutputRoutine { items, pos } if *pos >= items.len()
            )
        });
        if let Some(idx) = routine_idx {
            self.stack.remove(idx);
        } else {
            self.sink.report_error("Unbalanced output routine.");
            self.sink.report_help(
                "Your sneaky output routine has problematic {'s and/or }'s.\n\
                 I can't handle that very well; good luck.",
            );
            // 丢弃例程剩余 token：最近的一层 OutputRoutine 帧推进到表尾。
            for f in self.stack.iter_mut().rev() {
                if let InputFrame::OutputRoutine { items, pos } = f {
                    *pos = items.len();
                    break;
                }
            }
        }
        self.output_active = false;
        self.output_group_level = None;
    }

    /// 输出例程失衡恢复（tex.web `Recover from an unbalanced output routine`）：
    /// `OutputRoutine` 帧耗尽时输出组仍未闭合——例程留下未闭合的 `{`/`\bgroup`，
    /// 或闭括号被参数扫描吃掉（`\aftergroup` 新开的组不会走到这里：闭合事件
    /// 已在组关闭处按层级精准触发过）。
    /// 报错后按 unsave 收口：关掉仍开着的组（含输出组）并复位激活态。
    fn recover_unbalanced_output_routine(&mut self) -> Result<()> {
        self.sink.report_error("Unbalanced output routine.");
        self.sink.report_help(
            "Your sneaky output routine has problematic {'s and/or }'s.\n\
             I can't handle that very well; good luck.",
        );
        let Some(lvl) = self.output_group_level.take() else {
            return Ok(());
        };
        self.output_active = false;
        while self.group_level >= lvl {
            self.end_group()?;
        }
        Ok(())
    }

    /// 数学作用域收尾（tex.web after_math → unsave）：弹出 `$` 开的
    /// math_shift_group 并落 `\aftergroup` token——LaTeX `\frozen@everymath`
    /// 的 `\aftergroup\@ignorefalse` 须在**闭合 `$` 处**执行，而不是泄漏到
    /// 外包盒子/对齐组的行界（`\halign{#\cr $x$ \cr}` 的 `}` 被顶成新行）。
    fn close_math_scope(&mut self) {
        if self.scope_stack.last() != Some(&true) {
            return; // 不平衡（错误恢复路径）：不动 VM 组的槽位
        }
        let scope = self.scope_stack.len() as u32;
        let tokens: Vec<Token> = self
            .aftergroup
            .iter()
            .filter(|(l, _)| *l == scope)
            .map(|(_, t)| *t)
            .collect();
        self.aftergroup.retain(|(l, _)| *l != scope);
        self.scope_stack.pop();
        self.scope_silent.pop();
        if !tokens.is_empty() {
            let items: Vec<(Token, bool)> = tokens.into_iter().map(|t| (t, false)).collect();
            self.push_frame(InputFrame::TokenList {
                items: Arc::from(items),
                pos: 0,
            });
        }
    }

    /// 公式闭合 `$` 到来时，TeX 会先把公式内部尚未闭合的普通组用
    /// 隐式 `}` 收束到 math_shift_group，再执行 after_math。否则这些
    /// 局部作用域会越过公式尾泄漏，后续赋值（TRIP l.404 `\let\PAR=\par`）
    /// 被误登记为局部。
    fn recover_groups_to_math_scope(&mut self) -> Result<()> {
        if self.scope_stack.last() == Some(&true) {
            return Ok(());
        }
        let Some(math_scope) = self.scope_stack.iter().rposition(|is_math| *is_math) else {
            return Ok(());
        };
        let mut reported = false;
        while self.scope_stack.len() > math_scope + 1 {
            if self.scope_silent.last().copied().unwrap_or(false) {
                break;
            } else {
                if !reported {
                    self.write_error("Missing } inserted.");
                    reported = true;
                }
                self.end_group()?;
            }
        }
        Ok(())
    }

    fn close_math_scopes_if_sink_out(&mut self) -> Result<()> {
        while !self.sink_mode_retains_math_scope()
            && self.scope_stack.iter().any(|is_math| *is_math)
        {
            let before = self.scope_stack.len();
            self.recover_groups_to_math_scope()?;
            if self.scope_stack.len() == before && self.scope_stack.last() != Some(&true) {
                break;
            }
            self.close_math_scope();
        }
        Ok(())
    }

    fn sync_math_scope_after_sink_recovery(&mut self, was_math_mode: bool) -> Result<()> {
        if !was_math_mode || self.sink_mode_retains_math_scope() {
            return Ok(());
        }
        self.close_math_scopes_if_sink_out()?;
        if !self.sink_mode_retains_math_scope() {
            self.in_math = false;
        }
        Ok(())
    }

    fn math_scope_has_silent_barrier(&self) -> bool {
        let Some(math_scope) = self.scope_stack.iter().rposition(|is_math| *is_math) else {
            return false;
        };
        self.scope_silent[math_scope + 1..].iter().any(|silent| *silent)
    }

    fn sink_mode_retains_math_scope(&self) -> bool {
        matches!(self.sink.mode_code(), 3 | 6)
            || (self.sink.mode_code() == 5 && self.math_scope_has_silent_barrier())
    }

    /// A sink left in math mode after the VM has closed math cannot own a
    /// local assignment.  The reverse state is valid: a \vbox inside a math
    /// display temporarily puts the sink in vertical mode while the VM still
    /// has a math scope (amsmath's measurement box depends on local \let).
    fn stale_sink_math_without_vm_scope(&self) -> bool {
        !self.scope_stack.iter().any(|is_math| *is_math)
            && self.sink_mode_retains_math_scope()
    }

    fn restore(&mut self, v: SavedValue) {
        // retain 判定须在恢复前：eqtb 槽当前层级为全局（0）→ 丢弃该陈旧条目
        //（tex.web @<Store save_stack[save_ptr] in eqtb[p], unless eqtb[p]
        // holds a global value@> 的 "retaining" 分支）。
        let retain = match &v {
            SavedValue::Eqtb { csid, .. } => self.eqtb.level(*csid) == 0,
            SavedValue::Param { retained, .. } => *retained,
            SavedValue::Register { retained, .. } => *retained,
            SavedValue::EveryToks { retained, .. } => *retained,
            SavedValue::Output { retained, .. } => *retained,
            SavedValue::Parshape { retained, .. } => *retained,
            _ => false,
        };
        // \tracingrestores>0：恢复动作输出 `{restoring ...}` / `{retaining ...}`
        //（tex.web restore_trace + show_eqtb）。先用不可变借用构造消息体
        //（值即写回值），再执行恢复，最后写转录。
        let trace = if self.params.misc[4] > 0 {
            Some(match &v {
                SavedValue::Param { kind, .. } => {
                    if retain {
                        format!(
                            "{}={}",
                            self.esc(param_name(*kind)),
                            param_value_display(self.params.get(*kind))
                        )
                    } else {
                        self.restore_trace_body(&v)
                    }
                }
                // 寄存器 retaining 与 Param 同款：trace 打当前值（GT
                // `{retaining \count0=7}`，tex.web show_eqtb 读 eqtb 现值）。
                SavedValue::Register { kind, idx, .. } if retain =>
                    self.register_trace_body(*kind, *idx, &self.register_value(*kind, *idx)),
                _ => self.restore_trace_body(&v),
            })
        } else {
            None
        };
        match v {
            SavedValue::Eqtb {
                csid,
                prev,
                prev_level,
            } => {
                // 当前层级为全局 → retain（保留组内 \global 赋值，丢弃陈旧
                // save 条目）；否则恢复旧值连同旧层级。
                if !retain {
                    *self.eqtb.slot_mut(csid) = prev;
                    self.eqtb.set_level(csid, prev_level);
                }
            }
            // 寄存器族 retaining（tex.web 同款：陈旧保存项不覆盖全局值）。
            // trace 体在 retain 时也走 restore_trace_body（打**当前值**，
            // 与 GT `{retaining \count0=7}` 铁证对齐——恢复对象是旧值但实际
            // 不生效，tex.web show_eqtb 打的是 eqtb 现值）。
            SavedValue::Register { kind, idx, prev, retained } => {
                if !retained {
                    match (kind, prev) {
                        (RegKind::Count, RegValue::Count(v)) => {
                            self.registers.set_count(idx, v);
                            let _ = self.sink.count_changed(idx, v);
                        }
                        (RegKind::Dimen, RegValue::Dimen(v)) => {
                            self.registers.set_dimen(idx, v);
                            let _ = self.sink.dimen_changed(idx, v);
                        }
                        (RegKind::Skip, RegValue::Skip(v)) => {
                            self.registers.set_skip(idx, v);
                            let _ = self.sink.skip_changed(idx, v);
                        }
                        (RegKind::Muskip, RegValue::Muskip(v)) => self.registers.set_muskip(idx, v),
                        (RegKind::Toks, RegValue::Toks(v)) => self.registers.set_toks(idx, v),
                        _ => unreachable!("saved register kind/value mismatch"),
                    }
                }
            }
            SavedValue::Catcode { byte, prev } => self.catcodes.set(byte, prev),
            SavedValue::UnicodeCatcode { cp, prev } => match prev {
                Some(c) => self.catcodes.set_codepoint(cp, c),
                None => self.catcodes.remove_codepoint(cp),
            },
            SavedValue::Param { kind, prev, .. } => {
                if !retain {
                    self.params.set(kind, prev);
                }
            }
            SavedValue::Sfcode { byte, prev } => {
                self.sfcodes[byte as usize] = prev;
                let _ = self.sink.sfcode_changed(byte, prev);
            }
            SavedValue::Parshape { prev, retained } => {
                if !retained {
                    // 只恢复 VM 镜像，不推 sink（review P1）：end_group 的 restore
                    // 先于 sink.group_end，而排版侧开放段落在 sink.group_end 里
                    // **先折行、后弹 parshape_stack**（tex.web L21059-21069：
                    // end_graf 先于 unsave）。提前 set_parshape 会让组内末段按外层
                    // 形状折行（GT 探针 `\parshape 200pt` 后
                    // `\vbox{\parshape 60pt \noindent …}` 应为 60pt 两行）。
                    // 非静默组由 group_end 的 parshape_stack.pop 恢复；静默的
                    // 对齐单元组由 align_cell_begin/end 自管 parshape_stack。
                    self.parshape = prev;
                }
            }
            SavedValue::Output { prev, retained } => {
                // 组内已有 `\global\output` 时，陈旧存档不覆盖全局值
                //（tex.web unsave retaining，GT `\global\output{OC}` 出组仍 OC）。
                if !retained {
                    self.output_toks = prev;
                    let _ = self.sink.output_defined(self.output_toks.is_some());
                }
            }
            // 当前字体回滚（tex.web cur_font_loc 是 eqtb 字，随组恢复）。
            // 只改 expander 镜像：排版侧 NodeBuilder 有自己的 font_stack
            // （sink.rs group_begin/group_end 同语义），不再发 font_selected
            // 事件，否则会把排版器已经回滚好的字体再改一次。
            SavedValue::CurFont { prev } => self.cur_font = prev,
            SavedValue::DelCode { byte, prev } => match prev {
                Some(v) => {
                    self.delcodes.insert(u32::from(byte), v);
                }
                None => {
                    self.delcodes.remove(&u32::from(byte));
                }
            },
            SavedValue::MathCode { code, prev } => match prev {
                Some(v) => {
                    self.mathcodes.insert(code, v);
                }
                None => {
                    self.mathcodes.remove(&code);
                }
            },
            SavedValue::LcCode { byte, prev } => self.lccodes[byte as usize] = prev,
            SavedValue::UcCode { byte, prev } => self.uccodes[byte as usize] = prev,
            SavedValue::EveryToks { kind, prev, retained } => {
                // 组内后续 `\global\every*` 已生效时保留全局值（tex.web unsave：
                // eq_level==level_one → retaining；GT 实测
                // `\begingroup\everypar{B}\global\everypar{C}\endgroup` → C）。
                if !retained {
                    *match kind {
                        0 => &mut self.everypar_toks,
                        1 => &mut self.everyhbox_toks,
                        2 => &mut self.everyvbox_toks,
                        3 => &mut self.everycr_toks,
                        4 => &mut self.errhelp_toks,
                        5 => &mut self.everydisplay_toks,
                        // beamer/hyperref 内部 toks 参数（set_every_scoped kind 7/8）
                        7 => &mut self.pdf_page_attr_toks,
                        8 => &mut self.pdf_pages_attr_toks,
                        _ => &mut self.everymath,
                    } = prev;
                }
            }
            SavedValue::PenaltyArray { kind, prev } => {
                if (kind as usize) < self.penalty_arrays.len() {
                    self.penalty_arrays[kind as usize] = prev;
                }
            }
            SavedValue::XeTeXCharClass {
                code,
                prev,
                retained,
            } => {
                if !retained {
                    if prev == 0 {
                        self.xetex_charclasses.remove(&code);
                    } else {
                        self.xetex_charclasses.insert(code, prev);
                    }
                }
            }
            SavedValue::XeTeXInterCharToks {
                pair,
                prev,
                retained,
            } => {
                if !retained {
                    match prev {
                        Some(toks) => {
                            self.xetex_interchartoks.insert(pair, toks);
                        }
                        None => {
                            self.xetex_interchartoks.remove(&pair);
                        }
                    }
                }
            }
            SavedValue::UnicodeLcCode { code, prev } => {
                if prev == 0 {
                    self.unicode_lccodes.remove(&code);
                } else {
                    self.unicode_lccodes.insert(code, prev);
                }
            }
            SavedValue::UnicodeUcCode { code, prev } => {
                if prev == 0 {
                    self.unicode_uccodes.remove(&code);
                } else {
                    self.unicode_uccodes.insert(code, prev);
                }
            }
        }
        if let Some(body) = trace {
            // \\tracingassigns 开启时组恢复不打 {restoring}（tex.web：恢复走
            // tracingassigns 的 changing/into 语义或静默；参考 etrip 无恢复行）
            if !body.is_empty() && !self.tracing_assigns() {
                let verb = if retain { "retaining" } else { "restoring" };
                let _ = self.sink.write16(format!("{{{verb} {body}}}\n"));
            }
        }
    }

    fn register_trace_body(&self, kind: RegKind, idx: usize, value: &RegValue) -> String {
        let shown = match (kind, value) {
            (RegKind::Count, RegValue::Count(v)) => v.to_string(),
            (RegKind::Dimen, RegValue::Dimen(v)) => format!("{}pt", format_dimen(*v)),
            (RegKind::Skip, RegValue::Skip(v)) => format_glue(*v),
            (RegKind::Muskip, RegValue::Muskip(v)) => format_mu_glue(*v),
            (RegKind::Toks, RegValue::Toks(v)) => self.show_toks(v),
            _ => unreachable!("saved register kind/value mismatch"),
        };
        format!("{}{}={shown}", self.esc(reg_kind_name(kind)), idx)
    }

    /// 返回 `font` 对应的冻结字体选择器 csid（tex.web `font_id_base + font`）：
    /// 通过 `intern_internal` 分配独立内部槽（不进入用户查找表，普通 `\csname`
    /// 永远无法命中或别名化），永驻全局 `EqSlot::Font(font)`（不入 `save_stack`），
    /// 不可被普通赋值覆写；惰性确保槽位有效，兼顾 `.fmt` v27 加载的旧字体（无需改快照格式）。
    pub(super) fn frozen_font_cs(&mut self, font: u32) -> u32 {
        let fid = self
            .intern
            .intern_internal(&format!("{}{font}", crate::token::FROZEN_FONT_PREFIX));
        if !matches!(self.eqtb.slot(fid), EqSlot::Font(f) if *f == font) {
            self.eqtb.set_font(fid, font);
            self.eqtb.set_level(fid, 0);
        }
        fid
    }

    /// 返回内部 `\inaccessible` 槽（tex.web `frozen_protection`，用于 `get_r_token` 错误恢复）。
    pub(super) fn inaccessible_cs(&mut self) -> u32 {
        self.intern.intern_internal(crate::token::INACCESSIBLE_SLOT)
    }

    /// 是否冻结控制序列（tex.web `cur_cs > frozen_control_sequence`）：不可作为
    /// `\def`/`\let`/`\font` 等普通赋值目标。基于 `InternTable::is_internal` 槽身份判定，
    /// 普通用户通过 `\csname ^^@F123\endcsname` 构造的同名 cs 不会被误判。
    pub(super) fn is_frozen_cs(&self, csid: u32) -> bool {
        self.intern.is_internal(csid)
            && crate::token::parse_frozen_font_slot(self.intern.name(csid)).is_some()
    }

    /// 控制序列面向 TeX 显示/字符串化的名字（内部槽按身份解析，普通 cs 原样返回）。
    pub(super) fn resolve_cs_name(&self, csid: u32) -> &str {
        resolve_cs_name(csid, &self.intern, &self.font_cs_names)
    }

    // ---------- \tracingrestores 跟踪输出（tex.web restore_trace + show_eqtb） ----------

    /// 构造 `{restoring ...}` 的消息体（不含花括号与换行；tex.web `show_eqtb` 分区格式）。
    fn restore_trace_body(&self, v: &SavedValue) -> String {
        match v {
            SavedValue::Eqtb { csid, prev, .. } => {
                // tex.web restore_trace 用 print_cs（**总是带 escape**，单字符非字母
                // cs 如 \5 也显示 `\5`）——cs_name_display 会返裸字符，曾导致
                // `{restoring 5select font...}` 缺反斜杠；且 `=` 分隔符缺失。
                format!(
                    "{}={}",
                    self.esc(self.resolve_cs_name(*csid)),
                    self.slot_display(*csid, prev)
                )
            }
            SavedValue::Register { kind, idx, prev, .. } =>
                self.register_trace_body(*kind, *idx, prev),
            SavedValue::Param { kind, prev, .. } => {
                format!(
                    "{}={}",
                    self.esc(param_name(*kind)),
                    param_value_display(*prev)
                )
            }
            SavedValue::Sfcode { byte, prev } => format!("{}{}={}", self.esc("sfcode"), byte, prev),
            SavedValue::Output { prev, .. } => match prev {
                Some(t) => format!("{}={{{}}}", self.esc("output"), self.show_toks(t)),
                None => format!("{}=", self.esc("output")),
            },
            SavedValue::LcCode { byte, prev } => {
                format!("{}{}={}", self.esc("lccode"), byte, prev)
            }
            SavedValue::DelCode { byte, prev } => format!(
                "{}{}={}",
                self.esc("delcode"),
                byte,
                prev.unwrap_or(0)
            ),
            SavedValue::MathCode { code, prev } => format!(
                "{}{}={}",
                self.esc("mathcode"),
                code,
                prev.unwrap_or(0)
            ),
            // tex.web 恢复跟踪不覆盖：HyphenChar/SkewChar/PenaltyArray
            // （参考 trip.log 无对应 restoring 行）。
            _ => String::new(),
        }
    }

    /// 当前 escape 字符（`\escapechar`，misc[34]）。tex.web print_esc：仅
    /// `0<=esc<256` 才打印转义字符——负数（plain \newif 的 -1）与 256 都不可见。
    fn escape_char_str(&self) -> String {
        let esc = self.params.misc[34];
        if (0..=255).contains(&esc) {
            char::from_u32(esc as u32)
                .map(|c| c.to_string())
                .unwrap_or_default()
        } else {
            String::new()
        }
    }

    /// `print_esc(s)`：escape 字符 + 字符串。
    fn esc(&self, s: &str) -> String {
        format!("{}{}", self.escape_char_str(), s)
    }

    /// `print_cs` 语义：单字符非字母 cs 直接显示字符（无 escape）；
    /// 其余 escape + 名字（tex.web §5598）。
    fn cs_name_display(&self, csid: u32) -> String {
        let name = self.resolve_cs_name(csid);
        let b = name.as_bytes();
        if b.len() == 1 && !b[0].is_ascii_alphabetic() {
            name.to_string()
        } else {
            self.esc(name)
        }
    }

    /// cs 名完整显示（tex.web print_cs）：名字中控制字符 → `^^` 记法
    /// （^^@=0、^^A=1…^^_=31、^^?=127、>127 十六进制 `^^XX`）——outer 报错
    /// 消息（`\a^^@^^@a` 等 cat 12 特殊 cs 名）对齐参考。
    fn cs_display_name(&self, csid: u32) -> String {
        let name = self.resolve_cs_name(csid);
        let mut body = String::new();
        for &b in name.as_bytes() {
            match b {
                0..=31 => {
                    body.push_str("^^");
                    body.push(char::from(b'@' + b));
                }
                127 => body.push_str("^^?"),
                128..=255 => body.push_str(&format!("^^{b:02X}")),
                _ => body.push(b as char),
            }
        }
        let b = name.as_bytes();
        if b.len() == 1 && !b[0].is_ascii_alphabetic() {
            body
        } else {
            format!("{}{}", self.escape_char_str(), body)
        }
    }

    /// token 列表 → 可见文本（tex.web `show_token_list(..., null, 32)`：
    /// 32 项截断后补 `\ETC.`；字符取字符、cs 带 escape、宏参数 `#n`）。
    fn show_toks(&self, toks: &[Token]) -> String {
        let mut s = String::new();
        for (i, t) in toks.iter().enumerate() {
            if i >= 32 {
                s.push_str(&self.esc("ETC."));
                break;
            }
            match t.kind() {
                TokenKind::Char => {
                    if let Some(ch) = t.charcode().and_then(char::from_u32) {
                        if t.catcode() == Some(Catcode::Parameter) {
                            s.push(ch);
                        }
                        s.push(ch);
                    }
                }
                TokenKind::ControlSeq => {
                    if let Some(csid) = t.csid() {
                        s.push_str(&self.cs_name_display(csid));
                        // print_cs 尾空格律（tex.web L5598，见 cs_trailing_space）：
                        // 控制词恒补（`macro:->\relax ` 尾空格同源；\detokenize
                        // 同规则）——宏体尾 cs（后面是组结束/结尾）也补
                        if cs_trailing_space(self.resolve_cs_name(csid), &self.catcodes) {
                            s.push(' ');
                        }
                    }
                }
                TokenKind::MacroParam => {
                    s.push('#');
                    if let Some(n) = t.param_number() {
                        s.push_str(&n.to_string());
                    }
                }
                TokenKind::EndGroup => {}
                TokenKind::EndTemplate => {}
            }
        }
        s
    }

    /// eqtb 槽值显示（tex.web `print_cmd_chr` + 宏体；无结尾点，供 `{restoring ...}`）。
    fn slot_display(&self, _csid: u32, slot: &EqSlot) -> String {
        match slot {
            EqSlot::Undefined => "undefined".to_string(),
            // 原语槽：显示规范名（`{restoring \box=\box}`；`\let\a\else` →
            // `\else`，pdfTeX 对拍 2026-09-11——见 primitive_name 注释）
            EqSlot::Primitive(p) => format!("\\{}", primitive_name(*p)),
            EqSlot::Macro(m) => {
                // tex.web print_cmd_chr `call` 臂（L23707 `print("macro")`）+
                // print_meaning（L6324-6327）：宏打印 = `macro:` 后接
                // **token_show(参数文本)** 再接 `->` + 宏体。参数文本含定界符
                // 与 `#n`（如 `\gdef\if@12{}` 的 `if`、`\def\a#1#2` 的 `#1#2`），
                // 此前只渲染 `#n` → 定界符丢失（`\uppercase{\gdef\if@12{}}`
                // 的 `\meaning\if@` 误报 `macro:->`，pdfTeX 为 `macro:if->`）。
                let params = self.show_toks(&m.value.params.text);
                let prefix = format!(
                    "{}{}{}",
                    if m.value.protected { "\\protected" } else { "" },
                    if m.value.params.long { "\\long" } else { "" },
                    if m.value.outer { "\\outer" } else { "" },
                );
                let space = if prefix.is_empty() { "" } else { " " };
                format!("{prefix}{space}macro:{params}->{}", self.show_toks(&m.value.body))
            }
            // \let 到字符：`char"XX`（print_esc("char") + print_hex）
            EqSlot::Char { charcode, .. } => {
                format!("{}\\\"{:X}", self.esc("char"), charcode)
            }
            // 字体槽：`select font <名>`（tex.web print_font_identifier——
            // e-TeX \tracingassigns `{changing \6=select font nullfont}`）
            EqSlot::Font(f) => {
                let name = if *f == 0 {
                    "nullfont".to_string()
                } else {
                    self.font_names
                        .get(*f as usize)
                        .and_then(|n| n.clone())
                        .unwrap_or_else(|| f.to_string())
                };
                format!("select font {name}")
            }
            EqSlot::Register(k, n) => format!("{}{}{}", self.esc(reg_kind_name(*k)), n, ""),
            EqSlot::Stream(_, n) => format!("{}{}", self.esc("write"), n),
            EqSlot::MathChar(code) => format!("{}{:X}", self.esc("mathchar\""), code),
            EqSlot::Alias(target) => {
                // \let 别名：沿链解析（防环）后显示目标槽
                let mut id = *target;
                let mut hops = 0;
                while let EqSlot::Alias(t) = self.eqtb.slot(id) {
                    id = *t;
                    hops += 1;
                    if hops > 64 {
                        break;
                    }
                }
                let slot = self.eqtb.slot(id).clone();
                self.slot_display(id, &slot)
            }
        }
    }

    /// 带作用域的宏定义：组内局部保存 + `\afterassignment` 触发。
    fn define_macro_scoped(&mut self, csid: u32, def: MacroDef) {
        let global = self.is_global();
        // e-TeX \tracingassigns（misc 5）：宏定义追踪（define_macro_scoped 不走
        // set_slot_scoped——这里补钩子）
        let tracing = self.tracing_assigns();
        let prev = if tracing {
            Some(self.eqtb.slot(csid).clone())
        } else {
            None
        };
        if !global && self.group_level > 0 {
            self.save_stack.push((
                self.group_level,
                SavedValue::Eqtb {
                    csid,
                    prev: self.eqtb.slot(csid).clone(),
                    prev_level: self.eqtb.level(csid),
                },
            ));
        }
        self.eqtb.define_macro(csid, def);
        self.eq_mark_level(csid, global);
        if tracing {
            let new = self.eqtb.slot(csid).clone();
            self.trace_assign(csid, global, prev.as_ref().expect("tracing 时已存"), &new);
        }
        self.finish_assignment();
    }
    /// cs 槽赋值后的层级登记（tex.web eq_level 最小两档化）：
    /// 全局赋值或底层组（group_level==0，tex.web cur_level=level_one）→ 0；
    /// 组内局部赋值 → 1。restore 侧以"当前层级==0"作 retain 守卫。
    fn eq_mark_level(&mut self, csid: u32, global: bool) {
        self.eqtb
            .set_level(csid, if global || self.group_level == 0 { 0 } else { 1 });
    }

    /// e-TeX \tracingassigns（misc 5）>0：赋值追踪（`{changing X=old}` +
    /// `{into X=new}`，全局为 `{globally changing ...}`；同值重新赋值为
    /// `{reassigning X=new}`——etrip L422-445 \tracingassigns 检查段）。
    fn trace_assign(&mut self, csid: u32, global: bool, prev: &EqSlot, new: &EqSlot) {
        // e-TeX 用 print_esc 显示 cs（\6 带反斜杠——cs_name_display 对单字符
        // 非字母返回裸字符，不适用）
        let name = self.esc(self.resolve_cs_name(csid));
        if prev == new {
            let _ = self.sink.write16(format!(
                "{{reassigning {name}={}}}\n",
                self.slot_display(csid, new)
            ));
        } else if global {
            let _ = self.sink.write16(format!(
                "{{globally changing {name}={}}}\n{{into {name}={}}}\n",
                self.slot_display(csid, prev),
                self.slot_display(csid, new)
            ));
        } else {
            let _ = self.sink.write16(format!(
                "{{changing {name}={}}}\n{{into {name}={}}}\n",
                self.slot_display(csid, prev),
                self.slot_display(csid, new)
            ));
        }
    }

    /// 带作用域的 eqtb 槽赋值（`\chardef`/`\countdef` 等；组内局部保存）。
    fn set_slot_scoped(&mut self, csid: u32, slot: EqSlot) {
        let global = self.is_global();
        self.set_slot_scoped_with(csid, slot, global, true);
    }

    /// 显式作用域版本（shorthand_def 两次绑定共用同一裁决时用）。
    /// `fire_after` 控制是否触发 `\afterassignment`——tex.web 的 after_assignment
    /// 在 prefixed_command **整条赋值结束后**触发一次，编号扫描前的临时 `\relax`
    /// 绑定不得提前引燃。
    fn set_slot_scoped_with(&mut self, csid: u32, slot: EqSlot, global: bool, fire_after: bool) {
        // e-TeX \tracingassigns（misc 5）：赋值追踪（changing/into/reassigning）
        if self.tracing_assigns() {
            let prev = self.eqtb.slot(csid).clone();
            self.trace_assign(csid, global, &prev, &slot);
        }
        if !global && self.group_level > 0 {
            self.save_stack.push((
                self.group_level,
                SavedValue::Eqtb {
                    csid,
                    prev: self.eqtb.slot(csid).clone(),
                    prev_level: self.eqtb.level(csid),
                },
            ));
        }
        *self.eqtb.slot_mut(csid) = slot;
        self.eq_mark_level(csid, global);
        if fire_after {
            self.finish_assignment();
        }
    }

    /// 只读版 `\global` 裁决（不消费旗标）。tex.web 的 `global_defs` 是**读取**
    /// 而非消费：shorthand_def 的临时 `define(p,relax,256)` 与最终 `define(p,a,..)`
    /// 同一裁决、同作用域。此前临时绑定走 `set_slot_scoped` 抢走了 `\global`
    /// 旗标，`\global\chardef\cs=\count15` 的最终绑定落成局部 → `\group_end:`
    /// 回滚成临时 `\relax` → expl3 `\ior_close:N`（`\cs_gset_eq:NN` 后重开流）
    /// 在 CaseFolding/SpecialCasing 段全链 `Missing number` 级联
    /// （2026-09-15 cd2 探针：pdfTeX `[out:\char"41]` vs NTex `[out:\relax]`）。
    fn peek_global(&self) -> bool {
        match self.params.misc[36] {
            n if n < 0 => false, // \globaldefs<0：显式 \global 也被取消
            0 => self.global_pending,
            _ => true, // \globaldefs>0：隐式 \global
        }
    }

    /// shorthand_def 编号扫描前的临时 `\relax` 绑定（tex.web L22906
    /// `define(p,relax,256)`）：**不消费 `\global`**、不引燃 `\afterassignment`
    /// （两者都是 prefixed_command 级语义，属于最终绑定）。
    fn set_slot_temp_relax(&mut self, csid: u32) {
        let global = self.peek_global();
        self.set_slot_scoped_with(csid, EqSlot::Primitive(Primitive::Relax), global, false);
    }

    /// e-TeX `\tracingassigns`：寄存器赋值追踪（`\count17=` 的
    /// changing/into/reassigning；tex.web 对寄存器赋值同样打点）。
    fn tracing_assigns(&self) -> bool {
        self.params.misc[5] > 0
    }

    fn trace_assign_register(
        &mut self,
        cmd: &str,
        idx: usize,
        global: bool,
        prev: &str,
        new: &str,
    ) {
        if !self.tracing_assigns() {
            return;
        }
        let name = format!("{}{}", self.esc(cmd), idx);
        if prev == new {
            let _ = self
                .sink
                .write16(format!("{{reassigning {name}={new}}}\n"));
        } else if global {
            let _ = self.sink.write16(format!(
                "{{globally changing {name}={prev}}}\n{{into {name}={new}}}\n"
            ));
        } else {
            let _ = self
                .sink
                .write16(format!("{{changing {name}={prev}}}\n{{into {name}={new}}}\n"));
        }
    }

    /// 消费 `\global` 前缀（每个赋值只消费一次）。
    ///
    /// tex.web `prefixed_command` 的 `\globaldefs` 调整：`>0` 时所有赋值
    /// 隐式全局化；`<0` 时取消显式 `\global`（局部化）。所有赋值路径（def/let/
    /// 寄存器/chardef 族/字体/参数）都经此处取作用域，是唯一收口点。
    fn is_global(&mut self) -> bool {
        let g = self.global_pending;
        self.global_pending = false;
        match self.params.misc[36] {
            n if n < 0 => false, // \globaldefs<0：显式 \global 也被取消
            0 => g,
            _ => true, // \globaldefs>0：隐式 \global
        }
    }

    /// 赋值完成后触发 `\\afterassignment`。
    fn finish_assignment(&mut self) {
        if let Some(tok) = self.afterassignment.take() {
            self.unread(tok);
        }
    }

}

// ---------- \tracingrestores 显示辅助（自由函数） ----------

/// 内部参数显示名（tex.web `print_param`/`print_length_param`/`print_skip_param`）。
fn param_name(kind: ParamKind) -> &'static str {
    use ParamKind::*;
    match kind {
        ParIndent => "parindent",
        BaselineSkip => "baselineskip",
        LineSkip => "lineskip",
        LineSkipLimit => "lineskiplimit",
        HSize => "hsize",
        Tolerance => "tolerance",
        VSize => "vsize",
        TopSkip => "topskip",
        MaxDepth => "maxdepth",
        ParSkip => "parskip",
        ParFillSkip => "parfillskip",
        XSpaceSkip => "xspaceskip",
        AboveDisplaySkip => "abovedisplayskip",
        BelowDisplaySkip => "belowdisplayskip",
        AboveDisplayShortSkip => "abovedisplayshortskip",
        BelowDisplayShortSkip => "belowdisplayshortskip",
        PreDisplayPenalty => "predisplaypenalty",
        PostDisplayPenalty => "postdisplaypenalty",
        LeftSkip => "leftskip",
        RightSkip => "rightskip",
        PrevDepth => "prevdepth",
        InterLinePenalty => "interlinepenalty",
        ClubPenalty => "clubpenalty",
        WidowPenalty => "widowpenalty",
        DisplayWidowPenalty => "displaywidowpenalty",
        HangIndent => "hangindent",
        SpaceSkip => "spaceskip",
        TabSkip => "tabskip",
        LastSkip => "lastskip",
        Hfuzz => "hfuzz",
        Vfuzz => "vfuzz",
        BoxMaxDepth => "boxmaxdepth",
        SplitMaxDepth => "splitmaxdepth",
        SplitTopSkip => "splittopskip",
        EmergencyStretch => "emergencystretch",
        DisplayWidth => "displaywidth",
        DisplayIndent => "displayindent",
        DelimiterShortfall => "delimitershortfall",
        MathSurround => "mathsurround",
        LastKern => "lastkern",
        PageStretch => "pagestretch",
        PageFilStretch => "pagefilstretch",
        PageFillStretch => "pagefillstretch",
        EndlineChar => "endlinechar",
        NewlineChar => "newlinechar",
        DefaultHyphenChar => "defaulthyphenchar",
        DefaultSkewChar => "defaultskewchar",
        Mag => "mag",
        NullDelimiterSpace => "nulldelimiterspace",
        ScriptSpace => "scriptspace",
        OverfullRule => "overfullrule",
        VOffset => "voffset",
        HOffset => "hoffset",
        PdfLinkMargin => "pdflinkmargin",
        MiscInt(idx) => misc_int_name(idx),
    }
}

/// 参数值显示（`{restoring \lineskip=0.0pt plus 40.0pt}` 等；`\the` 同格式）。
fn param_value_display(v: ParamValue) -> String {
    match v {
        ParamValue::Number(n) => n.to_string(),
        ParamValue::Dimen(d) => format!("{}pt", format_dimen(d)),
        ParamValue::Glue(g) => format_glue(g),
    }
}

/// 内部整数参数（misc 数组）显示名（与 [`crate::expand::int_param_index`] 反向）。
fn misc_int_name(idx: usize) -> &'static str {
    match idx {
        0 => "tracingstats",
        1 => "tracinglostchars",
        2 => "tracingonline",
        3 => "tracingcommands",
        4 => "tracingrestores",
        5 => "tracingassigns",
        6 => "tracinggroups",
        7 => "tracingifs",
        8 => "tracingscantokens",
        9 => "tracingnesting",
        10 => "lefthyphenmin",
        11 => "righthyphenmin",
        12 => "hbadness",
        13 => "pretolerance",
        14 => "showboxdepth",
        15 => "showboxbreadth",
        16 => "language",
        17 => "savinghyphcodes",
        18 => "savingvdiscards",
        19 => "interactionmode",
        20 => "texxetstate",
        22 => "lastlinefit",
        23 => "predisplaydirection",
        // 24 曾映射 everyeof，已改 toks 字段语义（占位保留）
        25 => "deadcycles",
        26 => "tracingmacros",
        27 => "tracingoutput",
        28 => "errorcontextlines",
        29 => "tracingparagraphs",
        30 => "pagediscards",
        31 => "splitdiscards",
        32 => "lostchars",
        33 => "delimiterfactor",
        34 => "escapechar",
        35 => "vbadness",
        36 => "globaldefs",
        37 => "floatingpenalty",
        38 => "linepenalty",
        39 => "binoppenalty",
        40 => "relpenalty",
        41 => "adjdemerits",
        42 => "looseness",
        43 => "maxdeadcycles",
        44 => "hangafter",
        45 => "uchyph",
        46 => "fam",
        47 => "hyphenpenalty",
        48 => "doublehyphendemerits",
        49 => "finalhyphendemerits",
        50 => "holdinginserts",
        51 => "prevgraf",
        52 => "insertpenalties",
        53 => "day",
        54 => "month",
        55 => "year",
        56 => "time",
        57 => "brokenpenalty",
        58 => "exhyphenpenalty",
        59 => "tracingpages",
        60 => "parshape",
        // LaTeX 兼容第八刀：pdfTeX 原语状态（misc 63/64）
        63 => "pdfoutput",
        64 => "pdfrandomseed",
        // 图片管线 Step A：\pdflastximage（misc 67）
        67 => "pdflastximage",
        68 => "pdfminorversion",
        // microtype 尾刀（刀 I）：模式开关整数参数（misc 69/70）
        69 => "pdfprotrudechars",
        70 => "pdfadjustspacing",
        _ => "?",
    }
}
