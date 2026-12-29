// ---------- 字体相关原语执行器 ----------
//
// 从 expand/primitive.rs 迁出的字体家族方法。沿用项目已有的"include! 分片"模式
// （见 expand/mod.rs 末尾），每片维持独立 `impl Expander { ... }` 块——Rust 允许
// 同一类型的多个 impl 块分散在不同文件，效果等价于单 impl。
//
// 涵盖：\textfont/\scriptfont/\scriptscriptfont 族分配、\patterns/\hyphenation、
// \left/\right/\middle 定界符扫描、\font 加载/\fontname 查询、TFM 字体的
// \fontdimen/\hyphenchar/\skewchar/\delcode/\mathcode/字符度量（\fontcharwd 等）。

impl Expander {
    /// `\textfont<fam>=<fontcs>` 族分配：扫描 fam 号、可选 `=`、字体选择器 cs。
    fn exec_math_font(&mut self, kind: u8) -> Result<()> {
        let fam = self.scan_number()?;
        // TeX：族号越界报 "! Bad number" 钳制（<0 → 0，>15 → 15；TRIP L346
        // `\textfont16=\relax`）
        let fam = if (0..=15).contains(&fam) {
            fam
        } else {
            let _ = self.sink.write16(format!(
                "! Bad number ({}).\n\
                 Since I expected to read a number between 0 and 15,\n\
                 I changed this one to zero.\n",
                fam
            ));
            fam.clamp(0, 15)
        };
        // 可选赋值符 '='
        self.skip_spaces()?;
        let probe = self
            .fetch()?
            .ok_or_else(|| Error::invalid_input("\\textfont 后缺少字体"))?
            .0;
        if probe.charcode() == Some(b'=' as u32) {
            self.skip_spaces()?;
        } else {
            self.unread(probe);
        }
        let (tok, _) = self
            .fetch()?
            .ok_or_else(|| Error::invalid_input("\\textfont 后缺少字体选择器"))?;
        let csid = tok
            .csid()
            .ok_or_else(|| Error::invalid_input("\\textfont 后必须是 \\font 定义的 cs"))?;
        // \scriptfont1=\textfont1：RHS 为另一数学字体族 → 复制其当前字体
        // （TeX：族未赋值时为 nullfont；引擎以 FontId 0 兜底）
        let font = match self.eqtb.slot(csid).clone() {
            EqSlot::Font(f) => f,
            // TRIP：`\textfont1=\font`：`\font` 作当前字体选择器
            EqSlot::Primitive(Primitive::Font) => self.cur_font,
            EqSlot::Primitive(
                Primitive::TextFont | Primitive::ScriptFont | Primitive::ScriptScriptFont,
            ) => {
                let rhs_kind = match self.eqtb.slot(csid) {
                    EqSlot::Primitive(Primitive::TextFont) => 0,
                    EqSlot::Primitive(Primitive::ScriptFont) => 1,
                    _ => 2,
                };
                let rhs_fam = self.scan_number()?;
                let rhs_fam = if (0..=15).contains(&rhs_fam) {
                    rhs_fam
                } else {
                    let _ = self.sink.write16(format!(
                        "! Bad number ({}).\nI changed this one to zero.\n",
                        rhs_fam
                    ));
                    rhs_fam.clamp(0, 15)
                };
                self.math_fonts[rhs_kind][rhs_fam as usize]
            }
            _ => {
                // TeX：\textfont<fam>=<非字体> → 报错恢复（绑定字体 0/nullfont；
                // TRIP L347 `\textfont16=\relax`）
                let _ = self.sink.write16(format!(
                    "! \\textfont 的 \\{} 不是字体选择器。\n",
                    self.intern.name(csid)
                ));
                0
            }
        };
        self.math_fonts[kind as usize][fam as usize] = font;
        self.sink.math_font(kind, fam as u8, font)
    }

    /// `\patterns{...}`（M4-6）：扫描平衡组（不展开），抽取模式文本直通 sink。
    ///
    /// TeX `new_patterns`（tex.web）语义：字母/数字/`.` 是模式字符；
    /// 其余 token（空格、控制序列等）是模式分隔符。文本交由 ntex-layout 的
    /// Liang trie 解析（ntex-layout::hyphen::PatternTrie::parse）。
    fn exec_patterns(&mut self) -> Result<()> {
        let tokens = self.scan_group_contents(None)?;
        let mut out: Vec<u8> = Vec::new();
        for tok in tokens {
            match tok.catcode() {
                Some(Catcode::Letter) | Some(Catcode::Other) => {
                    let ch = tok.charcode().expect("Char 必有 charcode");
                    let is_pattern_char = u8::try_from(ch).is_ok_and(|b| {
                        b.is_ascii_alphabetic() || b.is_ascii_digit() || b == b'.'
                    });
                    if is_pattern_char {
                        out.push(ch as u8);
                    } else if out.last() != Some(&b' ') {
                        out.push(b' ');
                    }
                }
                _ => {
                    // 空格（cat 10）与任何其他 token：模式分隔符
                    if out.last() != Some(&b' ') {
                        out.push(b' ');
                    }
                }
            }
        }
        self.sink.patterns(out)
    }

    /// `\hyphenation{...}`（ETRIP 冲刺）：扫描平衡组，解析异常词表。
    ///
    /// TeX `new_hyphenation`（tex.web）语义：
    /// - 空格（cat 10）分隔单词；字母/其他字符（cat 11/12）是词字符；
    /// - `-`（断字符，默认 hyphenchar 45）标记允许的断点（可位于词首/词尾）；
    /// - 词字符经 `\lccode` 转小写后存储（扫描时转换，组结束不回滚异常表）；
    /// - 异常词按当前 `\language`（misc[16]）归档，断字时**优先于**模式表。
    ///
    /// 简化：暂按单语言全局表存储（sink 侧不分语言）；词比较不做 lccode 二次
    /// 转换（段落词需已小写）。ETRIP 用例均满足。
    fn exec_hyphenation(&mut self) -> Result<()> {
        // TeX：\hyphenation 参数为 <general text>；前导 \relax 跳过
        // （trip.tex L72 `\hyphenation\relax{...}`，TeX scan_toks 的 \relax 分隔）
        self.skip_spaces()?;
        if let Some(csid) = self.peek_csid()? {
            if matches!(self.eqtb.slot(csid), EqSlot::Primitive(Primitive::Relax)) {
                self.fetch()?;
            }
        }
        let tokens = self.scan_group_contents(None)?;
        // 断字符：默认 `-`（45）；ETRIP 用例均用字面 `-`。
        const HYPHEN_CHAR: u32 = 45;
        let mut words: Vec<(Vec<u8>, Vec<usize>)> = Vec::new();
        let mut letters: Vec<u8> = Vec::new();
        let mut breaks: Vec<usize> = Vec::new();
        // 词首断点（`-q-` 的首 `-`）在词开始时记录：word_breaks_at_0
        let mut break_at_start = false;
        for tok in tokens {
            let cat = tok.catcode();
            match cat {
                Some(Catcode::Letter) | Some(Catcode::Other) => {
                    let ch = tok.charcode().unwrap_or(0);
                    if ch == HYPHEN_CHAR {
                        if letters.is_empty() {
                            break_at_start = true; // 词首 `-`：断点 0
                        } else {
                            breaks.push(letters.len());
                        }
                    } else {
                        // lccode 转小写（0 保留原字符：无小写映射）
                        let lower = self.lccodes[ch as usize];
                        if lower > 0 {
                            letters.push(lower as u8);
                        } else {
                            letters.push(ch as u8);
                        }
                    }
                }
                Some(Catcode::Space) | None | Some(_) => {
                    // 空格或任何非字符 token：结束当前词（若有）
                    if !letters.is_empty() {
                        if break_at_start {
                            breaks.insert(0, 0); // 词首 `-`：断点 0
                        }
                        words.push((std::mem::take(&mut letters), std::mem::take(&mut breaks)));
                    }
                    break_at_start = false;
                }
            }
        }
        if !letters.is_empty() {
            if break_at_start {
                breaks.insert(0, 0);
            }
            words.push((letters, breaks));
        }
        if !words.is_empty() {
            self.sink.hyphenation(words)?;
        }
        Ok(())
    }

    /// `\left`/`\right`/`\middle` 的定界符参数：字符 → charcode（`.` 为空定界符）；
    /// `\.` → None。ControlSeq 按 tex.web `scan_delimiter` 的
    /// `@<Get the next non-blank non-relax...@>` 语义**先展开**再分派——
    /// `\{`→`\lbrace`→`\delimiter"…`、`\langle`→`\delimiter"426830A`（LaTeX
    /// `\DeclareMathDelimiter` 的 protected 零参宏），展开到 `\delimiter`
    /// 原语即扫 27 位数；落到普通 cs/未定义 → cur_val=-1 → 报
    /// "! Missing delimiter (. inserted)." 并按**空定界符**继续（tex.web
    /// `cur_val:=0`；此前误以 `(` 替身继续）。无法展开的带参宏同样落此恢复。
    fn scan_delimiter(&mut self) -> Result<Option<u32>> {
        self.skip_spaces()?;
        let (tok, _) = self
            .fetch()?
            .ok_or_else(|| Error::invalid_input("\\left/\\right 后缺少定界符"))?;
        match tok.kind() {
            TokenKind::Char => {
                let ch = tok.charcode().expect("Char 必有 charcode");
                if ch == b'.' as u32 {
                    Ok(None) // \left.：空定界符
                } else if (b'0' as u32..=b'9' as u32).contains(&ch)
                    || ch == b'"' as u32
                    || ch == b'\'' as u32
                {
                    // TRIP：\radical"3 的 "3 是十六进制 delimiter number（TeX scan_delimiter
                    // 优先扫描数字）；放回后按数字扫描
                    self.unread(tok);
                    let n = self.scan_number()?;
                    Ok(Some(u32::try_from(n).unwrap_or(0)))
                } else {
                    // tex.web：letter/other → cur_val:=del_code(chr)；delcode<0
                    // （表无此项，`\delcode`x=-1` 同样抹表项）→ "Missing delimiter
                    // (. inserted)" + cur_val:=0 空定界符。此前误用裸字符码——
                    // large 变体落到 fam0 同字符（cmr10 `(`），`\binom` 的
                    // `\abovewithdelims` 大括号变体因此缺字形。
                    match self.delcodes.get(&ch).copied() {
                        Some(v) => Ok(Some(v)),
                        None => {
                            self.report_error("Missing delimiter (. inserted).");
                            Ok(None)
                        }
                    }
                }
            }
            TokenKind::ControlSeq => {
                // 展开循环（tex.web get_x_token：宏就地展开、`\if*` 就地求值），
                // 直到落到终结 token：`\delimiter`（27 位扫描）、`.`（空定界符）、
                // 其余 cs（含未定义 ≡\relax、带参宏）→ cur_val=-1 → 报错 + 空定界符。
                // LaTeX 链路：`\{`＝`\ifmmode \lbrace \else \textbraceleft \fi`
                // → `\lbrace`＝`\delimiter"…`（\DeclareMathDelimiter 零参宏）。
                // 迭代上限防御 `\def\x{\x}` 式自展（tex.web 会撑爆输入栈，此处
                // 按引擎契约落 "Missing delimiter" 恢复）。
                let mut cur = tok;
                for _ in 0..200 {
                    let Some(csid) = cur.csid() else { break };
                    if self.intern.name(csid) == "." {
                        return Ok(None);
                    }
                    // 条件机跳过区：`\else` 之后假分支 token 不得当终结符
                    // （同 expr.rs 表达式扫描的同款臂）。
                    if self.is_skipping() {
                        if let Some(op) = self.cond_op(cur) {
                            self.step_conditional(op, cur)?;
                        }
                    } else if self.maybe_eval_cond(cur)? {
                        // 条件开始原语在展开位就地求值
                    } else {
                        match self.resolve_slot(csid) {
                            Some(EqSlot::Primitive(Primitive::Delimiter)) => {
                                let n = self.scan_number()?;
                                return Ok(Some(u32::try_from(n).unwrap_or(0)));
                            }
                            Some(EqSlot::Macro(m)) if m.value.params.num_params == 0 => {
                                let items: Arc<[(Token, bool)]> = m
                                    .value
                                    .body
                                    .iter()
                                    .map(|t| (*t, false))
                                    .collect::<Vec<_>>()
                                    .into();
                                self.push_frame(InputFrame::TokenList { items, pos: 0 });
                            }
                            _ => {
                                // 字符、未定义 cs（≡\relax）、带参宏、非 \delimiter
                                // 原语 → cur_val=-1 → Missing delimiter + 空定界符
                                self.report_error("Missing delimiter (. inserted).");
                                return Ok(None);
                            }
                        }
                    }
                    let Some((next, _)) = self.fetch()? else { break };
                    cur = next;
                }
                self.report_error("Missing delimiter (. inserted).");
                Ok(None)
            }
            _ => Err(Error::invalid_input("\\left/\\right 后必须是定界符")),
        }
    }

    /// `\font<cs>[=]<名字>[at <dimen>|scaled <int>]`：加载字体并定义 cs 为字体选择器。
    ///
    /// 语法扫描在 VM 侧（cs、可选 `=`、字体名、可选 at/scaled），实际加载交给
    /// [`FontLoader`]（ntex-layout 的 TFM 加载器维护字体表并返回 FontId）。
    fn exec_font(&mut self) -> Result<()> {
        let name = self
            .fetch()?
            .ok_or_else(|| Error::invalid_input("\\font 后缺少控制序列"))?
            .0;
        let csid = match name.csid() {
            Some(id) if !self.is_frozen_cs(id) => id,
            Some(_) => {
                // tex.web `get_r_token`（L22793）：冻结字体选择器不可被 `\font` 重绑
                let _ = self.sink.write16(
                    "! Missing control sequence inserted.\n\
                     Please don't say `\\def cs{...}', say `\\def\\cs{...}'.\n\
                     I've inserted an inaccessible control sequence so that your\n\
                     definition will be completed without mixing me up too badly.\n"
                        .to_string(),
                );
                self.unread(name);
                self.intern.intern("\u{0}inaccessible")
            }
            None => return Err(Error::invalid_input("\\font 后必须是控制序列")),
        };
        // 可选赋值符 '='
        self.skip_spaces()?;
        let probe = self
            .fetch()?
            .ok_or_else(|| Error::invalid_input("\\font 后缺少字体名"))?
            .0;
        if probe.charcode() != Some(b'=' as u32) {
            self.unread(probe);
        }
        let font_name = self.scan_font_name()?;
        // 可选 at / scaled（互斥）
        let keyword = self.scan_keyword(|w| w == "at" || w == "scaled")?;
        let (at, scaled) = match keyword.as_deref() {
            Some("at") => (Some(self.scan_dimen()?), None),
            Some("scaled") => (None, Some(self.scan_number()?)),
            _ => (None, None),
        };
        let font = if font_name.is_empty() {
            if self.registers.count(SUPPRESS_FONT_NOT_FOUND_REG) == 0 {
                let _ = self.sink.write16(
                    "! Font  not loadable: Metric (TFM) file not found.\n\
                     I'm not loading it.\n"
                        .to_string(),
                );
            }
            0
        } else {
            match self.font_loader.load(&font_name, at, scaled) {
                Ok(f) => f,
                Err(_) => {
                    // TeX：字体加载失败 → "! Font not loadable" 报错恢复（绑定字体 0，
                    // 后续使用报更多错但作业继续；TRIP L211 `\font\mumble=mumble`）。
                    // XeTeX `\suppressfontnotfounderror > 0` 时静默绑定 nullfont 供
                    // fontspec `\ifx#1\nullfont` 探测字体存在性。
                    if self.registers.count(SUPPRESS_FONT_NOT_FOUND_REG) == 0 {
                        let _ = self.sink.write16(format!(
                            "! Font {font_name} not loadable: Metric (TFM) file not found.\n\
                             I'm not loading it.\n"
                        ));
                    }
                    0
                }
            }
        };
        // `\fontname` 查询登记：FontId → 外部名（失败加载绑定 0 也登记，保留名字）
        if self.font_names.len() <= font as usize {
            self.font_names.resize(font as usize + 1, None);
        }
        // at 规格并入名字（e-TeX \tracingassigns 显示 `select font etrip at 11.0pt`）
        self.font_names[font as usize] = Some(match at {
            Some(a) => format!(
                "{font_name} at {}pt",
                crate::register::format_dimen(a)
            ),
            None => font_name.clone(),
        });
        // .fmt 序列化用：FontId → (外部名, at, scaled)，pass2 恢复字体表
        if self.font_loads.len() <= font as usize {
            self.font_loads.resize(font as usize + 1, None);
        }
        self.font_loads[font as usize] = Some((font_name.clone(), at, scaled));
        // 组作用域 + \global 语义（同 \def）
        let global = self.is_global();
        // e-TeX \tracingassigns（misc 5）：字体赋值追踪——tex.web \font 先绑定
        // nullfont 再加载实际字体（etrip 显示 `undefined→nullfont→etrip` 两步）
        let tracing = self.params.misc[5] > 0;
        let prev0 = if tracing {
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
        self.eqtb.set_font(csid, 0);
        self.eq_mark_level(csid, global);
        if tracing {
            self.trace_assign(csid, global, prev0.as_ref().expect("tracing 时已存"), &EqSlot::Font(0));
        }
        if font != 0 {
            if tracing {
                let prev = self.eqtb.slot(csid).clone();
                self.trace_assign(csid, global, &prev, &EqSlot::Font(font));
            }
            self.eqtb.set_font(csid, font);
            // ETRIP showbox：登记 FontId → cs 名（tex.web 字体标识显示用 cs 名）
            let cs_name = self.intern.name(csid).to_string();
            if self.font_cs_names.len() <= font as usize {
                self.font_cs_names.resize(font as usize + 1, None);
            }
            self.font_cs_names[font as usize] = Some(cs_name.clone());
            // tex.web L23372 `eqtb[font_id_base+f]:=eqtb[u]; font_id_text(f):=t`：
            // 同步冻结字体选择器槽位，确保后续 `\the\font` 永驻该 font id。
            let _ = self.frozen_font_cs(font);
            self.sink.font_defined(font, &cs_name)?;
        }
        self.finish_assignment();
        Ok(())
    }

    /// `\fontname<font>`：展开为字体外部名（cat 12 字符 token；tex.web 可展开原语，
    /// `\font` 加载时登记的 [`Expander::font_names`] 查询；TRIP L218 `\fontname\ip`）。
    fn exec_fontname(&mut self) -> Result<()> {
        let font = self.scan_font_ident()?;
        let name = self
            .font_names
            .get(font as usize)
            .and_then(|n| n.clone())
            .unwrap_or_default();
        self.emit_tokens(
            name.bytes()
                .map(|b| {
                    let cat = if b == b' ' {
                        Catcode::Space
                    } else {
                        Catcode::Other
                    };
                    Token::char(cat, u32::from(b))
                })
                .collect(),
        )
    }

    /// 扫描外部字体名：tex.web `new_font` 的名字扫描与文件名**共用 `more_name`
    /// 循环**（get_x_token：可展开项展开、条件原语就地求值、空格终止）。
    ///
    /// GT（pdfTeX -ini /tmp/fp11/gt15.tex）：P1 宏作字体名 `=\extf\relax` →
    /// `P1=cmr10`；P2 条件就地求值 → `cmr10`；P3 `\romannumeral` 展开进名字；
    /// P4/P5 空格（含宏展开产出）终止名字。latex.ltx `\extract@font` 的
    /// `\global\expandafter\font\font@name\external@font\relax` 中字体名是
    /// **宏** `\external@font`——真 TeX 在 `\font` 名字扫描内展开它。
    /// 此前只收 cat 11/12 字面字符，遇宏退栈 → 空名 →「\font 后缺少字体名」
    /// 致命，`\DeclarePreloadSizes`（preload.ltx l.47 起）全段卡死。
    /// XeTeX 查询统一消费参数，三个展开入口共用，避免 edef 与执行位分叉。
    fn xetex_tokens(&mut self, p: Primitive) -> Result<Vec<Token>> {
        match p {
            Primitive::XeTeXVersion => return Ok(emit_count(0)),
            Primitive::XeTeXRevision => return Ok(".999998".bytes().map(|b| Token::char(Catcode::Other, u32::from(b))).collect()),
            Primitive::Ucharcat => {
                let ch = self.scan_number()?;
                let cat = self.scan_number()?;
                if !(0..=0x10ffff).contains(&ch) || !(0..=15).contains(&cat) {
                    return Err(Error::invalid_input("Ucharcat 字符码或类别码越界"));
                }
                return Ok(vec![Token::char(Catcode::from_u8(cat as u8).ok_or_else(|| Error::invalid_input("Ucharcat 类别码越界"))?, ch as u32)]);
            }
            _ => {}
        }
        let font = self.scan_font_ident()?;
        if p == Primitive::XeTeXFontType {
            return Ok(emit_count(if self.font_loader.char_code_limit(font) > 255 { 2 } else { 0 }));
        }
        // 当前无 OpenType 特性枚举；按 XeTeX 实参形状消费后返回 0。
        let args = match p {
            Primitive::XeTeXOTCountLanguages | Primitive::XeTeXOTScriptTag
                | Primitive::XeTeXFeatureName | Primitive::XeTeXIsExclusiveFeature => 1,
            Primitive::XeTeXOTCountFeatures | Primitive::XeTeXOTLanguageTag
                | Primitive::XeTeXSelectorName => 2,
            Primitive::XeTeXOTFeatureTag => 3,
            _ => 0,
        };
        for _ in 0..args { self.scan_number()?; }
        Ok(emit_count(0))
    }

    fn scan_font_name(&mut self) -> Result<String> {
        self.skip_name_leading_blanks()?;
        let mut name = String::new();
        let mut quoted = false;
        while self.more_name(&mut name, &mut quoted, false)? {}
        // M3-4 范围：字体名仅支持 ASCII（TFM 名不含多字节字符）
        if !name.is_ascii() {
            return Err(Error::invalid_input("字体名仅支持 ASCII（M3-4 范围）"));
        }
        if name.is_empty() {
            return Ok(name);
        }
        // more_name 已去掉引号；仅有 XeTeX 标记时剥去文件包围与特性段。
        if name.trim_start().starts_with('[') || name.contains(':') || name.contains("/OT") {
            let mut base = name.trim();
            if let Some(inner) = base.strip_prefix('[') {
                if let Some(end) = inner.find(']') { base = &inner[..end]; }
            } else {
                base = base.strip_prefix("kpse:").unwrap_or(base);
                base = base.split(':').next().unwrap_or(base);
                for suffix in ["/OT", "/BI", "/B", "/I"] {
                    if let Some(prefix) = base.trim().strip_suffix(suffix) { base = prefix; }
                }
            }
            name = base.trim().strip_prefix("kpse:").unwrap_or(base.trim()).trim().to_string();
        }
        Ok(name)
    }

    /// `\fontdimen<num><font>=<dimen>`：设置字体的 fontdimen 参数
    /// （TeX `assign_font_dimen`；**恒全局**，见下方 tex.web 注）。
    fn exec_fontdimen(&mut self) -> Result<()> {
        // tex.web find_font_dimen(writing=true)：按字体参数个数判越界 +
        // 最后装载字体可扩容（expl3 intarray 用 \fontdimen 当整数组，
        // 1499 次 "Missing = for \ifnum" + 1456 次 "13 fontdimen" 的根因）。
        match self.find_font_dimen(true)? {
            Some((font, num)) => {
                self.expect_equals()?;
                let value = self.scan_dimen()?;
                // tex.web：字体参数赋值**恒为全局**（不进 save stack，\group_end
                // 不回滚）。l3intarray pdftex 回退分支（expl3-code l.15574-15690）
                // 把 intarray 模拟成字体——count 存 \hyphenchar、条目存 \fontdimen，
                // codepoint 数据装载在 \group_begin: 内 finalize，若局部回滚则全部
                // \c__codepoint_*_intarray 出组即失 count → 每行 CaseFolding 读取
                // 触发 OOB + \??? 级联（2026-09-15 ia2/fp4 探针：pdfTeX
                // [out:100][out-fd:14.0pt] vs NTex [out:45][out-fd:4.30554pt]）。
                // 仍消费 \global 旗标，避免前缀泄漏到下一条赋值。
                let _global = self.is_global();
                self.fontdimens.insert(font, num, value);
            }
            None => {
                // 越界：find_font_dimen 已报错；恢复 = 消费 `= <dimen>` 不赋值
                // （tex.web / TRIP L404 同款）
                if self.expect_equals().is_ok() {
                    let _ = self.scan_dimen();
                }
            }
        }
        Ok(())
    }

    /// `\rpcode\<font>\<char> = <int>` / `\lpcode\<font>\<char> = <int>`
    /// （pdfTeX 字符凸出量，刀H；microtype.sty L1037-38 继承链写侧）。
    ///
    /// `=` 可选（scan_optional_equals 同 `\count` 族；GT p1 探针无 `=` 直写
    /// 100 读回 100）。赋值**恒全局**（GT p2 探针：组内写 200、\endgroup 后
    /// 读仍 200——同 \fontdimen 字体参数族，不进 save stack；仍消费 \global
    /// 旗标避免前缀泄漏）。存储见 protrusions.rs；排版层消费（真实凸出位移）
    /// 是后续刀口，本刀只接读写语义。
    fn exec_protrude_code(&mut self, side: ProtrudeSide) -> Result<()> {
        let font = self.scan_font_ident()?;
        let ch = self.scan_number()?;
        let ch = u32::try_from(ch).map_err(|_| Error::invalid_input("凸出量字符码为负"))?;
        self.expect_equals()?;
        let value = self.scan_number()?;
        let _global = self.is_global();
        self.protrusions.set(side, font, ch, value);
        Ok(())
    }

    /// `\pdffontexpand\<font> <stretch> <shrink> <step> [auto|autoexpand|nofixedligands]`
    /// ：声明字体可水平扩展（pdfTeX 字体扩展引擎的先决声明）。
    ///
    /// NTex 无字体扩展引擎（efcode/stretch/shrink 均不消费）——**吞参 no-op**：
    /// 不发任何 DVI 事件（声明发生在 \selectfont 伴随路径，hmode 内发 special
    /// 会污染 DVI 字节流）。microtype-pdftex.def L428 现场尾随 `\relax` 由
    /// 执行层自然消化。语义简化登记于 KNOWN-SIMPLIFICATIONS。
    fn exec_pdffontexpand(&mut self) -> Result<()> {
        let _font = self.scan_font_ident()?;
        let _stretch = self.scan_number()?;
        let _shrink = self.scan_number()?;
        let _step = self.scan_number()?;
        // pdfTeX 手册关键词仅 `auto`（luatex 的 autoexpand 是 LuaTeX 侧语法）。
        let _auto = self.scan_keyword(|w| w == "auto")?;
        Ok(())
    }

    /// TeX `scan_font_ident` 的 "Missing font identifier" 报错恢复：
    /// 报错后用当前字体继续（TRIP L404 `\fontdimen 1000=20\varunit`——`=` 非字体）。
    fn missing_font_ident(&mut self) -> Result<u32> {
        self.report_error("Missing font identifier.");
        Ok(self.cur_font)
    }

    /// 扫描字体标识符（TeX `scan_font_ident`）：`\font` 定义的 cs 或 `\nullfont`。
    ///
    /// tex.web §586 首步是 `get_x_token`——**宏先展开**再看是否字体 cs：
    /// microtype 的 `\MT@font` 即 `macro:->\OT1/cmr/m/n/10`（字体选择器 cs
    /// 藏在宏体里），`\rpcode\MT@font 65=...` / `\fontdimen6\MT@font` 全靠
    /// 此臂。缺臂时 `\fontdimen\MT@font` 落 "Missing font identifier"。
    fn scan_font_ident(&mut self) -> Result<u32> {
        self.skip_spaces()?;
        loop {
            let Some((tok, _ne)) = self.fetch()? else {
                return self.missing_font_ident();
            };
            let Some(csid) = tok.csid() else {
                // TeX scan_font_ident：非字体 cs 报错后 **放回** token（TRIP L404
                // `\fontdimen 1000=20\varunit` —— `=` 放回，供错误恢复跳过赋值）。
                self.unread(tok);
                return self.missing_font_ident();
            };
            // 展开位（get_x_token）：宏与可展开原语就地展开后重试。
            let expandable = match self.eqtb.slot(self.deref_alias_chain(csid)).clone() {
                EqSlot::Macro(_) => true,
                EqSlot::Primitive(p) if p.is_expandable() => true,
                _ => false,
            };
            if expandable {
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
            return self.scan_font_ident_slot(csid);
        }
    }

    /// scan_font_ident 的槽位分派（展开臂之后；csid 已知非宏）。
    fn scan_font_ident_slot(&mut self, csid: u32) -> Result<u32> {
        match self.eqtb.slot(csid).clone() {
            EqSlot::Font(f) => Ok(f),
            // TRIP：`\font`（无参数）作当前字体选择器（\textfont1=\font）
            EqSlot::Primitive(Primitive::Font) => Ok(self.cur_font),
            // TRIP 补全批次：\\nullfont（预定义空字体，id 0）
            EqSlot::Primitive(Primitive::NullFont) => Ok(0),
            // \textfont<n>/...：字体位置读取当前族字体（TeX find_font 语义）
            EqSlot::Primitive(
                Primitive::TextFont | Primitive::ScriptFont | Primitive::ScriptScriptFont,
            ) => {
                let kind = match self.eqtb.slot(csid) {
                    EqSlot::Primitive(Primitive::TextFont) => 0,
                    EqSlot::Primitive(Primitive::ScriptFont) => 1,
                    _ => 2,
                };
                let fam = self.scan_number()?;
                let fam = if (0..=15).contains(&fam) {
                    fam
                } else {
                    let _ = self.sink.write16(format!(
                        "! Bad number ({}).\nI changed this one to zero.\n",
                        fam
                    ));
                    fam.clamp(0, 15)
                };
                Ok(self.math_fonts[kind][fam as usize])
            }
            // TRIP：`\fontdimen6\the\scriptfont2` —— \the 展开为字体选择器
            EqSlot::Primitive(Primitive::The) => {
                let t2 = self
                    .fetch()?
                    .ok_or_else(|| Error::invalid_input("\\the 后缺少内部量"))?
                    .0;
                let csid2 = t2
                    .csid()
                    .ok_or_else(|| Error::invalid_input("\\the 需要内部量参数"))?;
                match self.eqtb.slot(csid2).clone() {
                    EqSlot::Primitive(
                        Primitive::TextFont | Primitive::ScriptFont | Primitive::ScriptScriptFont,
                    ) => {
                        let kind = match self.eqtb.slot(csid2) {
                            EqSlot::Primitive(Primitive::TextFont) => 0,
                            EqSlot::Primitive(Primitive::ScriptFont) => 1,
                            _ => 2,
                        };
                        let fam = self.scan_number()?;
                        let fam = if (0..=15).contains(&fam) {
                            fam
                        } else {
                            let _ = self.sink.write16(format!(
                                "! Bad number ({}).\nI changed this one to zero.\n",
                                fam
                            ));
                            fam.clamp(0, 15)
                        };
                        Ok(self.math_fonts[kind][fam as usize])
                    }
                    _ => self.missing_font_ident(),
                }
            }
            _ => self.missing_font_ident(),
        }
    }

    /// `\hyphenchar<font>=<int>`：设置字体的断字符（TeX assign_font_int；
    /// **恒全局**，同 \fontdimen 臂注；覆盖表存 expander 侧，排版器断字时读取）。
    fn exec_hyphenchar(&mut self) -> Result<()> {
        let font = self.scan_font_ident()?;
        self.expect_equals()?;
        let value = self.scan_number()?;
        // tex.web：字体参数赋值恒全局，不进 save stack（同 \fontdimen 臂注）。
        let _global = self.is_global();
        self.hyphenchars.insert(font, value);
        self.sink.hyphen_char_changed(font, value)?;
        self.finish_assignment();
        Ok(())
    }

    /// TRIP 补全批次：`\skewchar<font>=<num>`：设置字体偏斜字符（恒全局，同上）。
    fn exec_skewchar(&mut self) -> Result<()> {
        let font = self.scan_font_ident()?;
        self.expect_equals()?;
        let value = self.scan_number()?;
        let _global = self.is_global();
        self.skewchars.insert(font, value);
        self.sink.skew_char_changed(font, value)?;
        self.finish_assignment();
        Ok(())
    }

    /// `\delcode<num>=<num>`：设置字符的定界符码（TeX assign_del_code；组内局部）。
    fn exec_delcode(&mut self) -> Result<()> {
        let byte = self.scan_char_code()?;
        let byte = u8::try_from(byte).map_err(|_| Error::invalid_input("\\delcode 字符码越界"))?;
        self.expect_equals()?;
        let value = self.scan_number()?;
        let value = u32::try_from(value)
            .map_err(|_| Error::invalid_input("\\delcode 定界符码越界（24 位）"))?
            & 0x00FF_FFFF;
        let prev = self.delcodes.get(&u32::from(byte)).copied();
        let global = self.is_global();
        if !global && self.group_level > 0 {
            self.save_stack.push((
                self.group_level,
                SavedValue::DelCode { byte, prev },
            ));
        }
        self.delcodes.insert(u32::from(byte), value);
        self.finish_assignment();
        Ok(())
    }

    /// TRIP 冲刺：`\mathcode<8位字符>=<15位值>`：字符数学码赋值
    /// （TeX：mathcode 15 位 = class(3)<<12 + family(4)<<8 + char(8)）。
    fn exec_mathcode(&mut self) -> Result<()> {
        let byte = self.scan_char_code()?;
        let byte = u8::try_from(byte).map_err(|_| Error::invalid_input("\\mathcode 字符码越界"))?;
        self.expect_equals()?;
        let value = self.scan_number()?;
        // tex.web assign_math_code：合法域 0..="8000——"8000（32768）本身
        // 合法且按原值存储（active 旗标，`\mathcode`\ ="8000` 是 fontmath.ltx
        // l.159 起的活动字符惯用法）。越界按 pdfTeX 恢复语义报
        // "! Invalid code (N), should be the range 0..32768." 并跳过赋值
        // （pdfTeX 对拍 g14mc：\mathcode`"="8000 读回 32768；8001 报
        // Invalid code 后作业继续）。此前 & 0x7FFF 掩码把 active 旗标
        // 静默抹零、负值/超界值致致命错。
        if !(0..=0x8000).contains(&value) {
            let _ = self.sink.write16(format!(
                "! Invalid code ({}), should be in the range 0..32768.\n\
                 <to be read again> \nI didn't change it.\n",
                value
            ));
            return Ok(());
        }
        let value = value as u32;
        let prev = self.mathcodes.get(&u32::from(byte)).copied();
        let global = self.is_global();
        if !global && self.group_level > 0 {
            self.save_stack.push((
                self.group_level,
                SavedValue::MathCode {
                    code: u32::from(byte),
                    prev,
                },
            ));
        }
        self.mathcodes.insert(u32::from(byte), value);
        self.finish_assignment();
        Ok(())
    }

    /// XeTeX `\Umathcode <char> [=] <class> <fam> <slot>`：Unicode 数学码赋值。
    ///
    /// 合法范围：char/slot ∈ `0..=0x10FFFF`、class ∈ `0..=7`、fam ∈ `0..=255`。
    /// 8-bit 兼容域（fam ≤ 15 且 slot ≤ 255）复用 `mathcodes: HashMap<u32, u32>` 的
    /// 经典位形 `(class << 12) | (fam << 8) | slot`（GT `xetex -ini`：`\Umathcode97=7 2 98`
    /// 后 `\the\mathcode97` 读回 `29282 = 0x7262`）；超 8-bit 项暂保留原槽以免破坏
    /// TeX82/TFM 数学路径，且无需改动 `.fmt` schema。
    fn exec_umathcode(&mut self) -> Result<()> {
        let ch = self.scan_char_code()?;
        self.expect_equals()?;
        let class = self.scan_number()?;
        let fam = self.scan_number()?;
        let slot = self.scan_number()?;
        if !(0..=0x10_FFFF).contains(&ch)
            || !(0..=7).contains(&class)
            || !(0..=255).contains(&fam)
            || !(0..=0x10_FFFF).contains(&slot)
        {
            let _ = self.sink.write16(format!(
                "! Invalid Umathcode ({ch} = {class} {fam} {slot}).\n\
                 I didn't change it.\n"
            ));
            self.finish_assignment();
            return Ok(());
        }
        let ch = ch as u32;
        let global = self.is_global();
        if fam <= 15 && slot <= 255 {
            let value = ((class as u32) << 12) | ((fam as u32) << 8) | (slot as u32);
            let prev = self.mathcodes.get(&ch).copied();
            if !global && self.group_level > 0 {
                self.save_stack.push((
                    self.group_level,
                    SavedValue::MathCode { code: ch, prev },
                ));
            }
            self.mathcodes.insert(ch, value);
        }
        self.finish_assignment();
        Ok(())
    }

    /// XeTeX `\XeTeXcharclass <char> [=] <class>`：Unicode 字符类赋值（0..=4096，组作用域；4096 为 `char_class_ignored`）。
    fn exec_xetex_charclass(&mut self) -> Result<()> {
        let ch = self.scan_char_code()?;
        let ch_ok = (0..=crate::font::UNICODE_MAX_CHARCODE as i64).contains(&ch);
        if !ch_ok {
            self.report_error(&format!("Bad character code ({ch})."));
        }
        self.expect_equals()?;
        let class = self.scan_number()?;
        let class_ok = (0..=i64::from(XETEX_IGNORED_CLASS)).contains(&class);
        if !class_ok {
            self.report_error(&format!("Bad character class ({class})."));
        }
        let global = self.is_global();
        if ch_ok && class_ok {
            let code = ch as u32;
            let class = class as u16;
            let prev = self.xetex_charclasses.get(&code).copied().unwrap_or(0);
            if global {
                if self.group_level > 0 {
                    self.invalidate_saved_xetex_charclass(code);
                }
            } else if self.group_level > 0 && prev != class {
                self.save_stack.push((
                    self.group_level,
                    SavedValue::XeTeXCharClass {
                        code,
                        prev,
                        retained: false,
                    },
                ));
            }
            if class == 0 {
                self.xetex_charclasses.remove(&code);
            } else {
                self.xetex_charclasses.insert(code, class);
            }
        }
        self.finish_assignment();
        Ok(())
    }

    /// 读取 `\XeTeXcharclass <char>`（整数上下文与 `\the` 共用）。
    fn query_xetex_charclass(&mut self) -> Result<i64> {
        let ch = self.scan_char_code()?;
        if !(0..=crate::font::UNICODE_MAX_CHARCODE as i64).contains(&ch) {
            self.report_error(&format!("Bad character code ({ch})."));
            return Ok(0);
        }
        Ok(i64::from(
            self.xetex_charclasses.get(&(ch as u32)).copied().unwrap_or(0),
        ))
    }

    /// XeTeX `\XeTeXinterchartoks <c1> <c2> [=] <toks>`：类对间 token 列表赋值（组作用域）。
    fn exec_xetex_interchartoks(&mut self) -> Result<()> {
        let c1 = self.scan_number()?;
        let c2 = self.scan_number()?;
        self.expect_equals()?;
        let val = self.scan_toks_rhs()?;
        let global = self.is_global();
        if !(0..=4095).contains(&c1) {
            self.report_error(&format!("Bad character class ({c1})."));
            self.finish_assignment();
            return Ok(());
        }
        if !(0..=4095).contains(&c2) {
            self.report_error(&format!("Bad character class ({c2})."));
            self.finish_assignment();
            return Ok(());
        }
        let pair = (c1 as u16, c2 as u16);
        let prev = self.xetex_interchartoks.get(&pair).cloned();
        if global {
            if self.group_level > 0 {
                self.invalidate_saved_xetex_interchartoks(pair);
            }
        } else if self.group_level > 0 {
            self.save_stack.push((
                self.group_level,
                SavedValue::XeTeXInterCharToks {
                    pair,
                    prev,
                    retained: false,
                },
            ));
        }
        if val.is_empty() {
            self.xetex_interchartoks.remove(&pair);
        } else {
            self.xetex_interchartoks.insert(pair, val);
        }
        self.finish_assignment();
        Ok(())
    }

    /// 读取 `\XeTeXinterchartoks <c1> <c2>`（`\the` 与 toks RHS 共用）。
    fn query_xetex_interchartoks(&mut self) -> Result<TokenArray> {
        let c1 = self.scan_number()?;
        if !(0..=4095).contains(&c1) {
            self.report_error(&format!("Bad character class ({c1})."));
            return Ok(Arc::from(Vec::<Token>::new()));
        }
        let c2 = self.scan_number()?;
        if !(0..=4095).contains(&c2) {
            self.report_error(&format!("Bad character class ({c2})."));
            return Ok(Arc::from(Vec::<Token>::new()));
        }
        Ok(self
            .xetex_interchartoks
            .get(&(c1 as u16, c2 as u16))
            .cloned()
            .unwrap_or_else(|| Arc::from(Vec::<Token>::new())))
    }

    /// XeTeX `\XeTeXcharglyph <char>`：查询当前原生字体中字符的字形索引（0 表示缺失）。
    fn query_xetex_charglyph(&mut self) -> Result<i64> {
        let ch = self.scan_char_code()?;
        if !(0..=crate::font::UNICODE_MAX_CHARCODE as i64).contains(&ch) {
            self.report_error(&format!("Bad character code ({ch})."));
            return Ok(0);
        }
        match self.font_loader.char_glyph(self.cur_font, ch as u32) {
            Some(gid) => Ok(i64::from(gid)),
            None => {
                let name = self.cur_font_external_name();
                self.report_error(&format!(
                    "Cannot use \\XeTeXcharglyph with {name}; not a native platform font."
                ));
                Ok(0)
            }
        }
    }

    /// XeTeX `\XeTeXglyphbounds <edge 1..=4> <gid>`：查询当前原生字体字形边界（sp）。
    fn query_xetex_glyphbounds(&mut self) -> Result<i64> {
        let edge = self.scan_number()?;
        if !(1..=4).contains(&edge) {
            self.report_error("\\XeTeXglyphbounds requires an edge index from 1 to 4;");
            return Ok(0);
        }
        let gid = self.scan_number()?;
        let Ok(gid) = u32::try_from(gid) else {
            return Ok(0);
        };
        match self.font_loader.glyph_bound(self.cur_font, edge as u8, gid) {
            Some(sp) => Ok(sp),
            None => {
                let name = self.cur_font_external_name();
                self.report_error(&format!(
                    "Cannot use \\XeTeXglyphbounds with {name}; not a native platform font."
                ));
                Ok(0)
            }
        }
    }

    /// 当前字体外部名（用于 `\XeTeXcharglyph`/`\XeTeXglyphbounds` 非原生字体报错）。
    fn cur_font_external_name(&self) -> String {
        if self.cur_font == 0 {
            return "nullfont".to_owned();
        }
        self.font_names
            .get(self.cur_font as usize)
            .and_then(|s| s.clone())
            .unwrap_or_else(|| self.font_id_text(self.cur_font).to_owned())
    }

    /// tex.web `find_font_dimen(writing)`（L11251-11268）：扫描 `<num><font>`
    /// 并做参数号判定。`Some((font, num))` = 合法；`None` = 越界（已报错）。
    ///
    /// 判据（tex.web，N 为**该字体**的参数个数，非全局常数）：
    /// - `n<=0` → 越界（`cur_val:=fmem_ptr` → 报错）；
    /// - `n>font_params[f]`：`writing` 且 `f` 是**最后装载的字体** → 扩容放行
    ///   （L11284-11294）；否则越界。读路径永不扩容；nullfont 永不扩容
    ///   （pdfTeX 实测：`\fontdimen20\nullfont` 在它是唯一字体时仍报错）。
    ///
    /// 越界报 `! Font \<id> has only N fontdimen parameters.`（L11276-11282）。
    /// 恢复动作由调用方负责：写路径消费 `= <dimen>`（TRIP L404），读路径给 0。
    fn find_font_dimen(&mut self, writing: bool) -> Result<Option<(u32, u32)>> {
        let num = self.scan_number()?;
        let font = self.scan_font_ident()?;
        let count = self.fontdimen_effective_count(font);
        let in_range = 0 < num
            && num <= i64::from(count)
            || writing && self.fontdimen_may_grow(font);
        if in_range {
            return Ok(Some((font, num as u32)));
        }
        self.report_error(&format!(
            "Font \\{} has only {count} fontdimen parameters.",
            self.font_id_text(font)
        ));
        Ok(None)
    }

    /// 字体当前有效参数个数 = TFM 声明数与**已写入**的最大参数号的较大者。
    ///
    /// tex.web 对最后装载的字体 `\fontdimen n` 会把 `font_params[f]` 永久扩到 n
    /// ——扩过的参数号此后读写合法，与「当前是否仍是最后字体」无关。NTex 的
    /// 覆盖表 [`Expander::fontdimens`] 即扩容记录，无扩容项时回落 TFM 声明数。
    fn fontdimen_effective_count(&mut self, font: u32) -> u32 {
        // TFM loader 未实现 param_count（NoFontLoader 返回 None）时
        // 回落 13（tex.web 对未装载字体槽的分配最小值；expl3 intarray
        // 前兼容旧行为，TFM 可用时按真实值判定）。
        let declared = self.font_loader.param_count(font).unwrap_or(13) as u32;
        // 第九刀：扩容分量走缓存 O(1)（原全表扫描在 expl3 intarray
        // 载入是 O(N²)，见 fontdimens.rs 头注）。
        let grown = self.fontdimens.max_num(font);
        declared.max(grown)
    }

    /// `\fontdimen` 扩容放行判定（tex.web `f=font_ptr` 臂 + nullfont 排除）。
    fn fontdimen_may_grow(&mut self, font: u32) -> bool {
        if font == 0 {
            return false;
        }
        self.font_loader.last_font() == Some(font)
    }

    /// tex.web `font_id_text(f)`：`new_font` 的 `font_id_text(f):=t` —— **定义
    /// 该字体的控制序列名**（exec_font 登记进 [`Expander::font_cs_names`]）；
    /// nullfont → "nullfont"（pdfTeX 实测报 `Font \nullfont has only 7 …`）。
    fn font_id_text(&self, font: u32) -> &str {
        if font == 0 {
            return "nullfont";
        }
        self.font_cs_names
            .get(font as usize)
            .and_then(|s| s.as_deref())
            .unwrap_or("FONT?")
    }

    /// 读取字体参数：覆盖优先，无覆盖回落 TFM 声明值
    /// （tex.web `param_base[f]+n` 直读 `font_info` —— TFM 装载时预填）。
    fn fontdimen(&mut self, font: u32, num: u32) -> i64 {
        if let Some(v) = self.fontdimens.get(font, num) {
            return v;
        }
        self.font_loader.font_param(font, num as usize).unwrap_or(0)
    }
}
