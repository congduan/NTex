impl NodeBuilder {
    fn close_paragraph(&mut self) -> Option<i64> {
        let Some(mut children) = self.lists.pop() else {
            return None; // 防御：列表栈异常为空（错误恢复弹栈失衡）
        };
        self.list_modes.pop();
        // 显示公式续排段（math.rs close_math 压的空 Horizontal 列表）在此结束：
        // 清掉 after_display，下一段的 \everypar 才不会被旧标志抑制（LaTeX
        // \@item 先 \par 关续排段再装 \everypar，收尾 \@newlist 才为假）。
        self.math_state.after_display = false;
        while children.last().is_some_and(Node::is_discardable) {
            children.pop();
        }
        if children.is_empty() {
            return None; // 空段落不产生盒子
        }
        // M4-6 断字：patterns 或异常词表非空时对字母 run 插入 discretionary 节点
        if !self.patterns.is_empty() || !self.hyph_exceptions.is_empty() {
            children = self.hyphenate_paragraph(children);
        }
        // M9 中文刀 5：汉字字间断点（`\cjkbreakmode`）
        // 默认关——TeX 原语义里汉字之间既无胶水也无断点，长中文行只能
        // Overfull 出页；打开后在**可断**字间插零宽胶水（含行首/行尾禁则），
        // 折行器据此折行、行盒据其拉伸对齐。与断字同层：都在水平列表完整、
        // 折行尚未开始的当口改列表。
        if self.params.misc[ntex_core::param::MISC_CJK_BREAK_MODE] > 0 {
            children = crate::linebreak::insert_cjk_glue(&children);
        }
        // M9 中文刀 6：行尾挤压（`\cjkbreakmode` 挤压面）——与上面的字间断点
        // 同一开关。断行记账按「行尾闭标点的空白半格不计入行宽」给折行器多
        // 排一个字的余量；装配侧（下方行循环）按同一规则补负 kern，两侧不同
        // 式行宽就差半格。
        let cjk_squeeze = self.params.misc[ntex_core::param::MISC_CJK_BREAK_MODE] > 0;
        // 段落末尾：裁剪尾部可丢弃节点 + 追加 `\parfillskip`（默认 0pt plus 1fil，
        // 末行无限拉伸；`\parfillskip=0pt` 时末行保持自然宽度）。
        // 注意 Params 快照的默认值是 `Glue::new(0,1,0)`——**fil 阶隐含在布局侧**
        // （param.rs:412「布局侧隐含 fil 阶」契约）：stretch≠0 且未显式带高阶时
        // 按 fil 算，显式解析出的高阶（`\parfillskip=0pt plus 2fill`）照抄。
        let pf = self.params.parfillskip;
        let pf_stretch_order = if pf.stretch != 0 && pf.stretch_order == 0 {
            GLUE_ORDER_FIL
        } else {
            pf.stretch_order
        };
        children.push(Node::Glue {
            name: None,
            width: pf.width,
            stretch: pf.stretch,
            shrink: pf.shrink,
            stretch_order: pf_stretch_order,
            shrink_order: pf.shrink_order,
        });
        // \tracingparagraphs（misc 29）：折行追踪输出到转录（tex.web @firstpass 等）
        let tracing = self.params.misc[29] > 0;
        let (lines, trace) = knuth_plass(
            &children,
            self.params.hsize,
            self.params.tolerance,
            self.params.misc[13], // \pretolerance（-1 时跳过第一遍）
            tracing,
            &self.parshape,
            crate::linebreak::LineSkips {
                squeeze: cjk_squeeze,
                ..crate::linebreak::LineSkips::from_glues(
                    self.params.leftskip,
                    self.params.rightskip,
                )
            },
        );
        if tracing && !trace.is_empty() {
            let _ = self.write16(trace);
        }
        // 行间惩罚（tex.web interline_penalty 语义）：除首行外每行前插入
        // \interlinepenalties 数组值（按行序索引，超出用末值；数组空用
        // \interlinepenalty 单值参数）。节点留在列表 → \lastpenalty 可读
        // （ETRIP L1243 \3 检查），断页器也据此决策。
        let interline = self.penalty_arrays[0].clone();
        let interline_default = self.params.interlinepenalty;
        let mut last_natural: Option<i64> = None;
        let old_defer_page_feed = self.page_state.defer_page_feed;
        if self.page_state.pagination && self.lists.len() == 1 {
            self.page_state.defer_page_feed = true;
        }
        for (line_no, &(s, e)) in lines.iter().enumerate() {
            if line_no > 0 {
                let p = lines
                    .get(line_no - 1)
                    .and_then(|&(_, prev_e)| prev_e.checked_sub(1))
                    .and_then(|idx| match children.get(idx) {
                        // 行内强制折行 penalty 只决定 line_break，不应原样升级为页
                        // 构建器的强制断页 penalty；否则 TRIP 中
                        // `\penalty-1000000000` 会抢掉前一行 `\vadjust` 的页断点。
                        Some(Node::Penalty { penalty }) if *penalty > -10_000 => Some(*penalty),
                        _ => None,
                    })
                    .unwrap_or_else(|| {
                        // tex.web L17443-17457：行间惩罚 = interline 数组值
                        // + clubpenalty（仅首边界）+ widowpenalty（仅末边界，
                        // cur_line+2=best_line）。GT probe_cw3 实证：11 行段
                        // 边界序列 16(=inter5+club11),105(disc),5×7,27(=5+widow22)。
                        let mut pen = interline
                            .get((line_no - 1).min(interline.len().saturating_sub(1)))
                            .copied()
                            .unwrap_or(interline_default);
                        if line_no == 1 {
                            pen += self.params.clubpenalty;
                        } else if line_no + 1 == lines.len() {
                            pen += self.params.widowpenalty;
                        }
                        pen
                    });
                self.push_node(Node::Penalty { penalty: p });
            }
            // 断点胶水已在折行时排除；末行保留 \parfillskip（fil 拉伸填满行宽）。
            // discretionary 物化：行首补前一断点的 post、行内用 replace、行尾断点补 pre
            let mut line: Vec<Node> = Vec::new();
            // 行首 `\leftskip`（tex.web：每行行首 leftskip glue——参考行结构
            // `.\glue(\leftskip) 3.0 ...`；此前行盒只有内容缺左右 skip）。
            // 无穷阶必须照抄参数（`\centering` 的 `\leftskip=\@flushglue`
            // = 0pt plus 1fil：阶被压成普通阶会让 fil 拉伸失效）。
            let ls = self.params.leftskip;
            if ls.width != 0 || ls.stretch != 0 || ls.shrink != 0 {
                line.push(Node::Glue {
                    name: Some("leftskip"),
                    width: ls.width,
                    stretch: ls.stretch,
                    shrink: ls.shrink,
                    stretch_order: ls.stretch_order,
                    shrink_order: ls.shrink_order,
                });
            }
            if s > 0 {
                if let Node::Discretionary { post, .. } = &children[s - 1] {
                    line.extend(post.iter().cloned());
                }
            }
            for node in &children[s..e] {
                match node {
                    Node::Discretionary { replace, .. } => line.extend(replace.iter().cloned()),
                    other => line.push(other.clone()),
                }
            }
            if let Some(Node::Discretionary { pre, .. }) = children.get(e) {
                line.extend(pre.iter().cloned());
            }
            // M9 中文刀 6：行尾挤压装配侧——本行行尾是右半空白的闭标点时，
            // 其空白半格以负 kern 让出（与折行记账同式：hpack 据此分摊胶水，
            // 行尾标点墨迹贴向右缘，省下的半格换成行内多排的字）。
            if cjk_squeeze {
                if let Some(half) = crate::linebreak::line_end_squeeze_discount(&children, s, e) {
                    line.push(Node::Kern { width: -half });
                }
            }
            // 行尾 `\rightskip`（tex.web：每行行尾 rightskip glue——末行的
            // \parfillskip 在 children 内、rightskip 在其后；参考 `.\\glue(\\rightskip) 0.0`）
            let rs = self.params.rightskip;
            if rs.width != 0 || rs.stretch != 0 || rs.shrink != 0 {
                line.push(Node::Glue {
                    name: Some("rightskip"),
                    width: rs.width,
                    stretch: rs.stretch,
                    shrink: rs.shrink,
                    stretch_order: rs.stretch_order,
                    shrink_order: rs.shrink_order,
                });
            }
            // tex.web line_break：hpack 在 adjust_tail≠null 时把行内 ins/mark/
            // adjust 节点剥出（@<Transfer node |p| to the adjustment list@>），
            // 行盒封装后紧跟其材料——`\insert`/`\vadjust` 落在段落竖列表里才到得了
            // 断页器（留在行盒内则 shipout 时被跳过）。
            let mut adjustments: Vec<Node> = Vec::new();
            let mut line_nodes = Vec::with_capacity(line.len());
            for node in line {
                match node {
                    n @ Node::Ins { .. } => adjustments.push(n),
                    Node::Adjust { body } => adjustments.extend(std::rc::Rc::unwrap_or_clone(body.children)),
                    other => line_nodes.push(other),
                }
            }
            let line = line_nodes;
            // 行宽/左缩进按行号取（tex.web §17425-17436：`\parshape` 第 n 项，
            // 超出取末项；无形状 = `\hsize`/0）。缩进烘焙进行盒 `shift_amount`。
            let cur_width = parshape_line_width(&self.parshape, self.params.hsize, line_no + 1);
            let cur_indent = parshape_line_indent(&self.parshape, line_no + 1);
            last_natural = Some(hbox_dimensions(&line).width);
            // 折行警告（tex.web §922-930）：行自然宽超行宽且**收缩不足**才 Overfull
            // ——tex.web 的 overfull 判定是行 badness 达 inf_bad（收缩/拉伸无法容纳），
            // 而非"自然宽 > 行宽"：glue 收缩能把超宽压回行宽时（badness 有限）
            // 不算 overfull。故此处需比较超宽量与该行 glue 总可收缩量。
            // `(<超宽> too wide) in paragraph at lines <a>--<b>`（\par 行号；
            // 段落开始行暂用 \par 行——单行段落精确，跨行段落待 D 组行号追踪）。
            let natural = hbox_dimensions(&line).width;
            if natural > cur_width {
                // 行总可收缩量（普通阶 shrink_order==0；高阶 shrink 不参与有限行）
                let mut shrinkable = 0i64;
                for node in &line {
                    if let Node::Glue {
                        shrink,
                        shrink_order: 0,
                        ..
                    } = node
                    {
                        shrinkable += *shrink;
                    }
                }
                let over = natural - cur_width;
                if over > shrinkable {
                    let _ = self.write16(format!(
                        "Overfull \\hbox ({} too wide) in paragraph at lines {}--{}\n",
                        ntex_core::register::format_dimen(over),
                        self.last_par_line,
                        self.last_par_line
                    ));
                }
            }
            // 行盒 = `\hbox to <行宽>`（tex.web line_break：恰好行宽，胶水拉伸/收缩）
            let mut lb = hpack(&line, cur_width);
            lb.shift = cur_indent;
            self.push_box(Node::Box(lb));
            // 本行 insert/adjust 材料紧贴本行行盒之后（GT gta/gtb pdftotext
            // 逐页实证：-5000 页含产生它的行的行盒——vadjust 随折行归属该行，
            // 断页时材料与行盒同页点火）。此前「挂起到下一行盒后」错位一行：
            // -5000 落到空页被丢（page_contents<box_there 丢 penalty 臂）。
            for a in adjustments.drain(..) {
                self.push_node(a);
            }
        }
        self.page_state.defer_page_feed = old_defer_page_feed;
        if self.page_state.pagination && self.mode() == Mode::Vertical && self.lists.len() == 1 {
            self.feed_page_builder_once();
        }
        last_natural
    }

    /// M4-6 断字：对连续字母 run（同字体、ASCII 字母）调用模式表计算断点，
    /// 在断点后插入 discretionary 节点（`pre` 为连字符，`post`/`replace` 为空——
    /// 字母留在主列表，未断时连字符不计宽，断点处行尾补连字符）。
    ///
    /// `\lefthyphenmin`/`\righthyphenmin` 过滤（tex.web §924 `hyphenate` 的
    /// `found:` 标签）：断点 `j`（`j` = 断点左侧字母数）仅在
    /// `l_hyf <= j <= hn - r_hyf` 时保留，异常词表与模式表**同受此限**——
    /// tex.web 两条路径都汇到同一个 `found:`，先 `hyf[0..l_hyf-1]:=0`
    /// 再 `hyf[hn-j]:=0 (j=0..r_hyf-1)`。故 `\hyphenation{-abcde-}` 标出的
    /// 词首/词尾断点在 `l_hyf,r_hyf >= 1` 时一律被清掉（`l_hyf` 经 `norm_min`
    /// 钳到 `>= 1`，词首断点恒不可达）；词长 `hn < l_hyf + r_hyf` 直接不断字。
    fn hyphenate_paragraph(&self, children: Vec<Node>) -> Vec<Node> {
        // tex.web `norm_min`：`<=0` → 1、`>=63` → 63（见 §927）
        let norm_min = |v: i64| -> usize { v.clamp(1, 63) as usize };
        let l_hyf = norm_min(self.params.misc[ntex_core::param::MISC_LEFT_HYPHEN_MIN]);
        let r_hyf = norm_min(self.params.misc[ntex_core::param::MISC_RIGHT_HYPHEN_MIN]);
        let mut out: Vec<Node> = Vec::with_capacity(children.len());
        let n = children.len();
        let mut i = 0;
        while i < n {
            // 收集字母 run [i, j)
            let run_start = i;
            if let Node::Char { font, charcode, .. } = &children[i] {
                if is_alpha(*charcode) {
                    let run_font = *font;
                    let mut j = i + 1;
                    while j < n {
                        match &children[j] {
                            Node::Char { font: f, charcode: c, .. }
                                if *f == run_font && is_alpha(*c) =>
                            {
                                j += 1;
                            }
                            _ => break,
                        }
                    }
                    let letters: Vec<u8> = children[run_start..j]
                        .iter()
                        .map(|node| match node {
                            Node::Char { charcode, .. } => *charcode as u8,
                            _ => unreachable!("run 内必为 Char"),
                        })
                        .collect();
                    let hn = letters.len();
                    // tex.web @<Try to hyphenate...@>（L17540-17550）：断字只在
                    // 「胶水断点之后」发起，向词首回扫途中遇到非 char/ligature/
                    // normal kern/whatsit 节点（math_node、盒子、disc、penalty…）
                    // 或列表头一律 `goto done1` 放弃。故段首单词、紧贴公式/
                    // 盒子的字母串不断字——`$warmup\_steps$` 里 `_` 的规则盒
                    // 夹出的 `steps` 此前被断成 `st-eps` 折行溢出（GT 整体挪行）。
                    let eligible = Self::hyph_eligible(&children, run_start);
                    // 异常词优先（精确匹配小写字母）；否则走模式表
                    let raw = match (eligible, self.exception_breaks(&letters)) {
                        (_, Some(b)) => b,
                        (false, None) => Vec::new(),
                        (true, None) if hn < l_hyf + r_hyf => Vec::new(), // 词过短：tex.web `hn<l_hyf+r_hyf`
                        (true, None) => self.patterns.hyphenate(&letters),
                    };
                    // tex.web `found:`：仅保留 `l_hyf <= j <= hn - r_hyf`
                    let breaks: Vec<usize> = raw
                        .into_iter()
                        .filter(|&j| j >= l_hyf && j + r_hyf <= hn)
                        .collect();
                    let hyphenchar = self.effective_hyphenchar(run_font);
                    let mut bi = 0;
                    for (k, node) in children[run_start..j].iter().enumerate() {
                        out.push(node.clone());
                        // 断点 = 第 k 个字母之后（位置 k+1）：插入 discretionary；
                        // hyphenchar 缺失（<0 或字形不在）→ 整词禁断（tex.web
                        // §hyphenate `hyf_char<0 → goto done1`）。
                        if let Some(hc) = hyphenchar {
                            if bi < breaks.len() && breaks[bi] == k + 1 {
                                out.push(self.make_discretionary(run_font, hc));
                                bi += 1;
                            }
                        }
                    }
                    i = j;
                    continue;
                }
            }
            out.push(children[i].clone());
            i += 1;
        }
        out
    }

    /// tex.web @<Skip to node |ha|...@>（L17516-17534）：从词首回扫到断点胶水，
    /// 途中只准经过 ligature、normal kern、whatsit 与 `lc_code=0` 的字符；
    /// 遇到其他节点（math_node、盒子、disc、penalty…）→ `done1` 整词禁断。
    ///
    /// 此处只收口**数学/盒子邻接**这一支（`\mathon`/`\mathoff`/盒节点紧跟的
    /// 字母串）：`$warmup\_steps$` 里 `\_` 的规则盒夹出的 `steps` 曾被断成
    /// `st-eps` 折行溢出（GT 把整个公式盒挪到下一行）。tex.web 的其余回扫
    /// 分支（段首单词、紧贴 disc/penalty 的字母串也禁断）**未落地**——NTex
    /// 的断字覆盖不及 GT（如 `positions` 一词无断点），靠宽松规则补偿；
    /// 完整落地实测在本样张上多出 7 处 Overfull，登记 KNOWN-SIMPLIFICATIONS 另案。
    fn hyph_eligible(children: &[Node], run_start: usize) -> bool {
        !matches!(
            children.get(run_start.wrapping_sub(1)),
            Some(Node::MathOn { .. }) | Some(Node::MathOff { .. }) | Some(Node::Box(_))
        )
    }

    /// 异常词表查词：小写字母精确匹配 → 返回其允许断点（可含 0 = 词首、len = 词尾，
    /// 由调用方的 `l_hyf`/`r_hyf` 过滤，与 tex.web `found:` 同口径）。
    fn exception_breaks(&self, letters: &[u8]) -> Option<Vec<usize>> {
        self.hyph_exceptions
            .iter()
            .find(|(w, _)| w.as_slice() == letters)
            .map(|(_, b)| b.clone())
    }

    /// 当前字体有效 `\hyphenchar`；负值或超出字符码上限时禁用自动断字。
    fn effective_hyphenchar(&self, font: FontId) -> Option<u32> {
        let v = self
            .hyphenchars
            .get(&font.0)
            .copied()
            .unwrap_or_else(|| self.fonts.hyphenchar(font));
        u32::try_from(v).ok().filter(|&c| self.fonts.char_exists(font, c))
    }

    /// 断字 discretionary 节点：`pre` = 当前字体 hyphenchar，当前 run 字体度量，
    /// `post`/`replace` 为空（字母留在主列表）。
    fn make_discretionary(&self, font: FontId, hyphenchar: u32) -> Node {
        let (w, h, d) = self.fonts.metrics(font, hyphenchar);
        Node::Discretionary {
            pre: vec![Node::Char {
                font,
                charcode: hyphenchar,
                width: w,
                height: h,
                depth: d,
            }],
            post: Vec::new(),
            replace: Vec::new(),
        }
    }
}
