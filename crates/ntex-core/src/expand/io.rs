impl Expander {
    // ---------- M3 收尾（RFC-3）：VFS 副作用原语 ----------

    /// `\input<file>`：读文件内容推入 `Source` 输入帧（支持嵌套）。
    ///
    /// 缺文件走 tex.web `prompt_file_name`（s="input file name"）的致命分支：
    /// `! I can't find file \`x'.` + show_context（e=".tex"）+ "Please type another
    /// input file name"，随后 `interaction < scroll_mode` → `fatal_error`。
    /// 引擎无交互层（无法交互询问替代文件名），一律按致命分支：报错进转录，
    /// `run()` 返回 `Err` 终止（`\@input`/`\IfFileExists` 类守卫探测走 `\openin`，
    /// 不经此处，见 latex.ltx L9889）。
    fn exec_input(&mut self) -> Result<()> {
        let name = self.scan_file_name()?;
        let mut content = self
            .vfs
            .read(&name)
            .map_err(|e| Error::io("VFS 读取", &name, e))?;
        if content.is_none() {
            let alt = format!("{name}.tex");
            content = self
                .vfs
                .read(&alt)
                .map_err(|e| Error::io("VFS 读取", &alt, e))?;
        }
        match content {
            Some(bytes) => {
                // 刀 N：force_eof 已置位（\endinput 在**文件名扫描内**展开，
                // tex.web L7825 get_x_token 展开区间）→ 本文件「只读首行即关」
                // （tex.web：首行 start_input 读入，行尾取下一行时 `)` 关闭）。
                // 实施在**本帧**：字节真剪到首行行尾 + eof_mark 同点——真剪防
                // InSpace 跨行续扫把第二行 token 带出去（旧 \endinput 实现同款
                // 手段，见 tests.rs endinput_stops_at_line_end_even_from_macro_frame
                // 的现场）；eof_mark 走既有弹帧臂（\everyeof 注入统一）。弹帧时
                // fetch 的 eof_mark 臂熄灭旗标，主文件（TRIP trip.tex）幸存。
                let starts = crate::input::line_starts(&bytes);
                let (bytes, mark) = if self.force_eof {
                    let cut = (starts
                        .get(1)
                        .copied()
                        .unwrap_or(bytes.len() as u32)
                        .min(bytes.len() as u32)) as usize;
                    (Arc::from(&bytes[..cut]) as Arc<[u8]>, Some(cut))
                } else {
                    (Arc::from(bytes) as Arc<[u8]>, None)
                };
                let line_starts = Arc::from(crate::input::line_starts(&bytes));
                self.push_frame(InputFrame::Source {
                    line_starts,
                    bytes,
                    pos: 0,
                    state: ScanState::LineStart,
                    eof_mark: mark,
                });
                Ok(())
            }
            None => {
                self.write_error_help_no_read_again(
                    &format!("I can't find file `{name}'."),
                    "Please type another input file name\n",
                );
                self.sink.write16("! Emergency stop.".to_string())?;
                self.sink
                    .write16("*** (job aborted, file error in nonstop mode)".to_string())?;
                Err(Error::invalid_input(format!("找不到文件：{name}")))
            }
        }
    }

    /// 扫描文件名：`{...}` 或连续 cat 11/12 字符（空格终止）。
    fn scan_file_name(&mut self) -> Result<String> {
        // tex.web scan_file_name L10209：`name_in_progress:=true` … 循环出口
        // `name_in_progress:=false`。more_name 的 input/endinput 展开臂（刀 N）
        // 据此区分「文件名扫描内的 `\input` → insert_relax」与「展开位的
        // `\input` → 真开文件」（exec_expandafter 刀 N 臂）。save/restore 型：
        // 嵌套文件名扫描（`\input a\expandafter…` 链）的内层出口不得清掉外层
        // 旗标——与 scan_csname 的 `name_in_progress` 同款守卫，但是**两个独立
        // 旗标**（域不同：文件名 vs csname）。
        let saved = std::mem::replace(&mut self.file_name_in_progress, true);
        let r = self.scan_file_name_body();
        self.file_name_in_progress = saved;
        r
    }

    fn scan_file_name_body(&mut self) -> Result<String> {
        self.skip_name_leading_blanks()?;
        let first = self
            .fetch()?
            .ok_or_else(|| Error::invalid_input("扫描到输入末尾"))?
            .0;
        let mut name = String::new();
        if first.catcode() == Some(Catcode::BeginGroup) {
            // {file}：组内**与 more_name 同语义**——tex.web scan_file_name 的
            // 循环顶就是 get_x_token（L10210），宏在名字里展开；旧实现裸收
            // token，`\IfFileExists{\Gin@base#1}`（graphics.sty \Gin@getbase）
            // 的 `\Gin@base` 以 cs 身份撞进收集臂 → 「文件名含非法 token」。
            // 空格照旧入名（组内名允许带空格）；引号态关闭（fresh `false`）。
            let mut quoted = false;
            loop {
                if !self.more_name(&mut name, &mut quoted, true)? {
                    // } 终止（正常出口）或 EOF（组未闭合，视为名字到头）
                    break;
                }
            }
        } else {
            self.unread(first);
            // 第二十刀（latex.ltx l.22832 `\@@input\@filef@und`）：引号剥离
            // 必须活在 more_name 的 token 循环里，而不是只在首 token 判一次。
            // LaTeX 内核把找到的文件名存成**带引号+尾空格**的 `"name" ` 形态
            // （ltfiles.dtx `\edef\@filef@und{"\@filef@und" }`，web2c/pdftex
            // 引号文件名扩展，`\openin\@inputcheck"#1" ` 同款）——首 token 是
            // cs `\@filef@und`，引号在**展开之后**才进流。旧实现只在首 token
            // 判 `"`，展开后出现的引号被 more_name 当 cat12 字符收进名字 →
            // 「找不到文件：""latex2e-…ltx""」。pdftex GT（/tmp/k20q/qprobe.tex
            // 三案）实证：`\input "q2" `、宏展开后 `"q2" `、带路径引号全部
            // 剥壳。语义：`"`（cat11/12）在名字扫描里 toggle 引号态不入名；
            // 引号态内空格收进名字，非引号态空格照旧终止。
            let mut quoted = false;
            while self.more_name(&mut name, &mut quoted, false)? {}
        }
        if name.is_empty() {

            return Err(Error::invalid_input("缺少文件名"));
        }
        Ok(name)
    }

    /// 名字流主循环的一步（tex.web `more_name`：**文件名与 `\font` 字体名共用**
    /// ——tex.web 两处扫描同走 get_x_token + more_name 循环，此处合并为一）。
    ///
    /// 每步取一个 token：
    /// - 条件原语在名字扫描内**就地求值**（tex.web scan_file_name L10210 的循环
    ///   逐 token 走 `get_x_token`：if_test/fi_or_else 的 cur_cmd=105/106 落在
    ///   `>max_command` 且 `<call` 区间 → expand，真支字符收进名字、假支就地
    ///   跳过）。缺此臂时条件 token 落入 catcode 匹配臂按"非字符"退栈 → 名字
    ///   收成空串（"缺少文件名/字体名"致命）。真现场：expl3-code l.3347
    ///   `\__quark_if_empty_if:o` 展开成**不闭合的** `\if_meaning:w \q_nil …
    ///   \q_nil` 留在流里；`\ior_open:Nn` → `\openin` 的名字流里
    ///   `\__file_quark_if_nil:nTF`（l.12628 起的引号机）即此形态，
    ///   UnicodeData.txt/CaseFolding.txt 载入全部经由它。语义与 scan_csname 臂
    ///   同款：step_conditional + drain_open_skip（展开位置，get_x_token 本身）。
    /// - `\jobname`：展开为作业名（TeX 名字扫描展开 \jobname）。
    /// - 可展开项（\romannumeral/\number/\the/宏）：TeX get_x_token 语义——
    ///   展开后重新收集（TRIP L94 `\openout10=tr\romannumeral1 \gobble\newcs
    ///   pos` → 流名 "tripos"：\romannumeral1→"i"、\gobble 吞 \newcs、pos 收集）。
    /// - cat 11/12 → 收集；其他非空格 catcode 也按字符值收集：tex.web 判据是
    //    `if (cur_cmd>other_char)or(cur_chr>255) then back_input; goto done`——
    ///   即只有 cat 13..=15 才是「命令」，故下标 `_`(cat 8)、上标 `^`(cat 7)、
    ///   参数 `#`(cat 6) 等**都算名字字符**。
    //    ⚠ 实测缺此分支的后果：路径含 `_` 时文件名被截断（`/tmp/lvt-u_u/x` →
    //    只扫到 `/tmp/lvt-u`）→ `! 非法输入：找不到文件`。在 l3kernel 测试里
    //    表现为**随机的假 CRASH**（tempfile.mkdtemp 随机生成含 `_` 的目录名，
    //    同一用例时通时不通），曾误导定位多轮（2026-09-11）。
    /// - 空格（**字符码 32**）→ 终止：token **消费不回退**、返回 false。判据取
    ///   tex.web `more_name(c)` 的 `if c=" "`——**与 catcode 无关**（cat-10/11/12
    ///   空格一律终止，见下方判据处的真现场说明）；循环顶 `get_x_token` 先于
    ///   `more_name`（tex.web L10210-10214），`goto done` 无 back_input。终止后
    ///   `scan_keyword` 直接看到下一个 token，`at`/`scaled` 照常识别（真 TeX 对
    ///   拍：cat-12 空格现场 `at` 仍命中，但字号数字前若还有 cat-12 空格则
    ///   scan_int 报零 → "Improper `at' size (0.0pt), replaced by 10pt"）。
    ///   pdfTeX GT（/tmp/fp11/gt15.tex）：宏展开产出的空格同样终止 `\font` 名字
    ///   （P4 `cmr\blank 10` → 名字 "cmr"）。引号态（pdftex `"a b.tex"`）内空格
    ///   例外，仍入名。
    ///
    /// 返回 false = 名字终止（终止 token 已消费，非字符 token 例外：back_input）。
    ///
    /// `quoted`：pdftex 引号文件名状态（跨 token 循环持有，见 scan_file_name
    /// 第二十刀注）；字体名扫描无引号诉求，传 `&mut false` 即关闭。
    ///
    /// `in_group`：花括号包名的组内模式——`} ` 终止并消费、空格照旧入名
    ///（LaTeX 宏层剥花括号后 TeX 原语其实见不到组；NTex 里 `\IfFileExists
    /// {\Gin@base#1}` 一族的参数 token 会直达 `\openin`，组内同样走
    /// get_x_token 展开，`\Gin@base` 这类宏必须在名字里展开成字符）。
    fn more_name(
        &mut self,
        name: &mut String,
        quoted: &mut bool,
        in_group: bool,
    ) -> Result<bool> {
        let Some((t, _)) = self.fetch()? else {
            return Ok(false);
        };
        if in_group && t.catcode() == Some(Catcode::EndGroup) {
            return Ok(false); // }：终止且消费
        }
        if let Some(op) = self.cond_op(t) {
            // GT（pdfTeX -ini 实证）：名字扫描的 get_x_token 对条件原语**就地求值**——
            // \\font\\a=cmr10\\ifx\\a\\a yes 的真支 "yes" 会收进名字（\\a=nullfont）。
            // 条件机器在名字扫描上下文内正常工作（scan_file_name L10210）。
            // 但 l3kernel quark 惯用法（\\__file_quark_if_nil:nTF 展开成不闭合
            // \\if_meaning:w \\q_nil…\\q_nil 对）在名字流内每次展开都再入条件机、
            // 参数里的嵌套 quark 再生条件——实测 cond_stack 无限加深直至 OOM。
            // 深过 64 层即判定展开循环：终止名字（token 放回，错误恢复报
            // 「缺少文件名」由上层兜住，作业继续）。
            if self.cond_stack.len() > 64 {
                self.unread(t);
                return Ok(false);
            }
            let before = self.cond_stack.len();
            self.step_conditional(op, t)?;
            if !matches!(op, CondOp::Fi) {
                let depth = if matches!(op, CondOp::Else | CondOp::Or) {
                    before.saturating_sub(1)
                } else {
                    before
                };
                self.drain_open_skip(depth)?;
            }
            return Ok(true);
        }
        if let Some(csid) = t.csid() {
            // 刀 N：名字扫描循环顶 get_x_token 对 input/endinput 同样展开
            // （tex.web L7825：input=104 落 (max_command,call)=(100,111) 展开区间）
            // - `\endinput`：就地展开 → force_eof:=true（全局一次性旗标，见
            //   exec_endinput），展开产物为空 → 继续收集下一 token。TRIP l.424
            //   `\input tripos\endinput\input` 的 GT trace `{\endinput}` 先于
            //   `(tripos.tex` 打开标记即此——旗标要在文件入栈**前**置位。
            // - `\input`：tex.web expand 的 input 分支见 name_in_progress 已置位
            //   （scan_file_name L10209）→ insert_relax（L7815）：`\input` token
            //   **原样回流** + frozen `\relax` 前插。扫描看到 `\relax`（relax 的
            //   cur_chr=256>255，非名字字符）回退终止名字；`\input` 幸存到后面，
            //   待 `\let\input\die` 生效后以 undefined cs 报错（GT
            //   `! Undefined control sequence. <recently read> \input`——
            //   **不开文件**，别名后无文件名扫描）。
            // 别名链须解引用：trip.tex l.419 的 `\let\input\die` 在**两阶段中
            // 的后段**才生效，而 l.424 现场里 `\input` 可能已被更早的 `\let`
            // 别名到别处（语义 = 最终含义，与 expand_once 的别名臂一致）。
            if self.file_name_in_progress {
                let mut id = csid;
                let mut hops = 0;
                while let EqSlot::Alias(next) = self.eqtb.slot(id) {
                    id = *next;
                    hops += 1;
                    if hops > 64 {
                        break;
                    }
                }
                match self.eqtb.slot(id).clone() {
                    EqSlot::Primitive(Primitive::EndInput) => {
                        // 级别 2（\tracingcommands2）：展开入口追踪（GT `{\endinput}`）
                        if self.params.misc[3] >= 2 {
                            self.trace_token_now(t);
                        }
                        self.exec_endinput()?;
                        return Ok(true); // 展开产物为空，继续收集
                    }
                    EqSlot::Primitive(Primitive::Input) => {
                        if self.params.misc[3] >= 2 {
                            self.trace_token_now(t);
                        }
                        // insert_relax：unread 后进先出——先放 `\input` 再放
                        // `\relax`，流序 = [\relax, \input]（tex.web back_input
                        // 同序）。返回 false = 名字终止（`\relax` 交由后续执行位
                        // 消费，`\input` 待别名生效后报错）。
                        self.unread(t);
                        let relax = self.intern.intern("relax");
                        self.unread(Token::control_sequence(relax));
                        return Ok(false);
                    }
                    _ => {}
                }
            }
            if self.eqtb.slot(csid) == &EqSlot::Primitive(Primitive::JobName) {
                // 名字扫描里的 `\jobname` 必须用当前作业名（tex.web scan_file_name
                // 循环顶 get_x_token 会展开 `\jobname`，与普通展开上下文同值）。
                // 旧实现硬编码 "texput"：LaTeX `\begin{document}` 的
                // `\immediate\openout\@mainaux\jobname.aux` 由此开成 texput.aux，
                // 而 aux **读**侧（`\InputIfFileExists{\jobname.aux}` 经普通展开）
                // 拿的是真名 → 写读两路文件名错位，`\newlabel` 永远读不回，
                // 正文 `\ref` 全数落 `??`（transformer-standalone 16 处 Figure/Table 引用）。
                name.push_str(&self.job_name);
                return Ok(true);
            }
            let slot = self.eqtb.slot(csid).clone();
            let expandable = match &slot {
                EqSlot::Macro(_) => true,
                EqSlot::Primitive(p) => p.is_expandable(),
                _ => false,
            };
            if expandable {
                // 级别 2（\tracingcommands2）：tex.web expand() 开头
                // `if tracing_commands>1 then show_cur_cmd_chr`——展开入口也追踪。
                // 原语（\romannumeral 等）追踪；宏（\gobble 吞参数）参考不追踪
                //（TRIP L94 无 {\gobble}）。
                if self.params.misc[3] >= 2 && !matches!(slot, EqSlot::Macro(_)) {
                    self.trace_token_now(t);
                }
                self.trace_suppress += 1;
                let mut expansion = Vec::new();
                let r = self.expand_once((t, false), &mut expansion);
                let no_progress = expansion.len() == 1 && expansion[0].0 == t;
                let r = r.and_then(|_| {
                    if no_progress {
                        // expand_once 不识别（\romannumeral 等）：exec 发射
                        //（压帧）后重新收集
                        match slot {
                            EqSlot::Primitive(p) => self.exec_primitive(p),
                            _ => Ok(()),
                        }
                    } else {
                        Ok(())
                    }
                });
                self.trace_suppress -= 1;
                r?;
                if !expansion.is_empty() && !no_progress {
                    let items: Vec<(Token, bool)> = expansion;
                    self.push_frame(InputFrame::TokenList {
                        items: Arc::from(items),
                        pos: 0,
                    });
                }
                return Ok(true); // 展开结果压帧，重新 fetch 收集
            }
        }
        // tex.web 的空格判据是**字符码 32**（`more_name(c)` 里 `if c=" " then …`），
        // **与 catcode 无关**：cat-10/11/12 空格一律终止名字。修前实测反例：
        //   \catcode`\ =12 \font\a=cmr10 b\end → 名字 "cmr10 b"（吞掉空格与 b）
        //   \catcode`\ =12 \input nosuchfile tex → 文件名 "nosuchfile tex"
        // 真现场：NFSS 的 `\external@font` 是 `\edef …\mandatory@arg\space at\the\@tempdimb`
        // （latex.ltx L13005）拼出来的，其空格进名字扫描时以 cat-12 出现 →
        // 名字被污染成 "cmr12 at 14.39999pt" → 查 TFM 失败 → 回落 nullfont，
        // 于是 LaTeX 的 `\large`/`\Large` 与 12pt 字号族整条路径排不出页。
        // pdftex 三案对拍（2026-09-18 /tmp/ntex-repro/{at12,qt,qt2}.tex）定谳：
        // ① cat-12 空格终止名字且**消费不回退**（循环顶 get_x_token 先于
        //    more_name，tex.web L10213 `goto done` 无 back_input）——终止后
        //    `at` 照常被 scan_keyword 识别（字号数字前的 cat-12 空格令
        //    scan_int 报零 → "Improper `at' size (0.0pt), replaced by 10pt"）；
        // ② cat-10 空格终止且**放回**（`\input"q t" A` 的 box 含 glue——终止
        //    空格留在流里，见 tests_io_write::quoted_file_name_is_unquoted）；
        // ③ 引号是纯开关，闭引号不终止（`\input"q"A` → 名字 "qA}"）。
        // 故：非 cat-10 的字符 32 在此终止并消费；cat-10 空格落回下方 `_` 臂
        // （放回，既有锁不变）；引号态内空格入名，以 `!*quoted` 豁免。
        if !*quoted
            && !in_group
            && t.charcode() == Some(32)
            && t.catcode() != Some(Catcode::Space)
        {
            return Ok(false);
        }
        match t.catcode() {
            Some(Catcode::Letter) | Some(Catcode::Other) => {
                // pdftex 引号文件名：`"` toggle 引号态、自身不入名（texmfmp
                // pdftex_scan_file_name；GT /tmp/k20q/qprobe.tex 三案剥壳）
                if t.charcode() == Some(34) {
                    *quoted = !*quoted;
                    return Ok(true);
                }
                let ch = t
                    .charcode()
                    .and_then(char::from_u32)
                    .ok_or_else(|| Error::invalid_input("名字含非法字符"))?;
                name.push(ch);
            }
            Some(Catcode::Space) if *quoted || in_group => {
                // 引号态内空格入名（"a b.tex" 带空格名）；非引号态的空格
                // 已在上面按字符码拦截
                name.push(' ');
            }
            Some(c) if !matches!(c, Catcode::Space) => {
                let ch = t
                    .charcode()
                    .and_then(char::from_u32)
                    .ok_or_else(|| Error::invalid_input("名字含非法字符"))?;
                name.push(ch);
            }
            _ => {
                self.unread(t);
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// 扫描流号（0..=max）；越界报 "! Bad number (n)." 并钳制（负数 → 0，
    /// 过大 → max），TeX 错误恢复语义（trip.tex L94 `\openout-'78terminal`
    /// → -7 → 钳 0，文件名 "8terminal"）。
    fn scan_stream_index(&mut self, _what: &str, max: i64) -> Result<usize> {
        let n = self.scan_number()?;
        if !(0..=max).contains(&n) {
            // TeX error() + show_context：`! 消息` + <to be read again> + l.N 两行
            //（TRIP L94 `\openout-'78` 的 Bad number 恢复段逐字对齐）
            self.write_error(&format!("Bad number ({n})."));
            let _ = self.sink.write16(format!(
                "Since I expected to read a number between 0 and {max},\n\
                 I changed this one to zero.\n"
            ));
            return Ok(if n < 0 { 0 } else { max as usize });
        }
        Ok(n as usize)
    }

    /// `\read`/`\readline` 对「未打开/已关闭」读流的致命臂（第十八刀，逐字
    /// 对齐 pdfTeX GT）：tex.web read_toks 对 closed 流走交互式终端输入，
    /// nonstop/batch 模式禁止交互输入 → fatal_error。web2c 转录三行（TinyTeX
    /// pdftex 实测顺序）：`! Emergency stop.` / `<read 15> ` / `*** (cannot
    /// \read from terminal in nonstop modes)`，随后作业终止（run() 返回
    /// Err）。scroll/errorstop 模式真 TeX 会等终端输入；引擎无交互层（同
    /// exec_input 缺文件臂先例），登记有意偏差：同样致命、同一 GT 文本。
    fn fatal_closed_read_stream(&mut self, what: &str, idx: usize) -> Error {
        let _ = self.sink.write16("! Emergency stop.".to_string());
        let _ = self.sink.write16(format!("<read {idx}> "));
        let _ = self
            .sink
            .write16("*** (cannot \\read from terminal in nonstop modes)".to_string());
        Error::invalid_input(format!(
            "cannot \\read from terminal in nonstop modes（{what} 流 {idx} 未打开）"
        ))
    }

    /// `\openin<n>=<file>`：文件存在 → 读入内存打开；不存在 → 流保持未打开（不报错）。
    fn exec_openin(&mut self) -> Result<()> {
        let idx = self.scan_stream_index("\\openin", 15)?;
        self.expect_equals()?;
        let name = self.scan_file_name()?;
        let content = self
            .vfs
            .read(&name)
            .map_err(|e| Error::io("VFS 读取", &name, e))?;
        self.ensure_read_stream(idx);
        self.read_streams[idx] = content.map(|data| ReadStream {
            _path: name,
            data,
            pos: 0,
        });
        Ok(())
    }

    /// `\closein<n>`：关闭读流。
    fn exec_closein(&mut self) -> Result<()> {
        let idx = self.scan_stream_index("\\closein", 15)?;
        self.ensure_read_stream(idx);
        self.read_streams[idx] = None;
        Ok(())
    }

    /// `\newwrite<cs>` / `\newread<cs>`：分配最小空闲流号，绑定到 cs（流引用）。
    fn exec_new_stream(&mut self, s: StreamKind) -> Result<()> {
        let t = self
            .fetch()?
            .ok_or_else(|| Error::invalid_input("流分配后缺少控制序列"))?
            .0;
        let csid = t
            .csid()
            .ok_or_else(|| Error::invalid_input("流分配后必须是控制序列"))?;
        let free = match s {
            // map_or 保持 MSRV 1.80（is_none_or 需 1.82）
            StreamKind::Read => (0..=15)
                .find(|&i| self.read_streams.get(i).map_or(true, |s| s.is_none())),
            // tex.web：写流只有 0..15（16/17 是流号钳制哨兵，恒不可打开）；
            // LaTeX 的 `\newwrite` 同为 `\sixt@@n` 上限（latex.ltx L367）。
            StreamKind::Write => (0..=15)
                .find(|&i| self.write_streams.get(i).map_or(true, |s| s.is_none())),
        };
        let n = free.ok_or_else(|| Error::invalid_input("无空闲流号"))?;
        // cs 绑定为流引用（组作用域回滚，独立于 count 槽）
        let global = self.is_global();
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
        *self.eqtb.slot_mut(csid) = EqSlot::Stream(s, n);
        self.eq_mark_level(csid, global);
        self.finish_assignment();
        Ok(())
    }

    /// `\read<n> to <cs>`：从流读一行，按当前 catcode 表 token 化，`\def` 赋给 cs。
    fn exec_read(&mut self) -> Result<()> {
        let idx = self.scan_stream_index("\\read", 15)?;
        self.scan_keyword(|w| w == "to")?;
        self.skip_spaces()?;
        let t = self
            .fetch()?
            .ok_or_else(|| Error::invalid_input("\\read 后缺少控制序列"))?
            .0;
        let csid = match t.csid() {
            Some(id) if !self.is_frozen_cs(id) => id,
            Some(_) => {
                let _ = self.sink.write16(
                    "! Missing control sequence inserted.\n\
                     Please don't say `\\def cs{...}', say `\\def\\cs{...}'.\n\
                     I've inserted an inaccessible control sequence so that your\n\
                     definition will be completed without mixing me up too badly.\n"
                        .to_string(),
                );
                self.unread(t);
                self.intern.intern("\u{0}inaccessible")
            }
            None => return Err(Error::invalid_input("\\read to 后必须是控制序列")),
        };
        // 取下一行（到 \n 或文件末尾）
        let line = {
            let Some(stream) = self.read_streams.get_mut(idx).and_then(|s| s.as_mut()) else {
                // 未开流（read_open=closed）→ pdfTeX GT：交互输入禁止 → 致命
                return Err(self.fatal_closed_read_stream("\\read", idx));
            };
            if stream.pos >= stream.data.len() {
                // tex.web read_toks（L9510-9517）：input_ln 失败 → `a_close +
                // read_open:=closed`——**不报错**，本次赋空表，`\ifeof<n>` 随之
                // 为真（if_eof_code L9765 判 `read_open=closed`）。l3kernel 的
                // `\__ior_map_variable_loop` 靠 `\if_eof:w` 在读前收束，靠的正是
                // 这个语义；此前此站报致命错，eof 标志永不立起。流条目一并撤下
                // （⇔ closed）：再 `\read` 该流按"closed → 终端输入"走（批量模式
                // 下 TeX 同为 fatal），保持"流未打开"错。
                self.read_streams[idx] = None;
                let def = MacroDef {
                    params: ParamSpec {
                        num_params: 0,
                        long: false,
                        text: Default::default(),
                    },
                    body: Arc::from(Vec::new()),
                    code: None,
                    protected: false,
                    outer: false,
                    active_slot: false,
                };
                self.define_macro_scoped(csid, def);
                return Ok(());
            }
            let start = stream.pos;
            let end = stream.data[start..]
                .iter()
                .position(|&b| b == b'\n')
                .map(|i| start + i)
                .unwrap_or(stream.data.len());
            let mut line = stream.data[start..end].to_vec();
            stream.pos = if end < stream.data.len() { end + 1 } else { end };
            // tex.web read_toks：行尾附加 `\endlinechar`（>0 时）——`\read` 与
            // e-TeX `\readline` 同站（buffer[limit+1] := end_line_char 后再 token 化）。
            // expl3 载入态 `\endlinechar=32`：codepoint 数据装载
            // `\__codepoint_data_auxiii:w ... #9 ~ \q_stop`（expl3-code l.35768，
            // `~` 是 catcode 10 空格定界符）靠行尾空格收束第 9 字段；缺此站则
            // 定界扫描吞掉 `\q_stop`，级联成无终止递归（输入栈超限 fatal）。
            // `\exec_readline` 同款站见 primitive.rs（含尾随空白剥离，`\read` 无剥离）。
            if let ParamValue::Number(eol) = self.params.get(ParamKind::EndlineChar) {
                if eol > 0 {
                    line.push(eol as u8);
                }
            }
            line
        };
        // token 化（catcode 表；行状态从行首开始——\read 每次读一行；
        // M9 中文刀 2：\utfinputmode≠0 时该行同样按 UTF-8 解码）
        let mut pos = 0usize;
        let mut state = ScanState::LineStart;
        let mut toks = Vec::new();
        while let Some(tok) = scan_token(
            &line,
            &mut pos,
            &self.catcodes,
            &mut self.intern,
            &mut state,
            self.params.misc[crate::param::MISC_UTF_INPUT_MODE] != 0,
            // \read 行同样按 \endlinechar 动态分派行尾 token（与主输入一致）
            self.params.endlinechar,
        )? {
            // TeX：\read 的 token 列表禁止 outer 宏（tex.web read_toks）
            self.check_not_outer(tok)?;
            toks.push(tok);
        }
        // \def 语义赋值
        let def = MacroDef {
            params: ParamSpec {
                num_params: 0,
                long: false,
                text: Default::default(),
            },
            body: Arc::from(toks),
            code: None,
            protected: false,
            outer: false,
            active_slot: false,
        };
        self.define_macro_scoped(csid, def);
        Ok(())
    }

    /// `\openout<n>=<file>`：登记写流目标路径。
    ///
    /// tex.web `open_out_file`：流号 0..=15；非 `\immediate` 的 `\openout` 是
    /// whatsit 节点（延迟到 shipout 才 `a_open_out`，页面被丢弃则文件不产生），
    /// 故此处只登记路径，截断/创建推迟到首次实际写出（`open_if_needed`）。
    /// `\immediate\openout` 立即创建（截断）。
    fn exec_openout(&mut self) -> Result<()> {
        let idx = self.scan_stream_index("\\openout", 15)?;
        self.expect_equals()?;
        let name = self.scan_file_name()?;
        let immediate = self.take_immediate();
        while self.write_streams.len() <= idx {
            self.write_streams.push(None);
        }
        self.write_streams[idx] = Some(WriteStream {
            path: Some(name.clone()),
            created: false,
            pending: Vec::new(),
        });
        if immediate {
            self.open_if_needed(idx)?;
        }
        Ok(())
    }

    /// `\closeout<n>`：flush 待写内容并关闭。
    fn exec_closeout(&mut self) -> Result<()> {
        let idx = self.scan_stream_index("\\closeout", 15)?;
        // \closeout 恒 flush（immediate 前缀对 closeout 无额外效果，两分支等价）。
        // 流未 `\openout`（无槽/无路径）→ no-op（tex.web：write_open[j]:=false）。
        self.flush_write_stream(idx)?;
        self.open_if_needed(idx)?;
        if let Some(slot) = self.write_streams.get_mut(idx) {
            *slot = None;
        }
        Ok(())
    }

    /// `\write<n><general text>`：token 列表入队（延迟）或立即展开落盘（`\immediate`）。
    ///
    /// tex.web `write_out`（§24847）：流号先钳制 `j`（负→17、>15→16，16/17 恒
    /// `write_open=false`），已 `\openout` 的 0..15 写文件；否则
    /// - `j=17`（负流号，`\write-1`/`\wlog`）→ 仅 log；
    /// - `j=16`（>15，LaTeX `\typeout`=`\write17`）**与未打开的 0..15** →
    ///   终端+log（tex.web「write to the terminal if file isn't open」——ETRIP 的
    ///   `\immediate\write15`、LaTeX 的 `\write\@unused` 都靠这条进转录）。
    fn exec_write(&mut self) -> Result<()> {
        let n = self.scan_number()?;
        if n == 18 {
            // tex.web/pdfTeX：`\write18` = shell escape 通道。无 shell-escape
            // 时**永不 fatal**——GT pdftex 实测（/tmp/blade30/gt18）：log 记
            // `runsystem(<cmd>)...disabled` 后作业照常出页；延迟写排在作业末
            // flush。NTex 无 shell 通道，按同语义降级为转录消息（吞参数不执行），
            // 旧 fatal 臂是「偏离 GT 的保护性分歧」且未登记（minted 首站炸点，
            // 检测逻辑 `\ifnum\shellescape>0 \ifeof18 ... \write18...` 直接 fatal）。
            let _cmds: TokenArray = Arc::from(self.scan_general_text()?);
            let _immediate = self.take_immediate();
            // GT 文案对齐：`runsystem(<cmd>)...disabled (restricted).`（<cmd>
            // 为展开后命令文本；NTex 无 shell 通道恒 disabled）
            let s = self.expand_to_string(&_cmds)?;
            self.sink
                .write16(format!("runsystem({s})...disabled (shell escape not supported)"))?;
            return Ok(());
        }
        let toks: TokenArray = Arc::from(self.scan_general_text()?);
        // 消费 \immediate 前缀（终端/文件写都须消费，避免污染后续 \write）
        let immediate = self.take_immediate();
        // 已打开的文件流（0..=15 且 `\openout` 过）→ 写文件
        let open_idx = if (0..=15).contains(&n) {
            self.write_streams
                .get(n as usize)
                .and_then(|s| s.as_ref())
                .filter(|st| st.path.is_some())
                .map(|_| n as usize)
        } else {
            None
        };
        let Some(idx) = open_idx else {
            // 未打开/非文件流：`\immediate` 立即写转录（tex.web：未打开流 →
            // 「write to the terminal」，LaTeX 的 `\typeout`=`\immediate\write17`、
            // `\GenericError` 的 `\immediate\write\@unused` 都靠这条）；否则只留
            // whatsit 节点（box 追踪显示用）。
            let text: String = toks
                .iter()
                .filter_map(|t| t.charcode())
                .filter_map(char::from_u32)
                .collect();
            if immediate {
                // ETRIP 冲刺：记录最近 "Checking ..." 段标题（错误定位用）
                let s = self.expand_to_string(&toks)?;
                if s.starts_with("Checking ") {
                    self.section_label = s.trim().to_owned();
                }
                self.sink.write16(s)?;
            } else if n < 0 {
                self.sink.whatsit(text)?;
                // 负流号（j=17，log-only）：延迟到 shipout/结束边界写 log——
                // 既有路径（TRIP L441 `\write-100000` 的参考输出 `write->…` 已验证）
                self.log_write_pending.push(toks);
            } else {
                self.sink.whatsit(text)?;
            }
            // 其余非 immediate（未打开的 0..15、流号 >15）：保持既有「无目标文件的
            // 延迟写忽略」简化。tex.web 在 shipout 的 write_out 会跳过 leaders 内的
            // whatsit（`if not doing_leaders`）；引擎 flush 不感知 leaders（whatsit
            // 节点只存文本），入队会把 TRIP L137 `\write111{\help}`（leaders 内、
            // `\help` 未定义）展开 → 运行中止。
            return Ok(());
        };
        if immediate {
            let s = self.expand_to_string(&toks)?;
            self.open_if_needed(idx)?;
            let mut out = s;
            out.push('\n');
            let path = self.write_streams[idx]
                .as_ref()
                .and_then(|st| st.path.clone())
                .expect("open_idx 已判定流已打开");
            self.vfs
                .append(&path, out.as_bytes())
                .map_err(|e| Error::io("VFS 写入", &path, e))?;
        } else {
            // 非 \immediate：TeX 在列表中留 whatsit 节点（文本延迟到 shipout 写出）。
            let text: String = toks
                .iter()
                .filter_map(|t| t.charcode())
                .filter_map(char::from_u32)
                .collect();
            self.sink.whatsit(text)?;
            self.write_streams[idx]
                .as_mut()
                .expect("open_idx 已判定流已打开")
                .pending
                .push(toks);
        }
        Ok(())
    }

    /// 扫描 `<general text>`：到 `\relax`（无条件）或外层组结束（吸收 `}`）为止。
    /// token 是否可展开（tex.web `get_x_token` 的 `cur_cmd>=call → expand` 判据）：
    /// 宏、可展开原语、active 字符（其槽值通常是宏）。与 `more_name` 展开臂同口径。
    fn is_expandable_token(&self, t: &Token) -> bool {
        let Some(csid) = t.csid() else {
            return false;
        };
        match self.eqtb.slot(csid) {
            EqSlot::Macro(_) => true,
            EqSlot::Primitive(p) => p.is_expandable(),
            _ => false,
        }
    }

    fn scan_general_text(&mut self) -> Result<Vec<Token>> {
        self.skip_spaces()?;
        let mut toks = Vec::new();
        let mut depth = 0usize;
        // tex.web `file_end` (§362): EOF while `scan_toks` is active
        // recovers by supplying its closing material.  At this level the
        // synthetic delimiter is consumed, so the collected text is complete
        // and the caller can continue its normal EOF/output-routine path.
        // Falling out of the loop on `fetch() == None` (below) implements
        // that recovery — this also covers TRIP's output routine, whose
        // altered catcodes make its unfinished text reach this scanner
        // without a literal BeginGroup token.  Neither shape becomes a
        // Rust-level fatal.
        while let Some((t, _)) = self.fetch()? {
            match t.catcode() {
                Some(Catcode::BeginGroup) => {
                    depth += 1;
                    // 最外层 { 是组定界符（被吸收），不计入文本；内层嵌套组保留
                    if depth > 1 {
                        toks.push(t);
                    }
                }
                Some(Catcode::EndGroup) => {
                    if depth == 0 {
                        break; // 组外 }：终止
                    }
                    depth -= 1;
                    if depth == 0 {
                        break; // 匹配到最外层 {：终止并吸收
                    }
                    toks.push(t);
                }
                _ => {
                    // \relax 终止 general text —— **仅限未进入平衡组时**（TeX
                    // scan_toks 的 general text 语义：`\relax` 只作 `<filler>`
                    // 出现在必选 `{` 之前；平衡组内容一律是数据，含与 `\relax`
                    // 同义的 cs——`\csname` 制造出的 relax 在 `\lowercase{...}`
                    // 组内是普通 token）。旧实现无条件终止，expl3-code L205
                    // `\lowercase{\endgroup\def\PackageError#1...}` 中
                    // `\PackageError`（L199 `\csname` 刚制造为 relax）把组
                    // 扫描截断在 `\def` 后 → `\def` 后接字面 `#` → Missing
                    // control sequence 级联（报告 §18）。depth==0 只在开组
                    // `{` 之前出现（组闭合即 break），故该分支保留既有
                    // "裸 general text 遇 \relax 终止"行为。
                    if depth == 0
                        && t.csid().is_some_and(|c| {
                            self.eqtb.slot(c) == &EqSlot::Primitive(Primitive::Relax)
                        })
                    {
                        break;
                    }
                    // tex.web scan_left_brace（§1284）循环顶是 **get_x_token**：
                    // 必选 `{` 之前的 `<filler>` 里可展开项就地展开、不进文本。
                    // 缺此臂时 `\uppercase\expandafter{\utfviii@tmp}` 把
                    // `\expandafter` 当文本收下 → `\UTFviii@tmp` 在施表**之后**
                    // 才展开 → `\protected\edef~{…}` 定的是**未移码的** `~`
                    // 槽，utf8.def 逐字节循环全军覆没、最后一轮
                    // `\UTFviii@invalid@err` 涂在 `~` 上 ⇒ LaTeX 正文 `A~B`
                    // 排出字面 `~` 字形（transformer-standalone 14 处；pdfTeX
                    // GT 同页 0 处）。depth==1（平衡组内）一律数据，不动。
                    if depth == 0 && self.is_expandable_token(&t) {
                        self.trace_suppress += 1;
                        let mut expansion = Vec::new();
                        let r = self.expand_once((t, false), &mut expansion);
                        self.trace_suppress -= 1;
                        r?;
                        if !expansion.is_empty() {
                            self.push_frame(InputFrame::TokenList {
                                items: Arc::from(expansion),
                                pos: 0,
                            });
                        }
                        continue;
                    }
                    toks.push(t);
                }
            }
        }
        Ok(toks)
    }

    /// 把 token 列表展开成字符串（flush 边界写文件用）：完全展开后
    /// 字符 token → 字节、空格 → ` `；不可展开的 cs → detokenize 语义打印
    /// （e-TeX `write_out` 用 `token_show`：escape 字符 + 名字，控制词补尾
    /// 空格——pdfTeX 实测 `\write\w{\foo}`（\foo protected）→ out.txt =
    /// `"\foo \n"`；旧实现丢弃不可展开 cs，protected 宏静默消失）。
    ///
    /// 字符 token 按 tex.web `token_show` 语义一律印其字符（catcode 只影响
    /// 扫描/语法，不影响转录字面）。副作用：引擎行模型
    /// LF=5（§latex-feasibility A1 偏差）把 `^^J` 归并为空格 token，故
    /// `\write{a^^Jb}` 写出空格而非 LF；latex.ltx L177 的 texsys.aux 探测
    /// 因此带尾空格（其 `\ifx` 对比失败 → 非致命 "BAD: old file" 噪声）。
    fn expand_to_string(&mut self, toks: &[Token]) -> Result<String> {
        self.debug_expand_caller = "write";
        // LaTeX structural writes are queued as token lists containing
        // `\protect\contentsline...`. In output-routine edge cases \protect can
        // be transiently `\relax` when the delayed write is expanded; normalize
        // that inert state to the standard write-time `\string` behavior so the
        // following command is printed, not executed.
        let protect_restore = self.intern.lookup("protect").and_then(|id| {
            let slot = self.eqtb.slot(id).clone();
            if matches!(slot, EqSlot::Undefined | EqSlot::Primitive(Primitive::Relax)) {
                *self.eqtb.slot_mut(id) = EqSlot::Primitive(Primitive::String_);
                Some((id, slot))
            } else {
                None
            }
        });
        let expanded = self.expand_region(toks.to_vec());
        if let Some((id, slot)) = protect_restore {
            *self.eqtb.slot_mut(id) = slot;
        }
        let expanded = expanded?;
        let mut s = String::new();
        for t in expanded {
            match t.catcode() {
                Some(_) => {
                    let ch = t
                        .charcode()
                        .and_then(char::from_u32)
                        .ok_or_else(|| Error::invalid_input("\\write 输出含非法字符"))?;
                    s.push(ch);
                }
                // 不可展开 token：**已定义** cs 按 detokenize 语义打印（escape
                // 字符 + 名，控制词补尾空格，同 `detokenize_token`；pdfTeX 实测
                // 2026-09-12：`\write\w{\foo}`（protected）→ `\foo \n`，
                // `\immediate\write16{C=\count0}` → `C=\count 0`，
                // `{R=\relax X}` → `R=\relax X`）；**undefined cs 维持丢弃**——
                // tex.web 在 write 展开阶段报 Undefined control sequence 后恢复
                // 跳过该 token（输出面不含），本引擎展开层静默保留至构串（既有
                // 偏差），丢弃即对齐 pdfTeX 恢复后的输出面。其余 token 维持丢弃
                _ => {
                    // active 字符：tex.web write 面走 show_token_list →
                    // print_cs → `print(p-active_base)`（L5609）= 裸字符、无
                    // 尾空格——与 `\show` 显示同一规则，不得按 cs 槽名打
                    // （槽名带 `\0A` 前缀会把 NUL 泄进写流）。
                    if let Some(ch) = t.active_charcode(&self.intern) {
                        s.push(ch);
                    } else if t.kind() == TokenKind::ControlSeq {
                        let csid = t.csid().expect("ControlSeq 必有 csid");
                        if self.eqtb.slot(csid) != &EqSlot::Undefined {
                            let name = self.resolve_cs_name(csid);
                            s.push_str(&self.escape_char_str());
                            s.push_str(name);
                            if name.bytes().next().is_some_and(|c| c.is_ascii_alphabetic()) {
                                s.push(' ');
                            }
                        }
                    }
                }
            }
        }
        Ok(s)
    }

    /// 打开（截断）写流目标文件：RFC-3 §4.4，`\openout` 语义为覆盖——首次实际
    /// 写出（`\immediate\write`/flush 边界/`\closeout`）清空目标，其后追加。
    fn open_if_needed(&mut self, idx: usize) -> Result<()> {
        let Some(stream) = self.write_streams.get_mut(idx).and_then(|s| s.as_mut()) else {
            return Ok(()); // 流未打开（无 `\openout`）：无操作
        };
        if stream.created {
            return Ok(());
        }
        let Some(path) = stream.path.clone() else {
            return Ok(());
        };
        self.vfs
            .write(&path, b"")
            .map_err(|e| Error::io("VFS 写入", &path, e))?;
        if let Some(stream) = self.write_streams.get_mut(idx).and_then(|s| s.as_mut()) {
            stream.created = true;
        }
        Ok(())
    }

    /// flush 单个写流：展开全部待写 token 并追加到目标文件（每条后加换行）。
    fn flush_write_stream(&mut self, idx: usize) -> Result<()> {
        let has_pending = self.write_streams
            .get(idx)
            .and_then(|s| s.as_ref())
            .map(|st| st.path.is_some() && !st.pending.is_empty())
            .unwrap_or(false);
        if !has_pending {
            return Ok(()); // 流未打开或无待写内容：无操作
        }
        let pending = {
            let stream = self.write_streams[idx]
                .as_mut()
                .expect("has_pending 已判定");
            std::mem::take(&mut stream.pending)
        };
        self.open_if_needed(idx)?;
        let path = self.write_streams[idx]
            .as_ref()
            .and_then(|st| st.path.clone())
            .expect("has_pending 已判定流已打开");
        let mut out = String::new();
        for toks in pending {
            out.push_str(&self.expand_to_string(&toks)?);
            out.push('\n');
        }
        self.vfs
            .append(&path, out.as_bytes())
            .map_err(|e| Error::io("VFS 写入", &path, e))
    }

    /// flush 所有打开且有待写内容的写流（shipout 边界 / `\end` / 排版结束调用）。
    pub fn flush_writes(&mut self) -> Result<()> {
        for i in 0..self.write_streams.len() {
            self.flush_write_stream(i)?;
        }
        // 转录流（`\write-1` log-only、未打开流、流号 >15）待写内容：
        // 每条一行（tex.web write_out 是 token_show + print_ln——每条恰一个换行，
        // 收尾换行由 write16 追加）。
        if !self.log_write_pending.is_empty() {
            let pending = std::mem::take(&mut self.log_write_pending);
            let mut out = String::new();
            for toks in pending {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&self.expand_to_string(&toks)?);
            }
            self.sink.write16(out)?;
        }
        Ok(())
    }

    /// 消费 `\immediate` 前缀。
    fn take_immediate(&mut self) -> bool {
        let v = self.immediate_pending;
        self.immediate_pending = false;
        v
    }

    /// 确保读流槽存在。
    fn ensure_read_stream(&mut self, idx: usize) {
        while self.read_streams.len() <= idx {
            self.read_streams.push(None);
        }
    }

}
