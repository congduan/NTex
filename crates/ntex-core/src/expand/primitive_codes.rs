// ---------- 字符代码原语执行器 ----------

// 从 expand/primitive.rs 迁出的字符 / 代码映射家族方法（catcode / sfcode / lccode
// / roman / char / uppercase / lowercase / case_convert 及其 _tokens 辅助）。
// 沿用项目已有的 "include! 分片" 模式（见 expand/mod.rs 末尾），每片维持独立
// `impl Expander { ... }` 块——Rust 允许同一类型的多个 impl 块分散在不同
// 文件，效果等价于单 impl。

impl Expander {
    fn scan_catcode_table_number(&mut self) -> Result<usize> {
        let n = self.scan_number()?;
        usize::try_from(n).map_err(|_| Error::invalid_input("Invalid \\catcode table."))
    }

    fn ensure_catcode_table_slot(&mut self, idx: usize) {
        if self.catcode_tables.len() <= idx {
            self.catcode_tables.resize_with(idx + 1, || None);
        }
    }

    fn exec_catcodetable(&mut self) -> Result<()> {
        let idx = self.scan_catcode_table_number()?;
        let Some(table) = self.catcode_tables.get(idx).and_then(|t| t.as_ref()) else {
            self.report_error("Invalid \\catcode table.");
            return Ok(());
        };
        self.catcodes.copy_from(table);
        self.finish_assignment();
        Ok(())
    }

    fn exec_init_catcodetable(&mut self) -> Result<()> {
        let idx = self.scan_catcode_table_number()?;
        self.ensure_catcode_table_slot(idx);
        self.catcode_tables[idx] = Some(CatcodeTable::initex());
        self.finish_assignment();
        Ok(())
    }

    fn exec_save_catcodetable(&mut self) -> Result<()> {
        let idx = self.scan_catcode_table_number()?;
        self.ensure_catcode_table_slot(idx);
        self.catcode_tables[idx] = Some(self.catcodes.clone());
        self.finish_assignment();
        Ok(())
    }

    fn exec_catcode(&mut self) -> Result<()> {
        let code = self.scan_char_code()?;
        // A5 全量收口（M9 中文刀 4）：\utfinputmode=1 时字符码上界放宽到
        // 0x10FFFF（>255 走 Unicode 覆盖表）；默认 bytes 模式仍限 0..=255
        // ——报错时机在 `=` 之前（tex.web scan_char_num 语义），TRIP 口径不变。
        let utf8 = self.params.misc[crate::param::MISC_UTF_INPUT_MODE] == 1;
        let cp = if let Ok(b) = u8::try_from(code) {
            b as u32
        } else if utf8 && (0..=crate::font::UNICODE_MAX_CHARCODE as i64).contains(&code) {
            code as u32
        } else {
            return Err(Error::invalid_input("\\catcode 字符码越界"));
        };
        self.expect_equals()?;
        let code_val = self.scan_number()?;
        let cat = match Catcode::from_u8(u8::try_from(code_val).unwrap_or(u8::MAX)) {
            Some(c) => c,
            // TeX assign_catcode（tex.web L3736-3744）：超 0..=15 → "Invalid code" 恢复，
            // 跳过赋值不中断（TRIP L429 `\catcode`\qq1qM=13` 中 scan_int 取 `\1`=49）。
            None => {
                let _ = self.sink.write16(format!(
                    "! Invalid code ({}), should be in the range 0..15.\n\
                     <to be read again> \nI didn't change it.\n",
                    code_val
                ));
                return Ok(());
            }
        };
        let global = self.is_global();
        if cp <= 0xFF {
            let byte = cp as u8;
            if !global && self.group_level > 0 {
                self.save_stack.push((
                    self.group_level,
                    SavedValue::Catcode {
                        byte,
                        prev: self.catcodes.get(byte),
                    },
                ));
            }
            self.catcodes.set(byte, cat);
        } else {
            if !global && self.group_level > 0 {
                self.save_stack.push((
                    self.group_level,
                    SavedValue::UnicodeCatcode {
                        cp,
                        prev: self.catcodes.unicode_codepoint(cp),
                    },
                ));
            }
            self.catcodes.set_codepoint(cp, cat);
        }
        self.finish_assignment();
        Ok(())
    }

    /// `\sfcode<字符>=<值>`：设置字符的 spacefactor（TeX define_char_code 类）。
    fn exec_sfcode(&mut self) -> Result<()> {
        let byte = self.scan_char_code()?;
        let byte = u8::try_from(byte).map_err(|_| Error::invalid_input("\\sfcode 字符码越界"))?;
        self.expect_equals()?;
        let value = self.scan_number()?;
        let value = u32::try_from(value).map_err(|_| Error::invalid_input("\\sfcode 值越界"))?;
        let global = self.is_global();
        if !global && self.group_level > 0 {
            self.save_stack.push((
                self.group_level,
                SavedValue::Sfcode {
                    byte,
                    prev: self.sfcodes[byte as usize],
                },
            ));
        }
        self.sfcodes[byte as usize] = value;
        self.sink.sfcode_changed(byte, value)?;
        self.finish_assignment();
        Ok(())
    }

    /// 查询字符的小写码（0..=255 查数组，>255 查稀疏表）。
    fn get_lccode(&self, cp: u32) -> i64 {
        if cp <= 0xff {
            self.lccodes[cp as usize]
        } else {
            self.unicode_lccodes.get(&cp).copied().unwrap_or(0)
        }
    }

    /// 查询字符的大写码（0..=255 查数组，>255 查稀疏表）。
    fn get_uccode(&self, cp: u32) -> i64 {
        if cp <= 0xff {
            self.uccodes[cp as usize]
        } else {
            self.unicode_uccodes.get(&cp).copied().unwrap_or(0)
        }
    }

    /// `\lccode<char>=<num>`：设置字符的小写码（TeX assign_int；etrip 断字用）。
    /// 字符码接受反引号或寄存器值（如 `\lccode\count20=0`，TeX scan_char_num）。
    fn exec_lccode(&mut self) -> Result<()> {
        let mut code = self.scan_char_code()?;
        let utf8 = self.params.misc[crate::param::MISC_UTF_INPUT_MODE] == 1;
        let max_code = if utf8 {
            crate::font::UNICODE_MAX_CHARCODE as i64
        } else {
            255
        };
        if !(0..=max_code).contains(&code) {
            // TeX scan_char_num：越界报 "Improper \lccode" 并钳制为 0（恢复继续，
            // trip.tex L26 `\lccode256-0`——TRIP 冲刺卡点）。
            let mut msg = "! Improper \\lccode.\n".to_string();
            if let Some((n, line)) = self.error_context() {
                msg.push_str(&format!("l.{n} {line}\n"));
            }
            let _ = self.sink.write16(msg);
            code = 0;
        }
        self.expect_equals()?;
        let value = self.scan_number()?;
        let global = self.is_global();
        if code <= 255 {
            let byte = code as u8;
            if !global && self.group_level > 0 {
                self.save_stack.push((
                    self.group_level,
                    SavedValue::LcCode {
                        byte,
                        prev: self.lccodes[byte as usize],
                    },
                ));
            }
            self.lccodes[byte as usize] = value;
        } else {
            let cp = code as u32;
            let prev = self.unicode_lccodes.get(&cp).copied().unwrap_or(0);
            if !global && self.group_level > 0 {
                self.save_stack
                    .push((self.group_level, SavedValue::UnicodeLcCode { code: cp, prev }));
            }
            if value == 0 {
                self.unicode_lccodes.remove(&cp);
            } else {
                self.unicode_lccodes.insert(cp, value);
            }
        }
        self.finish_assignment();
        Ok(())
    }

    /// TRIP：`\romannumeral<number>`：数字 → 小写罗马数字文本（tex.web
    /// `print_roman_int`；l.94 `\romannumeral1 \gobble`）。非正数 → 空；
    /// **无上限**——tex.web `print_roman_int` 对任意大 n 连续输出 `m`（1000 一次），
    /// TeX82 无 "Roman numeral too large" 错误（那是 LaTeX 计数器 `\Roman` 的
    /// "Counter too large"）。此前 >4999 截断为 4999 是自创偏差：expl3
    /// codepoint 数据装载 `\cs_set_nopar:cpe { l__codepoint_grapheme_
    /// \tex_romannumeral:D "0600 _tl }`（expl3-code l.35711）按字符码构造
    /// cs 名，码点 ≥ 0x1388 的 1235 行全灭。输出字符为 other。
    fn exec_roman_numeral(&mut self) -> Result<()> {
        let out = self.roman_numeral_tokens()?;
        self.emit_tokens(out)
    }

    /// `\romannumeral` 展开 token 计算（exec 与 expand_once 共用；n≤0 → 空列表）。
    fn roman_numeral_tokens(&mut self) -> Result<Vec<Token>> {
        let mut n = self.scan_number()?;
        let mut out = Vec::new();
        if n > 0 {
            const TABLES: [(&str, i64); 13] = [
                ("m", 1000),
                ("cm", 900),
                ("d", 500),
                ("cd", 400),
                ("c", 100),
                ("xc", 90),
                ("l", 50),
                ("xl", 40),
                ("x", 10),
                ("ix", 9),
                ("v", 5),
                ("iv", 4),
                ("i", 1),
            ];
            let mut roman = String::new();
            for (sym, val) in TABLES {
                while n >= val {
                    roman.push_str(sym);
                    n -= val;
                }
            }
            for b in roman.bytes() {
                out.push(Token::char(Catcode::Other, u32::from(b)));
            }
        }
        Ok(out)
    }

    /// TRIP：`\char<num>`：字符码 → 输出 other 字符 token（tex.web scan_char_num；
    /// trip.tex l.195 `A /A\char`A`）。越界 → "! Bad character code (..)." 钳制 0。
    fn exec_char(&mut self) -> Result<()> {
        let toks = self.char_tokens()?;
        self.emit_tokens(toks)
    }

    /// `\char<num>` 展开 token 计算（exec 与 expand_once 共用）。
    ///
    /// 合法上界**由当前字体决定**（[`FontLoader::char_code_limit`]，M9 中文刀 1）：
    /// 8-bit TFM 字体 255——tex.web §1108 的 `! Bad character code (N).` 是
    /// TRIP/ETRIP 硬口径（`reference/trip/tripin.log`、`fixtures/etrip/etrip.log`
    /// 均含 `(256)` 参考块），不可放宽；Unicode 直映字体（OpenType）0x10FFFF，
    /// 对齐 XeTeX，使 `\char"4E00` 可排汉字。无字体（nullfont）时按 255。
    fn char_tokens(&mut self) -> Result<Vec<Token>> {
        let n = self.scan_number()?;
        let font = self.sink.current_font();
        let limit = i64::from(self.font_loader.char_code_limit(font));
        if !(0..=limit).contains(&n) {
            let mut msg = format!("! Bad character code ({n}).\n");
            if let Some((ln, line)) = self.error_context() {
                msg.push_str(&format!("l.{ln} {line}\n"));
            }
            let _ = self.sink.write16(msg);
            return Ok(vec![Token::char(Catcode::Other, 0)]);
        }
        Ok(vec![Token::char(Catcode::Other, n as u32)])
    }
    /// TRIP：`\uppercase<general text>`：展开扫描 general text 后，按 `\uccode` 表
    /// 转换字符 token（tex.web upper_case；trip.tex l.96/97/338）。可展开项
    /// （如 `\number`）在扫描时展开，不可展开原语/组定界原样保留。
    fn exec_uppercase(&mut self) -> Result<()> {
        self.case_convert(true)
    }

    /// TRIP：`\lowercase<general text>`：同 `\uppercase`，按 `\lccode` 表转换。
    fn exec_lowercase(&mut self) -> Result<()> {
        self.case_convert(false)
    }

    fn case_convert(&mut self, upper: bool) -> Result<()> {
        let out = self.case_convert_tokens(upper)?;
        self.emit_tokens(out)
    }

    /// `\uppercase`/`\lowercase` 展开 token 计算（exec 与 expand_once 共用）。
    fn case_convert_tokens(&mut self, upper: bool) -> Result<Vec<Token>> {
        let toks = self.scan_general_text()?;
        let mut out = Vec::with_capacity(toks.len());
        for tok in toks {
            if tok.is_active() {
                if let Some(csid) = tok.csid() {
                    let code = self
                        .intern
                        .name(csid)
                        .strip_prefix("\u{0}A")
                        .and_then(|s| s.chars().next())
                        .map(|c| c as u32);
                    if let Some(code) = code {
                        let nv = if upper {
                            self.get_uccode(code)
                        } else {
                            self.get_lccode(code)
                        };
                        if nv != 0 && nv != i64::from(code) {
                            if let Some(nc) = char::from_u32(nv as u32) {
                                let ncsid = self.intern.intern(&format!("\u{0}A{nc}"));
                                out.push(Token::active_sequence(ncsid));
                                continue;
                            }
                        }
                    }
                }
                out.push(tok);
                continue;
            }
            if let (Some(ch), Some(cc)) = (tok.charcode(), tok.catcode()) {
                let nv = if upper {
                    self.get_uccode(ch)
                } else {
                    self.get_lccode(ch)
                };
                if nv != 0 && nv != i64::from(ch) {
                    out.push(Token::char(cc, nv as u32));
                    continue;
                }
            }
            out.push(tok);
        }
        Ok(out)
    }
}
