// pdfTeX 图片三原语（\includegraphics 图片管线 Step A）+ PDF 变换栈
// （\includegraphics 图片管线 Step B）。
//
// 主题：\pdfximage（读图定自然尺寸 + 登记 xobject + 置 \pdflastximage）、
// \pdflastximage（misc 67）、\pdfrefximage（零墨占位盒 + 图片 special 拼进
// 当前列表）、\pdfsave/\pdfsetmatrix/\pdfrestore（PDF 变换栈，只取对角缩放）。
//
// 为什么是这几者：graphicx 在 PDF 模式驱动（pdftex.def）下，图的自然尺寸
// **只**来自引擎——`\Gread@@pdftex` 执行 `\pdfximage{文件}` 后
// `\setbox\@tempboxa=\hbox{\pdfrefximage\pdflastximage}` 再读 \wd/\ht
// （pdftex.def L296-301）。不实现它们，`\includegraphics` 拿不到任何尺寸。
//
// Step B 口径（位图真嵌入）：
// - 占位盒仍**零墨**且保持**自然尺寸**——`\hbox{\kern W \vrule width 0pt
//   height H depth 0pt}`。保持自然尺寸是硬要求：pdftex.def 的实际包含结构
//   是 `\hbox{\Gscale@box{sx}[sy]{\pdfrefximage..}}`，\Gscale@box 以
//   `\hb@xt@ sx\wd\z@` 定外盒宽——\wd\z@ 必须是自然宽，缩放比才对。
// - 视觉由图片 special 携带：`\pdfrefximage` 在占位盒 token 之前向 sink 发
//   一个 `ntex-image` whatsit（DVI 侧落 xxx 载荷、ntex-pdf 侧读它写 Image
//   XObject）。载荷带**自然尺寸**；锚点 = whatsit 的 DVI 当前点 = 盒参考点
//   = 图左下角（DVI y 向下，图在基线上方）。
// - 缩放（scale=/width=/height= 走 \Gscale@box → \pdfsave\pdfsetmatrix..
//   \pdfrestore）**不能**在 \pdfrefximage 时刻取——\Gscale@box 先排内容盒
//   后开矩阵域，CTM 生效在 `\copy` 重放时。所以三原语只发 `ntex-ctm` 标记
//   whatsit，缩放由 DVI 写出器在标记处维护、对 `ntex-image` 载荷就地乘出
//   显示尺寸（见 ntex-dvi `Writer::special`）。
//
// 维护约定（与 expand/mod.rs 既有 include! 链一致）：
// - 仅 `impl Expander { ... }` 块 + 文件级自由函数，无 use / 无模块声明；
// - 入口由 `primitive.rs` 主 match 委托。

impl Expander {
    fn exec_pdf_obj(&mut self) -> Result<()> {
        if self.scan_keyword(|w| w == "reserveobjnum")?.is_some() {
            self.pdf_last_obj += 1;
            return Ok(());
        }
        if self.scan_keyword(|w| w == "useobjnum")?.is_some() {
            let id = self.scan_number()?;
            self.pdf_last_obj = self.pdf_last_obj.max(id);
        } else {
            self.pdf_last_obj += 1;
        }
        if self.scan_keyword(|w| w == "stream")?.is_some()
            && self.scan_keyword(|w| w == "attr")?.is_some()
        {
            let _ = self.scan_group_contents(None)?;
        }
        let _ = self.scan_group_contents(None)?;
        self.sink.special("PDF-PRIMITIVE-STUB pdfobj".to_owned())
    }

    fn exec_pdf_xform(&mut self) -> Result<()> {
        loop {
            if self.scan_keyword(|w| matches!(w, "attr" | "resources"))?.is_some() {
                let _ = self.scan_group_contents(None)?;
            } else { break; }
        }
        let _ = self.scan_number()?;
        self.pdf_last_xform += 1;
        self.sink.special("PDF-PRIMITIVE-STUB pdfxform".to_owned())
    }

    /// `\pdfliteral[ origin | page | direct ]⟨general text⟩`（pdfTeX 手册
    /// §pdfliteral：三关键字互斥，origin 为默认）。
    ///
    /// 载荷模式标记（渲染端 `ntex-pdf` `parse_literal_special` 消费）：
    /// - origin（默认）：`ntex-pdf-literal <data>`——渲染时写**裸**
    ///   `1 0 0 1 dx dy cm` 锚（不包 q/Q；GT 铁证：pdfTeX 内容流
    ///   `1 0 0 1 99.397 759.927 cm / 0.5 0 0 RG / 1 0 0 1 -99.397 … cm`），
    ///   平移跨 literal 持久累积、绝对坐标操作前累计取负复位；
    /// - direct / page：`ntex-pdf-literal-direct|page <data>`——独立标签防
    ///   「正文数据恰好以 direct 开头」歧义，渲染时原样写内容流。
    ///   page 模式的「页级隔离」暂不实现（简化：与 direct 同为就地写流），
    ///   登记在 docs/KNOWN-SIMPLIFICATIONS.md。
    fn exec_pdf_literal(&mut self) -> Result<()> {
        let mode = if self.scan_keyword(|w| w == "origin")?.is_some() {
            ""
        } else if self.scan_keyword(|w| w == "page")?.is_some() {
            "-page"
        } else if self.scan_keyword(|w| w == "direct")?.is_some() {
            "-direct"
        } else {
            ""
        };
        let toks = self.scan_group_contents(None)?;
        let data = self.expand_to_string(&toks)?;
        self.sink
            .special(format!("ntex-pdf-literal{mode} {data}"))
    }

    fn exec_pdf_page_resources(&mut self) -> Result<()> {
        self.pdf_page_resources = self.scan_group_contents(None)?;
        Ok(())
    }

    /// `\pdfinfo{...}`：pdfTeX 扫一个 general text 组；NTex DVI 路径只保留
    /// stub 标记。GT 对拍（2026-10-04）：组后 token 立即可见。
    fn exec_pdf_info(&mut self) -> Result<()> {
        let _ = self.scan_group_contents(None)?;
        self.sink.special("PDF-PRIMITIVE-STUB pdfinfo".to_owned())
    }

    /// `\pdfcatalog⟨general text⟩[ openaction ⟨action spec⟩ ]`（pdfTeX 手册）。
    ///
    /// 组后可选 `openaction` 子句（hyperref `\PDF@SetupDoc` 实证：hpdftex.def
    /// L535 `openaction goto page\@pdfstartpage{\@pdfstartview}` 紧跟
    /// `\pdfcatalog{...}`）。pdfTeX 语义 = 吞参数产文档级 /OpenAction；
    /// NTex 只登记不产 PDF 对象，但**必须完整吞参**——漏吞让 `openaction
    /// goto page1{/Fit}` 残流被排版成正文（beamer 最小文档 PDF 文本层泄漏
    /// 实锤，GT pdflatex 同文档无此文本）。动作规格：`goto page⟨int⟩⟨group⟩`、
    /// `goto name⟨general text⟩` 等，这里按关键字+实参统一吞掉。
    fn exec_pdf_catalog(&mut self) -> Result<()> {
        let _ = self.scan_group_contents(None)?;
        if self.scan_keyword(|w| w == "openaction")?.is_some() {
            let _ = self.scan_keyword(|w| w == "goto")?.is_some();
            // 关键字只扫一次并按命中分支吞实参——重复 scan_keyword 同一词
            // 第二次必不命中（第一次已消费），曾把 `goto page 1{/Fit}` 的
            // 数字实参漏给组扫描器（Missing { inserted，hyperref 实测回归）。
            if self.scan_keyword(|w| w == "page")?.is_some() {
                let _ = self.scan_number()?;
                let _ = self.scan_group_contents(None)?;
            } else {
                // goto name{...} 与未知动作形态：一律按组实参吞
                //（clippy identical-blocks：name 臂与兜底同为 scan_group_contents）
                let _ = self.scan_keyword(|w| w == "name")?.is_some();
                let _ = self.scan_group_contents(None)?;
            }
        }
        self.sink
            .special("PDF-PRIMITIVE-STUB pdfcatalog".to_owned())
    }

    /// `\pdfcolorstack<n> push{...}|set{...}|pop|current`。
    ///
    /// hyperref/colorlinks 主要走 `push{color}`/`pop`。pdfTeX 允许颜色栈编号后接
    /// 关键字；`push`/`set` 后必须跟一个平衡组，`pop` 无组。这里不维护真实颜色
    /// 栈，只发标记给后端将来选择性消费。
    fn exec_pdf_colorstack(&mut self) -> Result<()> {
        let stack = self.scan_number()?;
        let op = self
            .scan_keyword(|w| matches!(w, "push" | "pop" | "set" | "current"))?
            .unwrap_or_else(|| "push".to_owned());
        if matches!(op.as_str(), "push" | "set") {
            let _ = self.scan_group_contents(None)?;
        }
        self.sink
            .special(format!("PDF-PRIMITIVE-STUB pdfcolorstack {stack} {op}"))
    }

    /// `\pdfdest name{...}|num<n> <view>`。
    ///
    /// GT 对拍：`name{abc} xyz`、`name{abc} fit`、`num 3 xyz`、`fitr`+4 dimen
    /// 都完整吞参后继续。真实 PDF 命名目的地（超链接 GoTo 落点）：载荷
    /// `ntex-pdfdest\t<name|num>\t<字节长>\t<值>`（字段以制表符分隔、值前置
    /// 字节长度——`\catcode`\^^I=12` 能让 TeX 输出流里出现真实 tab，单靠
    /// 分隔符不可逆），由 `ntex-pdf` 写成 `/Names /Dests` 名树条目。视图词
    /// 仍完整吞参（当前目的地统一写 `/XYZ` 当前点，见 KNOWN-SIMPLIFICATIONS）。
    fn exec_pdf_dest(&mut self) -> Result<()> {
        let (kind, value) = if self.scan_keyword(|w| w == "name")?.is_some() {
            let toks = self.scan_group_contents(None)?;
            ("name", self.expand_to_string(&toks)?)
        } else if self.scan_keyword(|w| w == "num")?.is_some() {
            ("num", self.scan_number()?.to_string())
        } else {
            return Err(Error::invalid_input(
                "\\pdf primitive: expected name or num",
            ));
        };
        self.consume_pdf_view_spec()?;
        self.sink
            .special(format!("ntex-pdfdest\t{kind}\t{}\t{value}", value.len()))
    }

    /// `\pdfstartlink [attr{...}] <action>`。
    ///
    /// 这是本族最复杂的文法。GT 对拍（2026-10-04）：水平模式下常见
    /// `attr{...} goto name{...}`、`user{...}`、`goto page <n>{...}` 均在 action
    /// 后把后续 token 留给正文；未知 action 报 "action type missing"。
    ///
    /// 内部链接（`goto name/num/page`，无 `file`）发真实载荷
    /// `ntex-pdfstartlink\t<kind>\t<字节长>\t<目标>\t<字节长>\t<attr>`（长度
    /// 前缀同 `\pdfdest`），`\pdfendlink` 发 `ntex-pdfendlink`，由 `ntex-pdf`
    /// 在起止点之间合成 `/Subtype /Link` 注释；`user{...}`（表单域）、
    /// `thread`、`goto file{...}`（远程跳转，未实现 `/GoToR`）等形态发
    /// `ntex-pdfstartlink-stub` 占位标记（与 `\pdfendlink` 成对，不产注释，
    /// 也不会误闭合外层真实链接）。
    fn exec_pdf_startlink(&mut self) -> Result<()> {
        let mut attr = String::new();
        loop {
            if self.scan_keyword(|w| w == "attr")?.is_some() {
                let toks = self.scan_group_contents(None)?;
                attr = self.expand_to_string(&toks)?;
                continue;
            }
            if self
                .scan_keyword(|w| w == "width" || w == "height" || w == "depth")?
                .is_some()
            {
                let _ = self.scan_dimen()?;
                continue;
            }
            break;
        }
        if self.scan_keyword(|w| w == "user")?.is_some() {
            let _ = self.scan_group_contents(None)?;
        } else if let Some(action) = self.scan_keyword(|w| matches!(w, "goto" | "thread"))? {
            if action == "goto" {
                if let Some((kind, value)) = self.scan_pdf_link_target()? {
                    self.sink.special(format!(
                        "ntex-pdfstartlink\t{kind}\t{}\t{value}\t{}\t{attr}",
                        value.len(),
                        attr.len()
                    ))?;
                    return Ok(());
                }
            } else {
                self.consume_pdf_link_target()?;
            }
        } else {
            return Err(Error::invalid_input("\\pdfstartlink: action type missing"));
        }
        self.sink.special("ntex-pdfstartlink-stub".to_owned())
    }

    /// `\pdfendlink`：无参数，结束当前链接矩形。
    fn exec_pdf_endlink(&mut self) -> Result<()> {
        self.sink.special("ntex-pdfendlink".to_owned())
    }

    /// `\pdfoutline [attr ⟨general text⟩] [count ⟨number⟩] ⟨action⟩ {⟨title⟩}`
    ///（pdfTeX 手册 §outlines）。
    ///
    /// hyperref 实际发射序与手册**相反**（hpdftex.def L1811 `\Hy@OutlineName`：
    /// `\pdfoutline goto name{#2}count#3{#4}`——goto 在前、count 在后），所以
    /// attr/count/action 不按固定序而按弹性关键字循环扫描，两形态都收。
    /// action 与 `\pdfstartlink` 同构（goto/user × file/name/num/page），复用
    /// `consume_pdf_link_target`；循环退出后的下一个组固定为 title 文本。
    /// DVI 无 outline 对象：只发 stub 标记，不收 token 进正文流。
    fn exec_pdf_outline(&mut self) -> Result<()> {
        loop {
            if self.scan_keyword(|w| w == "attr")?.is_some() {
                let _ = self.scan_group_contents(None)?;
                continue;
            }
            if self.scan_keyword(|w| w == "count")?.is_some() {
                let _ = self.scan_number()?;
                continue;
            }
            if self.scan_keyword(|w| w == "user")?.is_some() {
                let _ = self.scan_group_contents(None)?;
                continue;
            }
            if self
                .scan_keyword(|w| matches!(w, "goto" | "thread"))?
                .is_some()
            {
                self.consume_pdf_link_target()?;
                continue;
            }
            break;
        }
        let _ = self.scan_group_contents(None)?; // {title}
        self.sink
            .special("PDF-PRIMITIVE-STUB pdfoutline".to_owned())
    }

    /// `\pdfsave`：变换域开括号。以 `ntex-ctm` 标记 whatsit 落进当前列表——
    /// **不是**引擎侧状态：graphicx 的 \Gscale@box 先排内容盒（`\pdfrefximage`
    /// 在此执行、CTM 尚未生效）后开矩阵域再 `\copy` 重放，所以缩放语义只能
    /// 在**重放侧**（DVI 写出器走到这些标记时）生效，见 ntex-dvi `Writer::special`。
    fn exec_pdf_save(&mut self) -> Result<()> {
        self.sink.special("ntex-ctm push".to_owned())
    }

    /// `\pdfsetmatrix{a b c d}`：矩阵乘入当前变换域（矩阵项是小数字面量，
    /// ⟨general text⟩ 展开后取串解析）。DVI 无矩阵，只保留对角缩放分量
    /// （a→sx、d→sy；pdftex.def 实际只发 `{sx 0 0 sy}`；angle= 的旋转矩阵
    /// 退化为 cos 缩放是已记录的限制）。
    fn exec_pdf_setmatrix(&mut self) -> Result<()> {
        let toks = self.scan_group_contents(None)?;
        let text = self.expand_to_string(&toks)?;
        let nums: Vec<&str> = text.split_whitespace().take(4).collect();
        let mut m = [1.0f64; 4];
        for (i, tok) in nums.iter().enumerate() {
            if let Ok(v) = tok.parse::<f64>() {
                m[i] = v;
            }
        }
        self.sink
            .special(format!("ntex-ctm matrix {} {} {} {}", m[0], m[1], m[2], m[3]))
    }

    /// `\pdfrestore`：变换域闭括号（失衡保底由 DVI 写出器负责）。
    fn exec_pdf_restore(&mut self) -> Result<()> {
        self.sink.special("ntex-ctm pop".to_owned())
    }

    /// `\pdfximage⟨attr{..}⟩⟨page n⟩⟨页面盒词⟩⟨硬边界词⟩{文件}`（pdfTeX §图片包含）。
    ///
    /// 前缀关键字按 pdfTeX 1.40 语法扫描（pdftex.def 实际只发
    /// `attr{..}`/`page ⟨n⟩`/`cropbox` 族词；beamer 的 `\\pgfdeclareimage`
    /// 发 `width ⟨dimen⟩ height ⟨dimen⟩` 硬边界 + `attr{..}`）。attr 的组内容
    /// Step A 不解读；page 与页面盒词只消费；硬边界（width/height/depth）
    /// 按 pdfTeX 语义登记——图缩放进给定矩形（保持纵横比，仅给一维按该维
    /// 精确缩放；depth 把图抬升、盒高相应减小），在 `\pdfrefximage` 合成
    /// 占位盒时生效。
    fn exec_pdf_ximage(&mut self) -> Result<()> {
        let mut hard: (i64, i64, i64) = (0, 0, 0);
        loop {
            if self.scan_keyword(|w| w == "attr")?.is_some() {
                // `attr{/Decode[..] /Group<</S/Transparency..>>}`：整组吃掉。
                let _ = self.scan_group_contents(None)?;
                continue;
            }
            if self.scan_keyword(|w| w == "width")?.is_some() {
                hard.0 = self.scan_dimen()?;
                continue;
            }
            if self.scan_keyword(|w| w == "height")?.is_some() {
                hard.1 = self.scan_dimen()?;
                continue;
            }
            if self.scan_keyword(|w| w == "depth")?.is_some() {
                hard.2 = self.scan_dimen()?;
                continue;
            }
            if self.scan_keyword(|w| w == "page")?.is_some() {
                let _ = self.scan_number()?;
                continue;
            }
            if self
                .scan_keyword(|w| {
                    matches!(
                        w,
                        "mediabox"
                            | "cropbox"
                            | "artbox"
                            | "trimbox"
                            | "boundingbox"
                            | "interpolate"
                            | "keepopen"
                            | "alwaysreload"
                            | "none"
                    )
                })?
                .is_some()
            {
                continue;
            }
            break;
        }
        // 文件名：花括号组内容**展开后**取串（pdftex.def 传 `\Gin@base\Gin@ext`，
        // 扫描组时是两个未展开 cs）。
        let toks = self.scan_group_contents(None)?;
        let name = self.expand_to_string(&toks)?;
        let data = self
            .vfs
            .read(&name)
            .map_err(|e| Error::io("VFS 读取", name.clone(), e))?
            .ok_or_else(|| {
                Error::invalid_input(format!("\\pdfximage: file not found: `{name}'"))
            })?;
        let Some((w, h)) = image_natural_size(&data) else {
            return Err(Error::invalid_input(format!(
                "\\pdfximage: 无法识别图片尺寸（PNG IHDR / PDF /MediaBox / EPS %%BoundingBox）：`{name}'"
            )));
        };
        self.pdf_xobjects.push(PdfXImage {
            natural_w: w,
            natural_h: h,
            name,
            hard: if hard == (0, 0, 0) { None } else { Some(hard) },
        });
        self.params.misc[crate::param::MISC_PDF_LAST_XIMAGE] = self.pdf_xobjects.len() as i64;
        Ok(())
    }

    /// `\pdfrefximage⟨id⟩`：把 xobject `id` 的占位盒 + 图片 special 拼进当前列表。
    ///
    /// 两个产物，顺序敏感：
    /// 1. `ntex-image` whatsit（Step B 载荷）：先发——它进当前列表时 DVI 当前点
    ///    恰是后续占位盒的参考点（= 图左下角）。载荷
    ///    `ntex-image <自然宽 sp> <自然高 sp> <名字节数> <名>`；**显示尺寸**
    ///    （scale= 等缩放后）由 DVI 写出器乘上当前变换域（`ntex-ctm` 标记，
    ///    见 exec_pdf_save 注释与 ntex-dvi `Writer::special`）。
    /// 2. `\hbox{\kern Wsp \vrule width 0pt height Hsp depth 0pt}` 占位盒
    ///    回灌输入执行——**自然尺寸**（\Gscale@box 以 sx\wd\z@ 定外盒宽，
    ///    \wd\z@ 必须自然宽）。宽=图宽（kern 贡献，不引胶水故无 Underfull）、
    ///    高=图高（零宽 rule 的竖直贡献）、深=0。
    fn exec_pdf_ref_ximage(&mut self) -> Result<()> {
        let id = self.scan_number()?;
        // id 从 1 起（0 = 无图，pdfTeX 同口径）；越界/0 → pdfTeX 同文报错
        let img = if id >= 1 {
            self.pdf_xobjects.get((id - 1) as usize)
        } else {
            None
        };
        let Some(img) = img else {
            return Err(Error::invalid_input(format!(
                "\\pdfrefximage: invalid image id `{id}'"
            )));
        };
        // 硬边界（width/height/depth）在占位盒生效（各向异性替换 + depth 切
        // 总高）；无硬边界 = 自然尺寸、深 0。GT（pdftex 实测八组，见
        // PdfXImage::placed_box 文档）：`width 14pt depth 2pt` → 盒
        // [14pt][5pt][2pt]；`width 14pt height 12pt` → [14pt][12pt][0]。
        let (bw, bh, bd) = img.placed_box();
        let name = img.name.clone();
        // Step B 载荷：宽 = 盒宽、盒高/盒深分开给（图底画到基线下盒深处，
        // GT 渲染探针 /tmp/r21b/gt-pos2.tex：[14][3][2] 盒 → 图高 5pt、
        // 底边基线下 2pt）。载荷 5 字段 = `ntex-image <宽> <盒高> <盒深>
        // <名长> <名>`；无硬边界时盒深 0、第三字段为 0（历史两字段口径的
        // 消费端按旧 4 字段解析仍兼容——见 ntex-pdf/wasm 解析器旧版容错）。
        self.sink
            .special(format!("ntex-image {bw} {bh} {bd} {} {name}", name.len()))?;
        let mut toks: Vec<(Token, bool)> = Vec::with_capacity(24);
        let mut cs = |name: &str| (Token::control_sequence(self.intern.intern(name)), false);
        let word = |s: &str, out: &mut Vec<(Token, bool)>| {
            for ch in s.chars() {
                out.push((Token::char(Catcode::Other, ch as u32), false));
            }
        };
        let dimen = |v: i64, out: &mut Vec<(Token, bool)>| {
            for ch in format!("{v}sp").chars() {
                out.push((Token::char(Catcode::Other, ch as u32), false));
            }
        };
        toks.push(cs("hbox"));
        toks.push((Token::char(Catcode::BeginGroup, b'{' as u32), false));
        toks.push(cs("kern"));
        dimen(bw, &mut toks);
        toks.push(cs("vrule"));
        word("width", &mut toks);
        dimen(0, &mut toks);
        word("height", &mut toks);
        // 占位盒 rule 的竖直贡献 = 盒高/盒深分开给（GT：depth 2pt 的盒是
        // [14pt][5pt][2pt] 而非 [14pt][7pt][2pt]——height 给显示总高会把
        // depth 双计入总升）。
        dimen(bh, &mut toks);
        word("depth", &mut toks);
        dimen(bd, &mut toks);
        toks.push((Token::char(Catcode::EndGroup, b'}' as u32), false));
        self.push_frame(InputFrame::TokenList {
            items: toks.into(),
            pos: 0,
        });
        Ok(())
    }

    /// 扫 `[file{...}] (name{...}|num<n>|page<n>[{view}])`，返回真实可链接目标
    ///（`name`/`num`/`page` + 字符串值）。带 `file{...}` 是**远程跳转**
    ///（`/GoToR`），本后端未实现——参数全部消费后返回 `None`（调用方发 stub，
    /// 不得把远程目标误写成文内 `/GoTo`）。
    fn scan_pdf_link_target(&mut self) -> Result<Option<(&'static str, String)>> {
        let mut external = false;
        if self.scan_keyword(|w| w == "file")?.is_some() {
            let _ = self.scan_group_contents(None)?;
            external = true;
        }
        let target = if self.scan_keyword(|w| w == "name")?.is_some() {
            let toks = self.scan_group_contents(None)?;
            Some(("name", self.expand_to_string(&toks)?))
        } else if self.scan_keyword(|w| w == "num")?.is_some() {
            Some(("num", self.scan_number()?.to_string()))
        } else if self.scan_keyword(|w| w == "page")?.is_some() {
            let n = self.scan_number()?;
            if self.next_token_is_begin_group()? {
                let _ = self.scan_group_contents(None)?;
            }
            Some(("page", n.to_string()))
        } else {
            return Err(Error::invalid_input("\\pdfstartlink: target missing"));
        };
        Ok(if external { None } else { target })
    }

    fn consume_pdf_link_target(&mut self) -> Result<()> {
        let _ = self.scan_pdf_link_target()?;
        Ok(())
    }

    fn consume_pdf_view_spec(&mut self) -> Result<()> {
        if self.scan_keyword(|w| w == "fitr")?.is_some() {
            for _ in 0..4 {
                let _ = self.scan_dimen()?;
            }
            return Ok(());
        }
        if self
            .scan_keyword(|w| matches!(w, "fit" | "fith" | "fitv" | "fitb" | "fitbh" | "fitbv"))?
            .is_some()
        {
            return Ok(());
        }
        if self.scan_keyword(|w| w == "xyz")?.is_some() {
            // hyperref 的 anchor 路径常为裸 `xyz`。坐标三元组（数字/null）后续补。
            return Ok(());
        }
        Ok(())
    }

    fn next_token_is_begin_group(&mut self) -> Result<bool> {
        self.skip_spaces()?;
        let Some((tok, _)) = self.fetch()? else {
            return Ok(false);
        };
        let is_group = self.resolve_group_char(tok).catcode() == Some(Catcode::BeginGroup);
        self.unread(tok);
        Ok(is_group)
    }
}

/// 一个已登记的 PDF xobject 图片：自然尺寸 + 文件名 + 可选硬边界
/// （pdfTeX `⟨size keywords⟩`：width/height/depth，sp）。
///
/// pdfTeX 语义（pdftex 1.40 实测 17 组探针定案，/tmp/r21b/gt*.tex，
/// 2026-10-22）：硬边界是**混合缩放**——给出的维按字面生效，未给的维按
/// 同一缩放比等比导出（缩放锚点规则见 [`PdfXImage::placed_box`] 文档）。
/// 高频组：`width 14 height 12` → [14][12][0]；`height 10` →
/// [20][10][0]（2:1 图等比宽）；`depth 2` 单独 → 不缩放 [100.375][48.19][2]；
/// `depth -1` → [100.375][51.19][0]（抬升）；`width 14 height 3 depth 2` →
/// [14][3][2]（显示总高 = height + depth = 5，depth 不缩放）；\n/// `width 14 depth 99` → [14][0][99]（深不钳）。
#[derive(Clone, Debug)]
pub(crate) struct PdfXImage {
    pub natural_w: i64,
    pub natural_h: i64,
    pub name: String,
    /// (width, height, depth)，0 = 未指定。
    pub hard: Option<(i64, i64, i64)>,
}

impl PdfXImage {
    /// 按 pdfTeX 硬边界规则算占位盒 (宽, 高, 深)（sp）。无硬边界 = 自然尺寸、
    /// 深 0。
    ///
    /// 语义 GT 定案（pdftex 17 组实测，探针 `/tmp/r21b/gt{,d2,e,f,g}.tex`，
    /// 2026-10-22）：**给出维字面生效、另一维按缩放比等比导出**——
    /// - `width` 给出 → 盒宽 = width（字面）；缩放总高 `T = width×(自然高/自然宽)`；
    /// - `height` 给出 → 盒高 = height（字面）；`T = height + depth`；
    /// - 只给 `depth` → 不缩放（`T` = 自然高）；
    /// - 未给 `width` 时盒宽 = `T×(自然宽/自然高)`（`height 10pt depth 2pt` 的
    ///   等比宽按总高 12pt 算，GT BOXHD3=[24][10][2]）；
    /// - 未给 `height` 时盒高 = `max(0, T − depth)`（负 depth 抬升图、盒高加大；
    ///   depth 超总高时盒高钳 0、**盒深不钳**——GT BOXBIG=[14][0][99]）；
    /// - 盒深 = `max(0, depth)`。
    pub fn placed_box(&self) -> (i64, i64, i64) {
        let Some((hw, hh, hd)) = self.hard else {
            return (self.natural_w, self.natural_h, 0);
        };
        let w_given = hw != 0;
        let h_given = hh != 0;
        // 缩放总高 T：未给 height 的盒高与未给 width 的盒宽都从它导出。
        let t: f64 = if w_given && !h_given {
            hw as f64 * self.natural_h as f64 / self.natural_w as f64
        } else if h_given {
            (hh + hd) as f64
        } else {
            self.natural_h as f64
        };
        let w = if w_given {
            hw
        } else if h_given {
            (t * self.natural_w as f64 / self.natural_h as f64).round() as i64
        } else {
            self.natural_w
        };
        let h = if h_given {
            hh
        } else {
            (t - hd as f64).max(0.0).round() as i64
        };
        (w, h, hd.max(0))
    }
}

/// 图片自然尺寸（sp）：按魔数分派 PNG / PDF / EPS，其余 None。
fn image_natural_size(data: &[u8]) -> Option<(i64, i64)> {
    if data.len() >= 8 && data[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return png_natural_size(data);
    }
    if data.len() >= 5 && &data[..5] == b"%PDF-" {
        return pdf_natural_size(data);
    }
    if data.starts_with(b"%!PS") {
        return eps_natural_size(data);
    }
    None
}

/// PNG：IHDR 宽高（px）× pHYs 密度（unit=1 → 像素/米）。无 pHYs → 72dpi
/// （1px = 1bp，pdfTeX 同口径）。
///
/// px → bp：`px * 72 / dpi`；bp → sp：65781.76（1bp = 1/72 in，
/// 1 in = 72.27 pt × 65536 sp/pt）。GT 对照：ModalNet-21 1520×2239 @11811px/m
/// → 366.168pt × 539.375pt，与 pdfTeX log 逐位一致。
fn png_natural_size(data: &[u8]) -> Option<(i64, i64)> {
    // IHDR 必为首个 chunk（偏移 8：len(4)+type(4) 后是宽高各 4 字节 BE）。
    if data.len() < 24 || &data[12..16] != b"IHDR" {
        return None;
    }
    let w_px = u32::from_be_bytes([data[16], data[17], data[18], data[19]]) as f64;
    let h_px = u32::from_be_bytes([data[20], data[21], data[22], data[23]]) as f64;
    // pHYs 在 IHDR 之后顺序不定，逐 chunk 线性找（chunk ≤ 数十个，无需全表）。
    let mut pos = 8usize;
    let mut dpi = 72.0f64;
    while pos + 8 <= data.len() {
        let len = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]])
            as usize;
        let typ = &data[pos + 4..pos + 8];
        if typ == b"pHYs" {
            if pos + 8 + 9 <= data.len() {
                let ppu_x = u32::from_be_bytes([
                    data[pos + 8],
                    data[pos + 9],
                    data[pos + 10],
                    data[pos + 11],
                ]) as f64;
                let unit = data[pos + 16];
                // unit=1 → 每米像素数（pdfTeX 同判）；unit=0 → 无定义，用 72dpi。
                if unit == 1 && ppu_x > 0.0 {
                    dpi = ppu_x * 0.0254;
                }
            }
            break;
        }
        if typ == b"IDAT" || typ == b"IEND" {
            break;
        }
        pos += 12 + len; // len + type + data + crc
    }
    Some((px_to_sp(w_px, dpi), px_to_sp(h_px, dpi)))
}

fn px_to_sp(px: f64, dpi: f64) -> i64 {
    (px * 72.0 / dpi * 65781.76).round() as i64
}

/// PDF：`/MediaBox [ llx lly urx ury ]`（bp）——浅扫描：在原始字节里找
/// `/MediaBox` 再取方括号内四个实数。Step A 不做 xref/对象图（不需要完整
/// PDF 解析器；MediaBox 直接量在 PDF 1.x 页树节点里是明文）。
fn pdf_natural_size(data: &[u8]) -> Option<(i64, i64)> {
    let mut from = 0usize;
    loop {
        let rel = data[from..].windows(9).position(|w| w == b"/MediaBox")?;
        let at = from + rel;
        let open = data[at..].iter().position(|&b| b == b'[')? + at;
        let close = data[open..].iter().position(|&b| b == b']')? + open;
        let nums = numbers(&data[open + 1..close]);
        if nums.len() == 4 {
            // 无负尺寸：w = urx-llx, h = ury-lly（bp → sp）
            let w = nums[2] - nums[0];
            let h = nums[3] - nums[1];
            if w > 0.0 && h > 0.0 {
                return Some((bp_to_sp(w), bp_to_sp(h)));
            }
        }
        // 形如 `<< /MediaBox [ 0 0 0 0 ] >>` 的占位（被 CropBox 覆盖）→ 找下一处
        from = close + 1;
        if from >= data.len() {
            return None;
        }
    }
}

/// EPS：`%%BoundingBox: llx lly urx ury`（整数 bp；HiRes 行是实数 bp，优先）。
/// 按 DSC 约定必须在注释头（前 64KB）——浅扫描即取首个匹配行。
fn eps_natural_size(data: &[u8]) -> Option<(i64, i64)> {
    let hi = bbox_line(data, b"%%HiResBoundingBox:");
    let lo = bbox_line(data, b"%%BoundingBox:");
    let line = hi.or(lo)?;
    let nums = numbers(line);
    if nums.len() == 4 {
        let w = nums[2] - nums[0];
        let h = nums[3] - nums[1];
        if w > 0.0 && h > 0.0 {
            return Some((bp_to_sp(w), bp_to_sp(h)));
        }
    }
    None
}

/// 在数据里找以 `key` 开头的行，返回行内 key 之后的部分。
fn bbox_line<'a>(data: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let at = data.windows(key.len()).position(|w| w == key)?;
    let rest = &data[at + key.len()..];
    let end = rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
    Some(&rest[..end])
}

/// 行内空白分隔的实数序列（容错：跳过非数字字符——EPS 行尾可能有 \r）。
fn numbers(buf: &[u8]) -> Vec<f64> {
    let mut out = Vec::new();
    for tok in buf.split(|&b| b.is_ascii_whitespace()).filter(|s| !s.is_empty()) {
        if let Ok(v) = std::str::from_utf8(tok).unwrap_or("").parse::<f64>() {
            out.push(v);
        }
        if out.len() == 4 {
            break;
        }
    }
    out
}

fn bp_to_sp(bp: f64) -> i64 {
    (bp * 65781.76).round() as i64
}
