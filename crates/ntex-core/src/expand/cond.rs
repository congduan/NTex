impl Expander {
    // ---------- M1-9 条件 ----------

    /// 沿 Alias 链解析到**最终槽**（单一事实源）。
    ///
    /// 为什么必须统一走这里：expl3 把**所有** TeX 原语做成间接别名
    /// （`l3names.dtx:108` `\@@_primitive:NN #1#2 { \tex_global:D \tex_let:D #2 #1 }`），
    /// 且 `\else:`/`\fi:`/`\or:` 是**两层**别名
    /// （`\else` ← `\tex_else:D` ← `\else:`）。任何「只 match `EqSlot::Primitive`
    /// 而不跟随 Alias」的判定都会让 expl3 条件全灭——2026-09-11 实测：
    /// `cond_op` 曾经直接 `_ => None`，导致所有 `\prg_new_conditional` 派生的
    /// `:TF` 分派失效（`\bool_if:NTF` / `\int_compare:nNnTF` /
    /// `\sys_if_engine_*:TF` **两分支都执行**）。
    ///
    /// 环检测：别名链可成环（`\let\a\b \let\b\a` → a↔b 互指），无环链长至多
    /// = csid 总数（有界）；遇环返回 `None`（环无确定含义）。与
    /// [`Self::meaning_key`] 的 A7 处置一致——仓库契约要求畸形输入不 panic 不死循环。
    fn resolve_slot(&self, csid: u32) -> Option<EqSlot> {
        let mut id = csid;
        let mut seen: Vec<u32> = Vec::with_capacity(8);
        while let EqSlot::Alias(target) = self.eqtb.slot(id) {
            if seen.contains(&id) {
                return None;
            }
            seen.push(id);
            id = *target;
        }
        Some(self.eqtb.slot(id).clone())
    }

    fn cond_op(&self, tok: Token) -> Option<CondOp> {
        let csid = tok.csid()?;
        // 跟随 Alias 链——`\else:`/`\fi:`/`\or:` 是两层别名，不跟随即失效。
        match self.resolve_slot(csid)? {
            EqSlot::Primitive(p) => CondOp::from_prim(p),
            _ => None,
        }
    }

    /// 是否处于跳过模式（最内层条件帧在跳过）。
    fn is_skipping(&self) -> bool {
        self.cond_stack
            .last()
            .is_some_and(|f| f.state == CondState::Skipping)
    }

    /// 条件状态机单步推进。
    ///
    /// `tok` 为当前条件 token 本身：tex.web @<Terminate the current conditional
    /// and skip to \fi@> 在 `if_limit=if_code`（本 `\if` 参数扫描中，对应本引擎
    /// 栈顶 `CondState::Evaluating`）时执行 `insert_relax`——**回退该 token 并
    /// 在其前插入 frozen `\relax`**（`cur_tok:=…cur_cs; back_input; cur_tok:=
    /// …frozen_relax; back_input`），token 不消费、条件机不推进；否则 `\fi`/
    /// `\else`/`\or` 在操作数位会被当 "Extra" 吞掉，本 `\if` 的跳过区扫描
    /// 便失去闭合边界（TRIP L313 `\if\the\badness\fi\message{…}` 曾因此
    /// `\if 缺少 \fi` 致命）。
    fn step_conditional(&mut self, op: CondOp, tok: Token) -> Result<()> {
        if diag_enabled("NTEX_COND_TRACE") {
            let frames: Vec<String> = self
                .cond_stack
                .iter()
                .map(|f| {
                    format!(
                        "{}{}{}",
                        if f.is_case { "C" } else { "I" },
                        match f.state {
                            CondState::Processing => "P",
                            CondState::Skipping => "S",
                            CondState::Evaluating => "V",
                        },
                        if f.else_seen { "e" } else { "-" }
                    )
                })
                .collect();
            eprintln!(
                "[trace-cond] op={:?} 前栈深={} 组级={} [{}]",
                op,
                self.cond_stack.len(),
                self.group_level,
                frames.join(" ")
            );
        }
        // tex.web insert_relax 门：`if cur_chr>if_limit then if if_limit=if_code
        // then insert_relax`（\or/\else/\fi 码均 > if_code）。
        if matches!(op, CondOp::Fi | CondOp::Else | CondOp::Or)
            && self
                .cond_stack
                .last()
                .is_some_and(|f| f.state == CondState::Evaluating)
        {
            let Some(relax_csid) = self.intern.lookup("relax") else {
                // builtins 恒注册 relax；不可达防御（引擎契约：不 panic）
                self.report_error("Extra \\fi.");
                return Ok(());
            };
            self.unread(tok);
            self.unread(Token::control_sequence(relax_csid));
            return Ok(());
        }
        match op {
            CondOp::Fi => {
                if let Some(frame) = self.cond_stack.pop() {
                    // 恢复外层条件的类型/分支（TeX：\fi 弹出后 cur_if 回到外层）
                    self.cur_if_type = frame.saved_if_type;
                    self.cur_if_branch = frame.saved_if_branch;
                } else {
                    // TeX 错误恢复：`! Extra \fi.` —— 记录消息并继续（ETRIP 的
                    // \scantokens 恶魔测试会故意制造多余 \fi/\else）。
                    self.report_error("Extra \\fi.");
                }
                Ok(())
            }
            CondOp::Else => {
                let Some(top) = self.cond_stack.last_mut() else {
                    self.report_error("Extra \\else.");
                    return Ok(());
                };
                if top.else_seen {
                    self.report_error("Extra \\else.");
                    return Ok(());
                }
                top.else_seen = true;
                // TeX：\\else 后进入 false 分支（\\currentifbranch=-1）
                self.cur_if_branch = -1;
                match top.state {
                    CondState::Skipping => {
                        // \\ifcase 的 \\else 是兜底落点，但仅当分支尚未选中：
                        // - n<0（负数跳过，ors_left=None）或 n>0 未跳够 → 进入 else 分支
                        // - 已选中分支（case_selected）后遇多余 \\or 转 Skipping → \\else
                        //   是选中分支后的内容，保持跳过
                        // 惰性帧（嵌套在某个被跳过的假支里，owns_skip=false）一律
                        // 保持 Skipping——tex.web `pass_text` 对嵌套条件只计数，
                        // 其 `\else`/`\or` 是弃 token，绝不触发分支切换。
                        // 活跃 ifcase 跳过（n>0 或 n<0） owns_skip=true（IfCase 臂置位）。
                        if top.is_case && !top.case_selected && top.owns_skip {
                            top.state = CondState::Processing;
                        }
                    }
                    CondState::Processing => {
                        top.state = CondState::Skipping;
                        top.owns_skip = false;
                    }
                    // Evaluating（求值中）已被上方 insert_relax 门拦截，此处
                    // 不可达；防御性不推进状态。
                    CondState::Evaluating => {}
                }
                Ok(())
            }
            CondOp::Or => {
                let Some(top) = self.cond_stack.last_mut() else {
                    self.report_error("Extra \\or.");
                    return Ok(());
                };
                if !top.is_case {
                    // tex.web `@<Terminate the current conditional...@>`：非 case
                    // 条件的 \or 在 Processing（if_limit=else_code/fi_code <
                    // or_code）报 "! Extra \or." 并忽略；在 Skipping（已跳过
                    // 真支后跳过 else 支，tex.web `while cur_chr<>fi_code do
                    // pass_text` 重入 pass_text）静默忽略——GT 实证
                    // `\iftrue \else \or \fi`、`\ifx\a\a T\else{\let\x\or}E\fi`
                    // 均无错误。
                    if top.state != CondState::Skipping {
                        self.report_error("Extra \\or.");
                    }
                    return Ok(());
                }
                match top.state {
                    CondState::Skipping => {
                        if let Some(k) = top.ors_left {
                            if k == 1 {
                                // 跳够 \\or：该分支被选中（\\currentifbranch=+1）
                                top.state = CondState::Processing;
                                top.ors_left = None;
                                top.case_selected = true;
                                self.cur_if_branch = 1;
                            } else {
                                top.ors_left = Some(k - 1);
                            }
                        }
                    }
                    CondState::Processing => {
                        top.state = CondState::Skipping;
                        top.owns_skip = false;
                        self.cur_if_branch = -1;
                    }
                    // 同 Else 臂：Evaluating 已被 insert_relax 门拦截，不可达。
                    CondState::Evaluating => {}
                }
                Ok(())
            }
            CondOp::If
            | CondOp::IfCat
            | CondOp::IfNum
            | CondOp::IfDim
            | CondOp::IfX
            | CondOp::IfOdd
            | CondOp::IfTrue
            | CondOp::IfFalse
            | CondOp::IfDefined
            | CondOp::IfCsname
            | CondOp::IfInCsname
            | CondOp::IfPrimitive
            | CondOp::IfInner
            | CondOp::IfVMode
            | CondOp::IfHMode
            | CondOp::IfMMode
            | CondOp::IfEof
            | CondOp::IfVoid
            | CondOp::IfHBox
            | CondOp::IfVBox
            | CondOp::IfFontChar => {
                // e-TeX（M4-5）：`\unless` 取反下一个条件（类型码同时取负）
                let neg = std::mem::take(&mut self.unless_pending);
                if diag_enabled("NTEX_IFX_TRACE") {
                    eprintln!("[trace-ifx] step op={op:?} neg={neg}");
                }
                if diag_enabled("NTEX_COND_BACKTRACE") && matches!(op, CondOp::IfCat | CondOp::IfX)
                {
                    eprintln!(
                        "[trace-ifx] backtrace op={op:?}:\n{}",
                        std::backtrace::Backtrace::force_capture()
                    );
                }
                let code = Self::if_type_code(op) * if neg { -1 } else { 1 };
                // TeX：`\if*` 遇到即置新类型（参数扫描期间 branch=0）
                let saved_type = self.cur_if_type;
                let saved_branch = self.cur_if_branch;
                self.cur_if_type = code;
                self.cur_if_branch = 0;
                if self.is_skipping() {
                    // 惰性：不评估测试，仅计数（未走的分支中的宏不被展开）
                    self.cond_stack.push(CondFrame {
                        is_case: false,
                        state: CondState::Skipping,
                        owns_skip: false,
                        ors_left: None,
                        else_seen: false,
                        case_selected: false,
                        saved_if_type: saved_type,
                        saved_if_branch: saved_branch,
                        if_type: code,
                        line: self.error_line_no(),
                    });
                    return Ok(());
                }
                // tex.web conditional（§L9725）：**先压条件栈、再求值**——
                // 操作数扫描（get_x_token）遇嵌套 `\if*` 会递归建帧，父帧必须
                // 已在栈上，后续 `\fi`/`\else` 的归属（弹最内层帧）才与 tex.web
                // 一致。此前"求值后才压帧"使操作数扫描建的嵌套帧排到父帧
                // **之下**，`\fi` 误弹父帧 → `\else` 落到嵌套帧上报 Extra
                // \else、假支文本泄漏输出（`\if n\if c o N\else n\fi X T\else
                // F\fi` 应输出 "X T" 而非 "X TF"，2026-09-05 对照真实 TeX）。
                // 第十七刀：初始状态用 Evaluating（tex.web if_limit=if_code），
                // 求值中操作数位遇 `\or`/`\else`/`\fi` 走 insert_relax 门而非
                // 弹帧/报 Extra（TRIP L313 `\if\the\badness\fi`）；truth 后转
                // Processing（if_limit=else_code）。
                self.cond_stack.push(CondFrame {
                    is_case: false,
                    state: CondState::Evaluating,
                    owns_skip: false,
                    ors_left: None,
                    else_seen: false,
                    case_selected: false,
                    saved_if_type: saved_type,
                    saved_if_branch: saved_branch,
                    if_type: code,
                    line: self.error_line_no(),
                });
                let target = self.cond_stack.len();
                // TeX 错误恢复：条件求值失败（Arithmetic overflow / Missing number
                // 等）后按 false 继续——条件帧照常保留（truth=false 走 skip_ahead），
                // 否则后续 \else/\fi 找不到帧全部错乱（etrip L805-873 \1 体
                // \ifnum 的 overflow 连锁 → l.880 Extra \else + Missing =）。
                let mut truth = self.evaluate_if(op).unwrap_or_default();
                if neg {
                    truth = !truth;
                }
                if truth {
                    // 求值完成：if_limit=else_code（Processing，\else 合法、
                    // \or 报 Extra）。按 target-1 下标本帧转换——求值期间嵌套
                    // 帧可能压在本帧之上，last_mut() 会转错帧（V1 死循环根因）。
                    if let Some(top) = self.cond_stack.get_mut(target - 1) {
                        top.state = CondState::Processing;
                    }
                }
                self.cur_if_branch = if truth { 1 } else { -1 };
                // tex.web：\if 求值后打印 {true}/{false}（tracing_commands>0；
                // 跳过区的 \if 惰性分支不评估不打印——上方 return 已处理）
                if self.params.misc[3] > 0 && self.trace_suppress == 0 {
                    let _ = self.sink.write16(if truth {
                        "{true}".into()
                    } else {
                        "{false}".into()
                    });
                }
                if !truth {
                    // tex.web：false → conditional 内部 pass_text 跳到本帧的
                    // `\else`（帧转 Processing 留栈等 \fi）或 `\fi`（帧直接弹
                    // 出闭合）。target 在压帧后、求值前取得——求值期间操作数
                    // 扫描建的嵌套帧在本帧之上，不得计入本条件的收口深度。
                    // 若等外层主循环跳过，扫描内部的条件（TRIP L82
                    // `\scriptspace...\ifnum'\ifnum10=10 12="\fi`）已错位——
                    // \fi 必须闭合栈顶的内层帧（内层 \ifnum），而本条件的跳过
                    // 恰好消费该 \fi 结束。
                    self.skip_ahead(target, saved_type, saved_branch)?;
                }
                Ok(())
            }
            CondOp::IfCase => {
                let neg = std::mem::take(&mut self.unless_pending);
                let code = Self::if_type_code(op) * if neg { -1 } else { 1 };
                let saved_type = self.cur_if_type;
                let saved_branch = self.cur_if_branch;
                self.cur_if_type = code;
                self.cur_if_branch = 0;
                if self.is_skipping() {
                    self.cond_stack.push(CondFrame {
                        is_case: true,
                        state: CondState::Skipping,
                        owns_skip: false,
                        ors_left: None,
                        else_seen: false,
                        case_selected: false,
                        saved_if_type: saved_type,
                        saved_if_branch: saved_branch,
                        if_type: code,
                        line: self.error_line_no(),
                    });
                    return Ok(());
                }
                // 同 If 臂：先压 Evaluating 帧再 scan_number——数字扫描
                // （tex.web scan_int 的 get_x_token 对 if_test 同样 expand）期间
                // 嵌套条件建的帧必须排到本帧之上；`\else`/`\fi` 在数字位同样走
                // insert_relax 门（if_limit=if_code）。
                self.cond_stack.push(CondFrame {
                    is_case: true,
                    state: CondState::Evaluating,
                    owns_skip: false,
                    ors_left: None,
                    else_seen: false,
                    // n==0：case 0 直接选中（遇多余 \or/\else 保持跳过）
                    case_selected: false,
                    saved_if_type: saved_type,
                    saved_if_branch: saved_branch,
                    if_type: code,
                    line: self.error_line_no(),
                });
                let target = self.cond_stack.len();
                let n = self.scan_number()?;
                // tex.web if_case（L9877-9880）：scan_int 后打 `{case N}`
                // （tracing_commands>1）。TRIP GT 的 `{case 3}` 轨迹线。
                if self.params.misc[3] > 1 && self.trace_suppress == 0 {
                    let _ = self.sink.write16(format!("{{case {n}}}"));
                }
                // TeX：n<0 时跳过所有 \or 直到 \else（\ifcase-1 → else 分支）
                self.cur_if_branch = if n == 0 { 1 } else { -1 };
                // 同 If 臂：按 target-1 下标本帧设置（scan_number 期间嵌套
                // 条件帧可能压在本帧之上，last_mut() 会设错帧）。
                let Some(frame) = self.cond_stack.get_mut(target - 1) else {
                    return Ok(());
                };
                frame.state = if n == 0 {
                    CondState::Processing
                } else {
                    CondState::Skipping
                };
                // 活跃跳过（n>0 找选中分支、n<0 直奔 \else）都拥有本帧的跳过——
                // `\else` 到来时才允许转 Processing。惰性嵌套帧（跳过区里 lazy
                // 计数的 ifcase）保持 owns_skip=false，`\else` 是弃 token。
                frame.owns_skip = n != 0;
                frame.ors_left = (n > 0).then_some(n as usize);
                frame.case_selected = n == 0;
                Ok(())
            }
        }
    }

    /// TeX `skip_ahead`：false 条件求值后立即跳到匹配的 `\else`/`\or`/`\fi`。
    /// `target` = **本条件帧的下标 + 1**，必须在压本帧后、求值前确定——求值
    /// 期间操作数扫描可能在**本帧之上**再建嵌套条件帧（tex.web 先压栈再求
    /// 值），进入本函数时 `cond_stack.len()` 已被嵌套帧抬高，快照会把嵌套
    /// 帧的 `\fi` 误判为本条件的收口（V2：`\if n\if c o N\else m\fi X T\else
    /// F\fi` 应 F 而非输入栈爆栈）。期间：
    /// - 普通 token 丢弃（不展开）；
    /// - 嵌套 `\if*` 惰性计数（压 Skipping 帧，`\fi` 时弹出）；
    /// - 嵌套的 `\else`/`\or` 不计数（TeX skip_ahead 同样忽略）；
    /// - 到达本层级的 `\fi` → 弹出本帧，本条件直接闭合；
    /// - 到达本层级的 `\else`/`\or` → 本帧转 Processing（等价 tex.web
    ///   common_ending：else 后 if_limit=fi_code 留栈等 \fi）。
    fn skip_ahead(&mut self, target: usize, saved_type: i32, saved_branch: i32) -> Result<()> {
        loop {
            let Some((tok, _ne)) = self.fetch()? else {
                // 输入耗尽：tex.web final_cleanup 走可恢复的 Incomplete \if 报告，
                // 不把跳过假支时的 EOF 升级为 fatal。这里只收口本次条件及其
                // 嵌套帧，保留进入展开区域前已经存在的外层条件。
                for f in self.cond_stack[target - 1..].iter().rev() {
                    let _ = self.sink.write16(format!(
                        "! Incomplete {}; all text was ignored after line {}.\n",
                        Self::if_type_name(f.if_type),
                        f.line
                    ));
                }
                self.cond_stack.truncate(target - 1);
                self.cur_if_type = saved_type;
                self.cur_if_branch = saved_branch;
                return Ok(());
            };
            let Some(op) = self.cond_op(tok) else {
                // TeX：跳过 text 中出现 outer 宏 → "Incomplete \if...; all text
                // was ignored after line N." + "A forbidden control sequence
                // occurred in skipped text."（tex.web `get_next` 的 forbidden 检查）。
                // 插入 `\fi` 结束跳过、offending cs 放回输入流（TRIP L363
                // `\^^C{{ \span\ifcase3 \lo...`：\lo 为 \outer，触发本恢复）。
                if let Some(csid) = tok.csid() {
                    if let EqSlot::Macro(m) = self.eqtb.slot(csid) {
                        // 槽形式匹配（`MacroDef::active_slot`）：active char 与
                        // 同名单字符 cs 在 tex.web 是两个槽
                        if m.value.outer && m.value.active_slot == tok.is_active() {
                            let name = self.intern.name(csid).to_owned();
                            let ln = self.error_line_no();
                            let _ = self.sink.write16(format!(
                                "! Incomplete \\if; all text was ignored after line {ln}.\n\
                                 <inserted text>\n                \\fi \n\
                                 <to be read again>\n                   \\{name}\n\
                                 A forbidden control sequence occurred in skipped text.\n\
                                 This kind of error happens when you say `\\if...' and forget\n\
                                 the matching `\\fi'. I've inserted a `\\fi'; this might work.\n"
                            ));
                            self.unread(tok);
                            // 连本帧在内全部弹出（插入的 \fi 已隐含闭合本条件）
                            while self.cond_stack.len() >= target {
                                self.cond_stack.pop();
                            }
                            self.cur_if_type = saved_type;
                            self.cur_if_branch = saved_branch;
                            return Ok(());
                        }
                    }
                }
                continue; // 普通 token 丢弃
            };
            match op {
                CondOp::Fi => {
                    if self.cond_stack.len() == target {
                        // 本条件的 \fi：弹出本帧直接闭合，恢复外层类型
                        self.cond_stack.pop();
                        self.cur_if_type = saved_type;
                        self.cur_if_branch = saved_branch;
                        return Ok(());
                    }
                    self.cond_stack.pop(); // 嵌套条件闭合
                }
                CondOp::Else => {
                    if self.cond_stack.len() == target {
                        // 本条件的 \else：进入 else 分支
                        return self.enter_skipped_branch(op, saved_type, saved_branch);
                    }
                    // 嵌套条件的 \else/\or：TeX skip_ahead 忽略，不计数
                }
                CondOp::Or => {
                    if self.cond_stack.len() == target {
                        // 本条件的 \or（非 case）：tex.web `@<Skip to \else or
                        // \fi...@>` 的 loop——报 "! Extra \or." 后**继续 pass_text
                        // 跳过**（不转 Processing），直到同层 \else/\fi。
                        self.enter_skipped_branch(op, saved_type, saved_branch)?;
                    }
                    // 嵌套条件的 \else/\or：TeX skip_ahead 忽略，不计数
                }
                _ => {
                    // 嵌套条件开始：惰性计数（跳过中不评估测试）
                    self.cond_stack.push(CondFrame {
                        is_case: matches!(op, CondOp::IfCase),
                        state: CondState::Skipping,
                        owns_skip: false,
                        ors_left: None,
                        else_seen: false,
                        case_selected: false,
                        saved_if_type: self.cur_if_type,
                        saved_if_branch: self.cur_if_branch,
                        if_type: Self::if_type_code(op),
                        line: self.error_line_no(),
                    });
                }
            }
        }
    }

    /// 展开上下文里"开着的跳过区"的急切消费（tex.web `expand`：`\else`/`\or`
    /// 的 `fi_or_else` 处理是 `while cur_chr<>fi_code do pass_text; pop`，
    /// false 的 `\if*` 也由 `conditional` 就地 `pass_text`——分支从不滞留）。
    ///
    /// 主循环对"待丢弃的分支"是**惰性**跳过（`process_one` 逐 token 丢弃、
    /// `\fi` 到来才弹帧），在逐 token 路径上与 tex.web 等价。但 `\expandafter`
    /// 会把 token 推回输入流——若推回时条件帧仍处于 Skipping，推回的 token
    /// 会被惰性跳过区吞掉（latex.ltx L488 `\newbox` → `\e@alloc` 的
    /// `\global\ifnum…\expandafter\chardef\else…\fi\voidb@x\allocationnumber`
    /// 即此：`\chardef` 被吞、`\voidb@x` 落空成 undefined）。展开上下文
    /// （`exec_expandafter` / `expand_once` 的 Expandafter 臂）在推进条件机后
    /// 用本函数把仍开着的跳过区就地消费，对齐 tex.web 的急切语义。
    ///
    /// `depth` 是刚进入 Skipping 的条件帧下标（调用前的 `cond_stack.len()`，
    /// `\else`/`\or` 为 len-1）。消费直到该帧**离开 Skipping**：`\fi` 弹出它，
    /// 或 `\ifcase` 的 `\or` 选中分支（回到 Processing——选中分支必须保持活）。
    /// 期间：普通 token 丢弃（不展开、不执行、不报错——pass_text 语义）；
    /// 嵌套 `\if*` 经条件机压惰性 Skipping 帧（等价 pass_text 的 `incr(l)`）；
    /// 本层级的 `\else`/`\or` 继续跳（`while cur_chr<>fi_code`）。输入耗尽不报
    /// 错——帧保持 Skipping，交给 `\end`/EOF 的 `Incomplete \if` 收口（与主
    /// 循环惰性路径一致）。
    fn drain_open_skip(&mut self, depth: usize) -> Result<()> {
        while self
            .cond_stack
            .get(depth)
            .is_some_and(|f| f.state == CondState::Skipping)
        {
            let Some((tok, noexpand)) = self.fetch()? else {
                return Ok(());
            };
            if noexpand {
                continue;
            }
            if let Some(op) = self.cond_op(tok) {
                self.step_conditional(op, tok)?;
            }
        }
        Ok(())
    }

    /// 该 cs 是否（沿别名链）指向 `\unless` 原语。
    fn slot_is_unless(&self, tok: Token) -> bool {
        let Some(csid) = tok.csid() else {
            return false;
        };
        matches!(
            self.resolve_slot(csid),
            Some(EqSlot::Primitive(Primitive::Unless))
        )
    }

    /// 展开位处理待展开 token = `\unless`（e-TeX `expand` 的 unless_code 臂）：
    /// **就地**取下一 token，是 `\if*` 则置 unless 旗标并立即按条件处理（求值、
    /// 压帧、必要时 `drain_open_skip` 急切消费假支），不是则原样退回。
    ///
    /// 为什么不能只置旗标：主循环里 `\unless` 置旗、下一个 `\if*` 再消费，
    /// 两步间隔为零；但 `\expandafter \A \unless \if_charcode:w …`（l3str
    /// `\str_tail:n`，`\reverse_if:N` = `\unless` 别名）里 `\unless` 是
    /// `\expandafter` 的一次展开对象——旗标置完即返回，`\A` 的定界实参扫描
    /// 随即把 `\if_charcode:w` **连同其操作数**当数据吞进实参（`#1 X #2` 扫到
    /// 第一个 `X`），宏体首 `\fi:` 落在空条件栈上报 "! Extra \fi"，条件帧
    /// 从此错位。latex.ltx l.6699 起 `\NewDocumentCommand` 首用经
    /// `\__cmd_check_definable_aux:nN` → `\str_tail:n` 触发（expl3 单独载入
    /// 不经此路径，故七~九刀 62s 全程无恙），错误恢复后 lthooks 区条件栈
    /// 失衡 → 全载后段 `\prg_return_*:` 归约挂死（第十刀）。
    ///
    /// 返回 `true` = 已就地消费（调用方放回 t1 后收工）；`false` = `\unless`
    /// 后非条件或输入耗尽——调用方走原路径（unless 按数据回填，旗标语义由
    /// 主循环兜底）。
    fn expand_unless_in_place(&mut self) -> Result<bool> {
        let Some((t3, _)) = self.fetch()? else {
            return Ok(false);
        };
        if diag_enabled("NTEX_IFX_TRACE") {
            self.dump_input_stack("unless-in-place");
        }
        if diag_enabled("NTEX_COND_BACKTRACE") {
            eprintln!(
                "[unless-in-place] backtrace:\n{}",
                std::backtrace::Backtrace::force_capture()
            );
        }
        match self.cond_op(t3) {
            Some(op) => {
                self.unless_pending = true;
                let before = self.cond_stack.len();
                self.step_conditional(op, t3)?;
                if !matches!(op, CondOp::Fi) {
                    let depth = if matches!(op, CondOp::Else | CondOp::Or) {
                        before.saturating_sub(1)
                    } else {
                        before
                    };
                    self.drain_open_skip(depth)?;
                }
                Ok(true)
            }
            None => {
                // `\unless` 后非 `\if*`：e-TeX 此处报错；保守退回 token 走
                // 原路径（不丢 token，不置旗标）。
                self.unread(t3);
                Ok(false)
            }
        }
    }

    /// 跳过结束于本条件的 `\else`/`\or` 时进入该分支。
    ///
    /// 本条件的帧已在栈顶（调用方 skip_ahead 的 target 处）：tex.web
    /// common_ending 遇 `\else` → `if_limit:=fi_code` **留栈等 \fi**——本函数
    /// 转换该帧（Processing + else_seen），不压新帧。
    fn enter_skipped_branch(
        &mut self,
        op: CondOp,
        saved_type: i32,
        saved_branch: i32,
    ) -> Result<()> {
        match op {
            CondOp::Else => {
                // 进入 else 分支：本帧转 Processing（等价 \else 状态机转换）
                self.cur_if_branch = -1;
                if let Some(top) = self.cond_stack.last_mut() {
                    top.state = CondState::Processing;
                    top.else_seen = true;
                }
                Ok(())
            }
            CondOp::Or => {
                // tex.web false 条件跳过（`@<Skip to \else or \fi...@>`）：同层
                // \or 报 "! Extra \or." 并忽略（help: "I'm ignoring this; it
                // doesn't match any \if."），**保持 Skipping** 继续跳到同层
                // \else/\fi——GT 实证 `\iffalse \or BAD \else GOOD \fi` 报错
                // 一次后仍进 else 分支（BAD 不执行）、`\iffalse \or x \fi`
                // 报错后 x 不执行。
                // （\ifcase 帧不经 skip_ahead：case 的 \or 由 step_conditional
                // 的 ors_left 状态机在惰性主循环消费。）
                self.report_error("Extra \\or.");
                Ok(())
            }
            _ => {
                let _ = (saved_type, saved_branch);
                Ok(())
            }
        }
    }

    /// TeX 条件类型码（`\currentiftype` 用）：0=无、1=\if、2=\ifcat、3=\ifnum、
    /// 4=\ifdim、5=\ifodd、6=\ifvmode、7=\ifhmode、8=\ifmmode、9=\ifinner、
    /// 10=\ifvoid、11=\ifhbox、12=\ifvbox、13=\ifx、14=\ifeof、15=\iftrue、
    /// 16=\iffalse、17=\ifcase、18=\ifdefined、19=\ifcsname、20=\iffontchar、
    /// 21=\ifprimitive。
    fn if_type_code(op: CondOp) -> i32 {
        match op {
            CondOp::If => 1,
            CondOp::IfCat => 2,
            CondOp::IfNum => 3,
            CondOp::IfDim => 4,
            CondOp::IfOdd => 5,
            CondOp::IfVMode => 6,
            CondOp::IfHMode => 7,
            CondOp::IfMMode => 8,
            CondOp::IfInner => 9,
            CondOp::IfVoid => 10,
            CondOp::IfHBox => 11,
            CondOp::IfVBox => 12,
            CondOp::IfX => 13,
            CondOp::IfEof => 14,
            CondOp::IfTrue => 15,
            CondOp::IfFalse => 16,
            CondOp::IfCase => 17,
            CondOp::IfDefined => 18,
            CondOp::IfCsname => 19,
            CondOp::IfFontChar => 20,
            CondOp::IfPrimitive => 21,
            // e-TeX（\currentiftype 手册表）：\ifincsname = 22
            CondOp::IfInCsname => 22,
            _ => 0,
        }
    }

    /// 条件类型码 → TeX 显示名（`Incomplete \ifxxx` 消息；tex.web if_type_name 语义）。
    fn if_type_name(code: i32) -> &'static str {
        match code.abs() {
            1 => "\\if",
            2 => "\\ifcat",
            3 => "\\ifnum",
            4 => "\\ifdim",
            5 => "\\ifodd",
            6 => "\\ifvmode",
            7 => "\\ifhmode",
            8 => "\\ifmmode",
            9 => "\\ifinner",
            10 => "\\ifvoid",
            11 => "\\ifhbox",
            12 => "\\ifvbox",
            13 => "\\ifx",
            14 => "\\ifeof",
            15 => "\\iftrue",
            16 => "\\iffalse",
            17 => "\\ifcase",
            18 => "\\ifdefined",
            19 => "\\ifcsname",
            20 => "\\iffontchar",
            21 => "\\ifprimitive",
            22 => "\\ifincsname",
            _ => "\\if",
        }
    }

    /// 评估条件测试（跳过模式下不会被调用）。
    fn evaluate_if(&mut self, op: CondOp) -> Result<bool> {
        match op {
            CondOp::IfTrue => Ok(true),
            CondOp::IfFalse => Ok(false),
            CondOp::If => {
                let (c1, _) = self.get_x_char_operand("\\if")?;
                let (c2, _) = self.get_x_char_operand("\\if")?;
                // tex.web：非字符操作数 cur_chr:=256 哨兵——cs vs cs 恒真、
                // 字符 vs cs 恒假
                Ok(c1 == c2)
            }
            CondOp::IfCat => {
                let (_, k1) = self.get_x_char_operand("\\ifcat")?;
                let (_, k2) = self.get_x_char_operand("\\ifcat")?;
                // tex.web：非字符操作数 cur_cmd:=relax 哨兵——cs vs cs 恒真
                Ok(k1 == k2)
            }
            CondOp::IfX => {
                // tex.web `\ifx` 操作数取 token 用 get_next（不展开）——但
                // `\noexpand` 标记仍须带到比较里（见 ifx_equal 的 NoExpandRelax
                // 臂）：expl3 全族 "宏还是寄存器" 判别
                // `\exp_after:wN \if_meaning:w \exp_not:N #1 #1` 依赖它。
                let (t1, ne1) = self
                    .fetch()?
                    .ok_or_else(|| Error::invalid_input("\\ifx 缺操作数"))?;
                let (t2, ne2) = self
                    .fetch()?
                    .ok_or_else(|| Error::invalid_input("\\ifx 缺操作数"))?;
                if diag_enabled("NTEX_IFX_TRACE") {
                    let n = |t: Token| match t.csid() {
                        Some(id) => {
                            format!(
                                "csid={} {} ({:?})",
                                id,
                                self.intern.name(id),
                                self.eqtb.slot(id)
                            )
                        }
                        None => format!("{t:?}"),
                    };
                    eprintln!("[trace-ifx] ne=({ne1},{ne2}) {} vs {}", n(t1), n(t2));
                }
                let v = self.ifx_equal(t1, ne1, t2, ne2);
                if diag_enabled("NTEX_IFX_TRACE") {
                    eprintln!(
                        "[trace-ifx] verdict={v} unless_pending={}",
                        self.unless_pending
                    );
                }
                Ok(v)
            }
            CondOp::IfNum => {
                let a = self.scan_number()?;
                let rel = self.scan_relation("ifnum")?;
                let b = self.scan_number()?;
                if diag_enabled("NTEX_IFNUM_TRACE") {
                    eprintln!("[trace-ifnum] {a} {rel:?} {b}");
                }
                Ok(compare(a, b, rel))
            }
            CondOp::IfDim => {
                let a = self.scan_dimen()?;
                let rel = self.scan_relation("ifdim")?;
                let b = self.scan_dimen()?;
                if diag_enabled("NTEX_IFNUM_TRACE") {
                    eprintln!("[trace-ifdim] {a} {rel:?} {b}");
                }
                Ok(compare(a, b, rel))
            }
            CondOp::IfOdd => Ok(self.scan_number()? % 2 != 0),
            // e-TeX（M4-5）
            CondOp::IfDefined => {
                let tok = self
                    .fetch()?
                    .ok_or_else(|| Error::invalid_input("\\ifdefined 缺操作数"))?
                    .0;
                match tok.kind() {
                    TokenKind::ControlSeq => {
                        let csid = tok.csid().expect("ControlSeq 必有 csid");
                        let hit = !matches!(self.eqtb.slot(csid), EqSlot::Undefined);
                        if diag_enabled("NTEX_IFX_TRACE") {
                            eprintln!(
                                "[trace-ifdefined] csid={} {} -> {} ({:?})",
                                csid,
                                self.intern.name(csid),
                                hit,
                                self.eqtb.slot(csid)
                            );
                        }
                        Ok(hit)
                    }
                    _ => Ok(false),
                }
            }
            // e-TeX（M4-5）：\ifinner —— 当前模式为内部（数学/受限水平/内层垂直）
            CondOp::IfInner => Ok(self.sink.if_inner()),
            // ETRIP 冲刺：\ifvmode/\ifhmode/\ifmmode —— 当前模式族
            // （TeX 模式码：1=垂直、2=水平、3=数学、4=内层垂直、5=受限水平、6=显示数学）
            CondOp::IfVMode => Ok(matches!(self.sink.mode_code(), 1 | 4)),
            CondOp::IfHMode => Ok(matches!(self.sink.mode_code(), 2 | 5)),
            CondOp::IfMMode => Ok(matches!(self.sink.mode_code(), 3 | 6)),
            // ETRIP 冲刺：\ifeof<流> —— 读流未打开或已由一次失败读关闭时为真。
            // `pos == data.len()` 仍可能只是刚成功交付了最后一行；tex.web
            // read_toks 要到下一次 input_ln 失败后才 `read_open:=closed`。
            CondOp::IfEof => {
                let idx = self.scan_stream_index("\\ifeof", 15)?;
                Ok(self.read_streams.get(idx).map_or(true, |s| s.is_none()))
            }
            // ETRIP 冲刺：\ifvoid/\ifhbox/\ifvbox<寄存器> —— 盒子寄存器种类
            // （sink 查询：0=void、1=hbox、2=vbox）
            CondOp::IfVoid => {
                let idx = self.scan_register_index()?;
                Ok(self.query_sink_ref().box_register_kind(idx) == 0)
            }
            CondOp::IfHBox => {
                let idx = self.scan_register_index()?;
                Ok(self.query_sink_ref().box_register_kind(idx) == 1)
            }
            CondOp::IfVBox => {
                let idx = self.scan_register_index()?;
                Ok(self.query_sink_ref().box_register_kind(idx) == 2)
            }
            // ETRIP 冲刺：\iffontchar<font><char> —— 字体含该字符为真。
            // 参数缺失/非法（如 `\iffontchar \else \fi`）报错恢复取假；
            // 字符码越界（<0 或超该字体上限）报 "! Bad character code." 并取假。
            // 上限按被查字体判定（M9 中文刀 1）：8-bit TFM 字体 255（ETRIP 硬
            // 口径），Unicode 直映字体（OpenType）0x10FFFF。
            CondOp::IfFontChar => {
                let scanned = (|| -> Result<(u32, i64)> {
                    let font = self.scan_font_ident()?;
                    let ch = self.scan_number()?;
                    Ok((font, ch))
                })();
                let (font, ch) = match scanned {
                    Ok(v) => v,
                    Err(_) => {
                        self.report_error("Bad character code.");
                        return Ok(false);
                    }
                };
                let limit = i64::from(self.font_loader.char_code_limit(font));
                if !(0..=limit).contains(&ch) {
                    self.report_error("Bad character code.");
                    return Ok(false);
                }
                Ok(self.font_loader.char_metric(font, ch as u32).is_some())
            }
            CondOp::IfCsname => {
                let name = self.scan_csname()?;
                if diag_enabled("NTEX_IFX_TRACE") {
                    eprintln!("[trace-ifcsname] 探测: {name}");
                }
                Ok(matches!(
                    self.intern.lookup(&name),
                    Some(id) if !matches!(self.eqtb.slot(id), EqSlot::Undefined)
                ))
            }
            // e-TeX（M4-5）：`\ifincsname` —— 仅读 `name_in_progress` 旗标，
            // 无操作数。真值由 scan_csname 进出维持（GT pdftex 1.40.29：csname
            // 扫描内经任意深度宏展开皆真、`\ifcsname` 扫描内真；扫描外与
            // `\endcsname` 之后为假）。
            CondOp::IfInCsname => Ok(self.name_in_progress),
            // e-TeX（M4-5）：\ifprimitive <cs> —— cs 的 eqtb 槽是内建原语
            CondOp::IfPrimitive => {
                let tok = self
                    .fetch()?
                    .ok_or_else(|| Error::invalid_input("\\ifprimitive 缺操作数"))?
                    .0;
                match tok.kind() {
                    TokenKind::ControlSeq => {
                        let csid = tok.csid().expect("ControlSeq 必有 csid");
                        Ok(matches!(self.eqtb.slot(csid), EqSlot::Primitive(_)))
                    }
                    _ => Ok(false),
                }
            }
            CondOp::IfCase | CondOp::Else | CondOp::Fi | CondOp::Or => {
                unreachable!("step_conditional 已分流")
            }
        }
    }

    /// `\ifx`：字符按 (catcode,char)；控制序列按含义（解析别名）。
    /// `\let`/`\futurelet` 得到字符含义的控制序列可与字面字符比较。
    ///
    /// 操作数若带 `\noexpand` 标记（tex.web expand() 的 frozen_dont_expand
    /// 标记被 get_next 读到时，l.7506-7516）：可展开 cs 的含义被替换为
    /// `(relax, no_expand_flag=257)`——[`MeaningKey::NoExpandRelax`]；
    /// 不可展开 cs / 字符 token 含义原样保留（`if cur_cmd>max_command` 才
    /// 替换）。两侧对称：`\ifx\noexpand\A\noexpand\A` 两键同为 NoExpandRelax
    /// → 真。
    fn ifx_equal(&self, t1: Token, ne1: bool, t2: Token, ne2: bool) -> bool {
        if !matches!(t1.kind(), TokenKind::Char | TokenKind::ControlSeq)
            || !matches!(t2.kind(), TokenKind::Char | TokenKind::ControlSeq)
        {
            return false;
        }
        let meaning = |tok: Token, noexpand| match tok.kind() {
            TokenKind::Char => MeaningKey::Char {
                catcode: tok.catcode().expect("字符 token 必有 catcode"),
                charcode: tok.charcode().expect("字符 token 必有 charcode"),
                char_given: false,
            },
            TokenKind::ControlSeq => self.ifx_meaning(tok, noexpand),
            _ => MeaningKey::Undefined,
        };
        meaning(t1, ne1) == meaning(t2, ne2)
    }

    /// 操作数的 `\ifx` 含义键（含 `\noexpand` 替换臂，见 [`Self::ifx_equal`]）。
    fn ifx_meaning(&self, tok: Token, noexpand: bool) -> MeaningKey {
        if noexpand {
            if let Some(csid) = tok.csid() {
                let expandable = match self.eqtb.slot(self.deref_alias_chain(csid)).clone() {
                    EqSlot::Macro(_) => true,
                    // TeX assigns if_test/fi_or_else commands to the expandable
                    // range even though NTex dispatches them through cond_op.
                    EqSlot::Primitive(p) => p.is_expandable() || self.cond_op(tok).is_some(),
                    _ => false,
                };
                if expandable {
                    return MeaningKey::NoExpandRelax;
                }
            }
        }
        self.meaning_key(tok.csid().expect("ControlSeq 必有 csid"))
    }

    /// 控制序列的含义键（沿 Alias 链解析；环检测替代固定跳数上限）。
    fn meaning_key(&self, csid: u32) -> MeaningKey {
        let mut id = csid;
        // A7：别名链可成环（`\let\a\b\let\b\a` 在间接别名模型下 → a↔b 互指）。
        // 无环链长至多 = csid 总数（每个 csid 至多出现一次，有界）；遇环视为
        // 未定义（环无确定含义）。替代此前的 64 跳硬上限（超长链误判）。
        let mut seen: Vec<u32> = Vec::with_capacity(8);
        while let EqSlot::Alias(target) = self.eqtb.slot(id) {
            if seen.contains(&id) {
                return MeaningKey::Undefined;
            }
            seen.push(id);
            id = *target;
        }
        match self.eqtb.slot(id).clone() {
            EqSlot::Undefined => MeaningKey::Undefined,
            EqSlot::Macro(m) => MeaningKey::Macro {
                def: m.value.clone(),
                outer: m.value.outer,
            },
            EqSlot::Primitive(p) => MeaningKey::Primitive(p),
            EqSlot::Char {
                catcode,
                charcode,
                char_given,
            } => MeaningKey::Char {
                catcode,
                charcode,
                char_given,
            },
            EqSlot::Alias(t) => MeaningKey::Alias(t),
            EqSlot::Font(font) => MeaningKey::Font(font),
            EqSlot::Register(k, n) => MeaningKey::Register(k, n),
            EqSlot::Stream(k, n) => MeaningKey::Stream(k, n),
            EqSlot::MathChar(code) => MeaningKey::MathChar(code),
        }
    }

    /// `\if`/`\ifcat` 操作数取 token（tex.web `get_x_token_or_active_char`，
    /// @<Test if two characters match@> 的取数臂）。
    ///
    /// - **get_x_token 展开语义**：宏（非 protected）/可展开原语展开一次后重取；
    ///   未定义 cs 报 "! Undefined control sequence." 当 `\relax`（非字符）返回；
    ///   条件原语推进条件机（step + drain，同 [`Self::scan_relation`] 的臂）。
    /// - `\noexpand` 冻结的 cs 按 tex.web 当 **active char**（cat 13），字符码取
    ///   cs 编号哨兵（256+csid，与真实字符码 0..=255 不相交）。
    /// - 返回 `(字符码, 类码)`；**非字符操作数两者均为 `None`**——tex.web
    ///   cur_cmd:=relax / cur_chr:=256 哨兵：cs vs cs 恒真、字符 vs cs 恒假。
    ///
    /// LaTeX 兼容第十五刀：此前 `\if` 直接取字面 token 且要求两侧都是字符 token、
    /// `\ifcat` 取字面 token——`\if:w #4 \__cs_generate_variant_loop_base:N #2`
    /// （expl3-code.tex l.2861 变体生成循环）右操作数是宏调用，未展开时按
    /// "非字符"判假 → 变体串分析全错 → `invalid-variant`/`Extra \fi` 级联
    /// （expl3 l.3245-3324，见报告 §21.3）。
    fn get_x_char_operand(&mut self, cond: &str) -> Result<(Option<u32>, Option<Catcode>)> {
        loop {
            let Some((tok, noexpand)) = self.fetch()? else {
                return Err(Error::invalid_input(format!(
                    "\\.if 操作数扫描到输入末尾（\\{cond}）"
                )));
            };
            if diag_enabled("NTEX_COND_TRACE") {
                let frames: Vec<String> = self
                    .cond_stack
                    .iter()
                    .map(|f| {
                        format!(
                            "{}{}",
                            if f.is_case { "C" } else { "I" },
                            match f.state {
                                CondState::Processing => "P",
                                CondState::Skipping => "S",
                                CondState::Evaluating => "V",
                            }
                        )
                    })
                    .collect();
                eprintln!(
                    "[op-fetch] line={} tok={tok:?} ne={noexpand} skip={} stack=[{}]",
                    self.current_line_no(),
                    self.is_skipping(),
                    frames.join(" ")
                );
            }
            // 跳过区惰性消费（同 scan_relation）：操作数位置的内层条件被拒分支
            // （`\ifx…\else x\fi`）由本循环吞掉，不得当操作数
            if self.is_skipping() {
                if let Some(op) = self.cond_op(tok) {
                    self.step_conditional(op, tok)?;
                }
                continue;
            }
            if let Some(csid) = tok.csid() {
                // `\noexpand` 冻结位（tex.web no_expand 臂：token 打标记后原样
                // 返回，**不查 eqtb、不报未定义错**——`\noexpand` 对未定义
                // cs/active char 同样合法）。操作数归一（GT pdftex 1.40.29 四例
                // 定案：undefined-active vs undefined-cs=F、defined-active vs
                // undefined-cs=F、undef vs def-active=T、undef-act vs macro=F）：
                //   - active char（定义与否无关）→ catcode 13 参战。tex.web
                //     get_x_token_or_active_char 对 active 区槽位回填
                //     `cur_chr:=cur_cs-active_base` → 字符码+active_char；
                //     latex.ltx l.1398 `\ifcat\noexpand~\noexpand#1` robust
                //     分派判别式（`\declare@robustcommand` 选 auxi/auxiii）靠
                //     它在 `~` 尚未定义时判 F（cs 臂 16）——此前 undefined 臂
                //     先执行，报 `\~`/`#1` 两条 Undefined 且两侧都落 relax
                //     哨兵 → 判 T → 全体 `\DeclareRobustCommand` 产物走 active
                //     char 的 auxi 误路（若incsname 体、`foo␣` 星形 csname 缺失
                //     → NFSS 定义群 80 条静默丢失）。
                //   - 带字符含义的 \let 别名 → 原字符；其余真名 cs →
                //     relax/256 哨兵（下方 `(None, None)`）。
                if noexpand {
                    if tok.is_active() {
                        let chr = self
                            .intern
                            .name(csid)
                            .chars()
                            .next()
                            .map(|c| c as u32)
                            .unwrap_or(256);
                        return Ok((Some(chr), Some(Catcode::Active)));
                    }
                    // \noexpand only freezes expandable meanings. A control
                    // sequence let to a character (notably expl3's
                    // \c_space_token) still supplies that character to \if
                    // and \ifcat. Treating it as the relax/256 sentinel makes
                    // \if\noexpand\c_space_token\noexpand\some_macro true.
                    if let Some(EqSlot::Char {
                        catcode,
                        charcode,
                        char_given: false,
                    }) = self.resolve_slot(csid)
                    {
                        return Ok((Some(charcode), Some(catcode)));
                    }
                    return Ok((None, None));
                }
                let expandable = match self.eqtb.slot(csid).clone() {
                    EqSlot::Undefined => {
                        let _ = self.sink.write16(format!(
                            "! Undefined control sequence.\n\\{}\n",
                            self.resolve_cs_name(csid)
                        ));
                        // tex.web get_x_token 错误恢复：当 \relax → 非字符
                        return Ok((None, None));
                    }
                    // \if/\ifcat 操作数由 get_x_token 取得；protected 宏只在
                    // \edef/\write 的 token-list 吸收循环中不展开。
                    EqSlot::Macro(_) => true,
                    EqSlot::Primitive(p) if p.is_expandable() => true,
                    _ => false,
                };
                if expandable && !noexpand {
                    let mut expansion = Vec::new();
                    self.expand_once((tok, false), &mut expansion)?;
                    if !expansion.is_empty() {
                        self.push_frame(InputFrame::TokenList {
                            items: Arc::from(expansion),
                            pos: 0,
                        });
                    }
                    continue;
                }
                // LaTeX 兼容第十六刀回归收敛（§22）：字符/类型操作数位的条件
                // token 分两类处置——
                //
                // 1. `\else`/`\fi`/`\or`（fi_or_else 族）**必须**进条件机：
                //    tex.web get_x_token 对 fi_or_else 走 expand →
                //    @<Terminate the current conditional and skip to \fi@>，
                //    本条件（栈顶 Evaluating）未决时 insert_relax——TRIP l.313
                //    `\if\the\badness\fi\message{…}` 的 `\fi` 在本 `\if`
                //    操作数位到来，靠此门回退 + frozen `\relax` 收口本条件；
                //    4f45101 曾连同嵌套 `\if*` 一起路由（d672423 臂），TRIP
                //    三个 if_operand 测试与 l.313 均锁此行为。
                // 2. 嵌套 `\if*`（if_test 族）**就地求值**（tex.web get_x_token →
                //    expand → conditional）：操作数位遇 `\if*`，TeX 完整求值该内层
                //    条件——其帧自带收口（`\else`/`\fi` 由它自己配对），被弃分支
                //    就地排空（drain_open_skip），只让选中分支文本落入操作数扫描。
                //    §22.3 曾按"数据哨兵"裁决（d672423 求值致 csname 机器失配），
                //    该裁决的实害并非求值本身，而是**求值后帧不收口**：内层
                //    `\if*` 不进条件机 → 其 `\else:`/`\fi:` 落到外层条件——
                //    `\else` 错配外层（提前终止外层跳过）、`\fi` 把外层帧弹掉
                //    （expl3 变体机器 `\if:w 0 <A><C>0 …\else:<invalid>\fi:` 的
                //    A/C 测试链即此形态：`\if:w N #4 \else:\if:w n #4 \else:1\fi:
                //    \fi:` 数据哨兵化后外层被 A 链的 `\fi:` 收口 → C 链/`0`/
                //    `\special` 全部落到顶层裸执行 → Extra \else/\fi 级联 +
                //    invalid-variant 误触发，expl3-code l.3245-3395 每个变体
                //    调用 7 错，latex.ltx l.10298 输入栈超限，§23-§24）。
                //    §22.3 的 V1 残差（真 TeX 出 "X T"）随之翻正：求值语义。
                //    别名链（`\if:w` = `\tex_let:D \if:w \if`）须解到原语——
                //    cond_op 只认 Primitive 槽，不解析 Alias。
                if !noexpand {
                    let mut walk = csid;
                    let op = loop {
                        match self.eqtb.slot(walk) {
                            EqSlot::Primitive(p) => break CondOp::from_prim(*p),
                            EqSlot::Alias(t) => walk = *t,
                            _ => break None,
                        }
                    };
                    if let Some(op) = op {
                        if matches!(op, CondOp::Fi | CondOp::Else | CondOp::Or) {
                            self.step_conditional(op, tok)?;
                            continue;
                        }
                        // if_test 族：就地求值 + 被弃分支排空（同 expr.rs
                        // `\expandafter` 臂的 step + drain 组合——Else/Or 的
                        // 帧是**外层**的，drain 目标下移一层）。
                        let before = self.cond_stack.len();
                        self.step_conditional(op, tok)?;
                        if !matches!(op, CondOp::Fi) {
                            let depth = if matches!(op, CondOp::Else | CondOp::Or) {
                                before.saturating_sub(1)
                            } else {
                                before
                            };
                            self.drain_open_skip(depth)?;
                        }
                        continue;
                    }
                }
                if noexpand {
                    // tex.web L9816-9826（get_x_token_or_active_char + "非字符"
                    // 归一）：`\noexpand` 标记只在操作数是 **active char** 时回填
                    // 字符码——`cur_chr:=cur_tok-cs_token_flag-active_base`，
                    // active char 的 eqtb 槽在区 1（cur_cs=active_base+charcode）
                    // 所以正好还原 charcode；真 cs 的槽在 single/hash 区
                    // （cur_cs≥257）→ cur_chr≥256，落 `(cur_cmd>active_char) or
                    // (cur_chr>255)` 的"非字符"臂 → relax/256 哨兵。故
                    //   `\if_catcode:w \scan_stop: \exp_not:N \s__fp_expr_mark`
                    // 两侧都是"非字符"（m=cur_cmd=relax）→ **真**
                    // （expl3-code L17577 `\__fp_parse_infix:NN` 靠它把表达式
                    // 终结符 `\s__fp_expr_mark` 判进终止臂；此前把 noexpand cs
                    // 当 cat-13 字符 → 终结符漏判 → `` `#2 `` 对多字符 cs 报
                    // "Improper alphabetic constant" → fp 表达式解析 8682 错）。
                    // 第十五刀的 `256+csid`/cat-13 臆测证伪。（active char 走
                    // 本函数顶部的 noexpand 臂回填字符码+cat13——它们是带
                    // CS_ACTIVE_FLAG 的 ControlSeq token，见 input.rs Catcode::
                    // Active 生成位；「Char token 自然命中」的旧注解与表示层
                    // 不符，第十二刀更正。）
                    return Ok((None, None));
                }
                // 不可展开 cs（\relax、\hbox、寄存器 …）→ 非字符；但 `\let` 到
                // 字符的 cs（`\bgroup`=`{`、`\egroup`=`}`）按 tex.web get_x_token
                // 语义呈现其**字符含义**：cs token 的 cur_cmd/cur_chr 即 eq_type/
                // equiv（`\let\bgroup={` → cur_cmd=1/begin_group），`\ifcat` 把它
                // 当 cat-1 字符参战。plain.tex `\fo@t` = `\ifcat\bgroup\noexpand
                // \next`（`\vfootnote` 分派脚注文本带不带花括号）靠「cat-1 vs
                // noexpand 冻结哨兵（非字符）」判假；此前一刀切 (None,None) 使
                // `\bgroup` 与哨兵同落 None==None → 判真 → 误入 `\f@@t` 分支，
                // `\@foot` 的 `\egroup` 永不执行 → `\vfootnote` 组泄漏、整篇无页
                // （刀B 根因2）。`\if` 的字符码比较同理受益（`\if\bgroup{` 判真）。
                //
                // 排除 cat12：`\chardef` 在 NTex 槽模型里硬编码 Catcode::Other
                // （primitive_toks_state，eqtb 混装遗留），而 tex.web chardef'd cs
                // 的 eq_type=char_given（命令码，非 letter/other_char）——`\if\gB B`
                // 判假（pdfTeX GT th8 探针 2026-09-15 钉死，chardef_texweb_
                // semantics 测试锁）。`\let\cs=.`（let-to-other）暂时同待遇，
                // 与 chardef 在槽内不可分（第二十七轮遗留）。
                if let Some(EqSlot::Char {
                    catcode,
                    charcode,
                    char_given: false,
                }) = self.resolve_slot(csid)
                {
                    return Ok((Some(charcode), Some(catcode)));
                }
                return Ok((None, None));
            }
            if tok.kind() == TokenKind::MacroParam {
                return Ok((Some(b'#' as u32), Some(Catcode::Parameter)));
            }
            return Ok((tok.charcode(), tok.catcode()));
        }
    }

    /// 关系符扫描（tex.web @<Test relation between integers or dimensions@> 取
    /// token 用的是 `repeat get_x_token until cur_cmd<>spacer`）：**关系符位置的
    /// 可展开 filler 先展开再判 `<`/`=`/`>`**。
    ///
    /// LaTeX 兼容第十刀：此前直接取字面 token，`\def\z{=}\ifnum0\z 0` 中 `\z`
    /// 不展开 → "Missing = inserted"、`\z` 放回后 `=` 落到右操作数被当垃圾，
    /// `0 T` 泄漏为排版文本。expl3-code.tex L193-206 引擎门闩
    /// `\ifnum0%\expandafter\ifx…=0`（§15.5）同根因——关系符位置是一整段
    /// 可展开探测链（`\expandafter`+嵌套 `\ifx`）。与第七/八刀（scan_number
    /// 数字循环的展开/条件聚合）同族、位置不同，此处按 tex.web 另有
    /// `\if*`/`\else`/`\fi` 条件机推进（step + drain）与未定义 cs 报错当
    /// relax 两臂。
    ///
    /// `\relax`/寄存器/字符等不可展开项落"非关系符"臂放回（tex.web
    /// back_error；TRIP L390 `\ifdim72p\iftrue` 的直写关系符形式不受影响）。
    fn scan_relation(&mut self, cond: &str) -> Result<Relation> {
        loop {
            self.skip_spaces()?;
            let Some((tok, noexpand)) = self.fetch()? else {
                // TeX scan_relation：输入耗尽 → 按 = 恢复
                let _ = self.sink.write16(format!(
                    "! Missing = inserted for \\{cond}.\n\
                     I was expecting to see `<', `=', or `>'. Didn't.\n"
                ));
                return Ok(Relation::Eq);
            };
            // get_x_token 展开语义（同 scan_number 符号循环）：宏（非
            // protected）/可展开原语展开后重取；未定义 cs 报错当 \relax 继续循环
            // （tex.web get_x_token 错误恢复）。`\noexpand` 冻结的 token 不展开。
            //
            // 跳过区惰性消费（同 scan_number 数字循环的 is_skipping 臂）：关系符
            // 位置的内层条件被拒分支（`\ifx…\else 1\fi` 的 `1\fi`）由本循环吞掉，
            // 不得当关系符/右操作数——否则 `\else` 翻 Skipping 后 `1` 报
            // "Missing ="、`\fi` 被右操作数数字循环吞掉（b 取 0 而非 1）。
            if self.is_skipping() {
                if let Some(op) = self.cond_op(tok) {
                    self.step_conditional(op, tok)?;
                }
                continue;
            }
            if let Some(csid) = tok.csid() {
                let expandable = match self.eqtb.slot(csid).clone() {
                    EqSlot::Undefined => {
                        let _ = self.sink.write16(format!(
                            "! Undefined control sequence.\n\\{}\n",
                            self.resolve_cs_name(csid)
                        ));
                        true
                    }
                    // 关系符位置同属 get_x_token，不能继承外层 \edef 的
                    // protected 抑制门。
                    EqSlot::Macro(_) => true,
                    EqSlot::Primitive(p) if p.is_expandable() => true,
                    _ => false,
                };
                if expandable && !noexpand {
                    let mut expansion = Vec::new();
                    self.expand_once((tok, false), &mut expansion)?;
                    if !expansion.is_empty() {
                        self.push_frame(InputFrame::TokenList {
                            items: Arc::from(expansion),
                            pos: 0,
                        });
                    }
                    continue;
                }
            }
            // 条件原语：get_x_token 求值语义。tex.web 关系符取 token 的
            // `repeat get_x_token until cur_cmd<>spacer` 对 if_test **与**
            // fi_or_else 都走 expand（max_command<cur_cmd<call）——`\ifx…\relax
            // \else 1\fi=0` 中 `\else` 不落"非关系符"臂，而是翻转分支帧后跳到
            // \fi 弹帧（tex.web @<Terminate the current conditional…@>）。故此处
            // 与 expr.rs \expandafter 臂同款：step_conditional + drain_open_skip。
            // 注意不可用 maybe_eval_cond（数字扫描版刻意对 \fi/\else/\or 返回
            // false 放回外层——TRIP L82 十六进制循环的 \fi 属外层未决条件），
            // 关系符位是展开位置、语义就是 get_x_token 本身。
            if let Some(op) = self.cond_op(tok) {
                let before = self.cond_stack.len();
                self.step_conditional(op, tok)?;
                if !matches!(op, CondOp::Fi) {
                    let depth = if matches!(op, CondOp::Else | CondOp::Or) {
                        before.saturating_sub(1)
                    } else {
                        before
                    };
                    self.drain_open_skip(depth)?;
                }
                continue;
            }
            match tok.charcode() {
                Some(c) if c == b'<' as u32 => return Ok(Relation::Lt),
                Some(c) if c == b'=' as u32 => return Ok(Relation::Eq),
                Some(c) if c == b'>' as u32 => return Ok(Relation::Gt),
                _ => {
                    // 非关系符 → "Missing = inserted for \<cond>"，token 放回、
                    // 关系按 = 恢复（tex.web back_error）
                    let name = tok
                        .csid()
                        .map(|id| self.resolve_cs_name(id).to_string())
                        .unwrap_or_else(|| format!("{:?}", tok));
                    let _ = self.sink.write16(format!(
                        "! Missing = inserted for \\{cond}.\n\
                         <to be read again>\n                   {name}\n\
                         I was expecting to see `<', `=', or `>'. Didn't.\n"
                    ));
                    self.unread(tok);
                    return Ok(Relation::Eq);
                }
            }
        }
    }
}
