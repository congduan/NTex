/// 原语变体单一事实源：由 [`define_primitives!`] 生成枚举、编号映射与可展开判定。
///
/// 语法（`EXPANDABLE:` 列表置于最前并用方括号包裹，规避宏匹配器对
/// `expr` 片段后继 token 的限制与 ident 列表歧义）：
/// ```text
/// define_primitives! {
///     (可选枚举文档注释)
///     EXPANDABLE: [可展开原语列表],   // 与变体列表同义，拼错由编译器兜底
///     变体列表（可带 `= 初始编号`，默认自前一变体 +1；编号自 1 起连续），
/// }
/// ```
/// - `from_u16` 从枚举声明自动推导编号，杜绝手写表与枚举错位（历史教训：
///   `HFilNeg`/`Error`/`VarUnit` 的 from_u16 编号曾漂移）；
/// - `EXPANDABLE:` 列表中的标识符若拼错，展开为 `Self::X` 时由编译器报错兜底；
/// - 新增原语只需在变体列表登记（并按需加入 `EXPANDABLE:`），
///   注册表与一致性测试分别见 `crates/ntex-core/src/expand/builtins.rs`
///   与 `expand/tests.rs` 的 `primitive_*` 测试。
macro_rules! define_primitives {
    (
        $(#[$enum_meta:meta])*
        EXPANDABLE: [$($expandable:ident),* $(,)?]
        $(
            $variant:ident $(= $init:expr)?
        ),+ $(,)?
    ) => {
        $(#[$enum_meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[repr(u16)]
        pub enum Primitive {
            $($variant $(= $init)?,)+
        }

        impl Primitive {
            /// 全部变体（定义顺序；builtins 注册与一致性测试共用）。
            pub const ALL: &[Primitive] = &[$(Self::$variant,)+];

            /// 参与展开的原语（其余为不可展开，直接执行）。
            ///
            /// TeX 可展开集：`\expandafter`/`\noexpand`/`\the`/`\number`、
            /// e-TeX `\unexpanded`/`\detokenize`/`\eTeXversion`/`\eTeXrevision`；
            /// 条件原语由 process_one 单独拦截（\edef 中同样展开）。
            pub fn is_expandable(self) -> bool {
                matches!(self, $(Self::$expandable)|+)
            }

            /// 原始值（`.fmt` 快照序列化；变体自 1 起连续）。
            pub const fn as_u16(self) -> u16 {
                self as u16
            }

            /// 从原始值恢复（`.fmt` 快照反序列化）。
            pub const fn from_u16(v: u16) -> Option<Self> {
                Some(match v {
                    $(x if x == Self::$variant as u16 => Self::$variant,)+
                    _ => return None,
                })
            }
        }
    };
}

define_primitives! {
    /// M1 原语集（随里程碑扩充）。
    EXPANDABLE: [
        XeTeXVersion,
        XeTeXRevision,
        Ucharcat,
        XeTeXFontType,
        XeTeXCountVariations,
        XeTeXOTCountScripts,
        XeTeXOTCountLanguages,
        XeTeXOTCountFeatures,
        XeTeXOTScriptTag,
        XeTeXOTLanguageTag,
        XeTeXOTFeatureTag,
        XeTeXFeatureName,
        XeTeXSelectorName,
        XeTeXIsExclusiveFeature,
        Expandafter,
        Noexpand,
        The,
        Number,
        Unexpanded,
        Detokenize,
        // pdfTeX \expanded{<balanced text>}：组内容按 \edef 语义全展开后放回输入
        // （pdfTeX ≥1.30 可展开原语；expl3 L196 引擎门闩 `\ifx\csname expanded
        // \endcsname\relax` 与 l3names 别名表都要求它存在）。
        Expanded,
        // e-TeX `\scantokens` participates in expansion (`\expandafter` chains in
        // expl3 rescan rely on it injecting a re-scanned input stream before
        // the surrounding macro starts parameter scanning).
        Scantokens,
        // e-TeX `\unless` 可展开（e-tex.web expand 的 unless_code 臂：就地拉取
        // 下一个 `\if*` 取反求值）。守卫双表曾分裂：执行侧 primitive.rs:237 用
        // free.rs is_expandable_prim（含 Unless，主循环旗标语义可用），而本清单
        // 二十余处展开上下文守卫（scan_edef_body/process_expand_only/scan.rs
        // 数字与通用文本扫描…）全部掉成数据——latex.ltx l.6699 首个
        // \NewDocumentCommand 经 \str_tail:n 的
        // `\expandafter\__str_tail_auxi:w \reverse_if:N \if_charcode:w …`
        // 即因此条件体被当实参吞掉（! Extra \fi）→ lthooks 区条件栈失衡 →
        // 全载后段 \prg_return_*: 归约挂死（第十刀根因之一）。
        Unless,
        // \eTeXrevision 可展开（→".6"，etrip 版本宏习语 `\number\eTeXversion\eTeXrevision`）；
        // \eTeXversion 是内部整数（非可展开），`\the\eTeXversion` 由 the_tokens_after 直读。
        ETeXRevision,
        String_,
        JobName,
        Csname,
        // \meaning<token>（TeX 可展开原语）
        Meaning,
        // e-TeX marks 族查询（可展开：返回字符 token 文本）
        TopMarks,
        FirstMarks,
        BotMarks,
        SplitFirstMarks,
        SplitTopMarks,
        SplitBotMarks,
        // TRIP 冲刺：可展开原语（\romannumeral/\char/\uppercase/\lowercase/\endinput/\ignorespaces/\fontname）
        // 第十刀勘误：\uppercase/\lowercase 移出本清单——tex.web 二者不可展开
        // （get_x_token 只展开 if_test/fi_or_else/if_case/macro/cs_name/the 族），
        // 数字扫描终止位（`12⏎\lowercase…`，一个空格吸收后 get_x_token 找续数字）
        // 曾把它们就地展开：latex.ltx l.10732 `\rem@pt` 惯用法
        // `\catcode`P=12 \catcode`T=12 \lowercase{\def\x{\def\rem@pt##1.##2PT{…}}}`
        // 的 `\lowercase` 因此在 `\catcode`T=12` 的**赋值落地前**展开，arg 用旧表
        // 扫入 → 定界符 `T` 落 cat-11，与 `\the<dimen>` 产物（全 cat-12）永不匹配
        // → "! Paragraph ended before \rem@pt was complete."（l.13984
        // \DeclareMathVersion 区级联堵死全载）。
        RomanNumeral,
        Char,
        EndInput,
        Ignorespaces,
        FontName,
        // LaTeX 兼容第八刀：pdfTeX 探测/兼容原语的可展开成员（\pdftexbanner/
        // \pdfcreationdate 字符串、\pdfstrcmp/\pdffilesize 带参字符串、
        // \pdfuniformdeviate 随机数；\pdftexversion/\pdftexrevision 等内部整数
        // 仿 \eTeXversion 单独出现时展开为数字 token）
        PdfTeXBanner,
        PdfCreationDate,
        PdfStrCmp,
        PdfFileSize,
        PdfUniformDeviate,
        // 刀H：\pdfmatch 可展开（microtype `\ifcase\pdfmatch{...}{...}\relax` 条件
        // 操作数 + \edef 收集位都要求就地展开；GT p1 探针 H1-MATCH 实证）。
        // rpcode/lpcode **不在**本清单——GT p2 探针 H2-EDEF 保留字面 token，
        // 读取只在 scan_int 内部位（scan.rs scan_something_internal 臂）。
        PdfMatch,
        // minted/pdftexcmds 闭环（2026-10-25）：`\pdfmdfivesum{<text>}` /
        // `\pdfmdfivesum file <name>`——pdfTeX 可展开摘要原语，32 字符大写
        // hex；实参展开后取字节，file 变体取文件字节摘要（文件不存在 → 空）。
        // l3kernel L830/L903 探测 `\pdfmdfivesum` 后别名 `\tex_mdfivesum:D`，
        // 缺注册时 minted 的 `\pdf@filemdfivesum` 链 30 错（`\tex_mdfivesum:D`
        // Undefined 族）。
        PdfMdfiveSum,
        // standalone 闭环（2026-10-26）：`\pdffilemoddate`——带参可展开
        // 文件时间串（filemod.sty expandafter 拆参 / standalone.cls edef
        // 比对两语境都要就地展开）。explore_once 与 dispatch_expandable
        // 双分支都要有（「可展开 → 展开后重试」空转教训）。
        PdfFileModDate,
    ]
    // 变体列表：自 1 起连续编号（0 为 eqtb 槽 Undefined 哨兵）
    Def = 1,
    Edef,
    Gdef,
    Let,
    Relax,
    Expandafter,
    Noexpand,
    Catcode,
    End,
    // M1-7 扫描顺序原语
    Futurelet,
    Aftergroup,
    Afterassignment,
    // M1-9 条件原语
    If,
    IfCat,
    IfNum,
    IfDim,
    IfX,
    IfOdd,
    IfCase,
    IfTrue,
    IfFalse,
    Else,
    Fi,
    Or,
    // M1-10 寄存器
    Count,
    Dimen,
    Skip,
    Toks,
    The,
    Global,
    // M1-11 组
    BeginGroup,
    EndGroup,
    // M3-2 排版原语：参数扫描在 VM 侧（结果经 sink 输出）；
    // hbox/vbox/vtop/par 直通 sink 由排版器解释。
    HBox,
    VBox,
    VTop,
    HSkip,
    VSkip,
    Kern,
    Penalty,
    HRule,
    VRule,
    Par,
    // M3-2-2 内部参数与段落
    ParIndent,
    BaselineSkip,
    LineSkip,
    LineSkipLimit,
    Indent,
    NoIndent,
    // M3-3 折行参数
    HSize,
    Tolerance,
    // M3-4 字体：\font<cs>=<名字>[at/scaled]
    Font,
    // M3-5 输出：\shipout<box>（直通 sink，由排版器封装页面）
    ShipOut,
    // M3-5 断页参数：\vsize/\topskip/\maxdepth/\parskip
    VSize,
    TopSkip,
    MaxDepth,
    ParSkip,
    // M3-4 词间距：\sfcode<字符>=<spacefactor>
    SfCode,
    // M3-5-3 输出例程：\output=<general text>（token 列表存储）；\box<n>（盒子寄存器）
    Output,
    Box,
    // M3 收尾（RFC-3）：VFS 副作用原语
    Input,
    OpenIn,
    CloseIn,
    NewRead,
    Read,
    NewWrite,
    OpenOut,
    CloseOut,
    Write,
    Immediate,
    // M4-2 数学原语（直通 sink，由排版器解释）
    DisplayStyle,
    TextStyle,
    ScriptStyle,
    ScriptScriptStyle,
    Over,
    Atop,
    Left,
    Right,
    Sqrt,
    MathOrd,
    MathBin,
    MathOp,
    MathRel,
    MathOpen,
    MathClose,
    MathPunct,
    MathInner,
    Nonscript,
    // TRIP 冲刺：\limits/\nolimits/\displaylimits（mathop 后置上下限标志；单独出现报错）
    Limits,
    NoLimits,
    DisplayLimits,
    // M4-5 e-TeX 展开扩展
    Protected,
    IfDefined,
    IfCsname,
    IfInCsname,
    Unless,
    NumExpr,
    Detokenize,
    Expanded,
    Unexpanded,
    ETeXVersion,
    ETeXRevision,
    // M4-3 数学字体族
    TextFont,
    ScriptFont,
    ScriptScriptFont,
    // M4-6 断字：\patterns 模式表
    Patterns,
    // M4-4 显示数学间距参数
    AboveDisplaySkip,
    BelowDisplaySkip,
    AboveDisplayShortSkip,
    BelowDisplayShortSkip,
    PreDisplayPenalty,
    PostDisplayPenalty,
    // M4-5 e-TeX 扩展：\dimexpr/\glueexpr/\ifprimitive/\scantokens
    Dimexpr,
    Glueexpr,
    Muexpr,
    IfPrimitive,
    Scantokens,
    // ETRIP 冲刺：TeX 内部整数参数
    EndlineChar,
    NewlineChar,
    DefaultHyphenChar,
    DefaultSkewChar,
    // ETRIP 冲刺：宏定义前缀与变体
    Outer,
    Long,
    Xdef,
    // ETRIP 冲刺：内部只读整数
    Badness,
    // ETRIP 冲刺：字体参数
    FontDimen,
    // ETRIP 冲刺：终端转录原语
    Message,
    Show,
    ShowThe,
    // ETRIP 冲刺：\number 可展开原语
    Number,
    // ETRIP 冲刺：TeX/e-TeX 内部整数参数（值存 Params.misc，按下标索引）
    TracingStats,
    TracingLostChars,
    TracingOnline,
    TracingCommands,
    TracingRestores,
    TracingAssigns,
    TracingGroups,
    TracingIfs,
    TracingScantokens,
    TracingNesting,
    LeftHyphenMin,
    RightHyphenMin,
    HBadness,
    PreTolerance,
    ShowBoxDepth,
    ShowBoxBreadth,
    Language,
    SavingHyphCodes,
    SavingVDiscards,
    InteractionMode,
    TeXXeTState,
    MathSurround,
    LastLineFit,
    PredisplayDirection,
    EveryEof,
    // TRIP 冲刺：内部整数参数（misc 下标 35-50，见 int_param_index/param::default_misc）
    VBadness,
    GlobalDefs,
    FloatingPenalty,
    LinePenalty,
    BinoPenalty,
    RelPenalty,
    AdjDemerits,
    Looseness,
    MaxDeadCycles,
    HangAfter,
    Uchyph,
    Fam,
    HyphenPenalty,
    DoubleHyphenDemerits,
    FinalHyphenDemerits,
    HoldingInserts,
    // ETRIP 冲刺：交互模式命令（\batchmode/\nonstopmode/\scrollmode/\errorstopmode）
    BatchMode,
    NonstopMode,
    ScrollMode,
    ErrorStopMode,
    // ETRIP 冲刺：\chardef/\countdef/\dimendef/\skipdef/\toksdef（cs 绑定字符/寄存器）
    Chardef,
    Countdef,
    Dimendef,
    Skipdef,
    Toksdef,
    // ETRIP 冲刺：\hyphenchar<font>=<int>（字体断字符）
    HyphenChar,
    // ETRIP 冲刺：\delcode<num>=<num>（字符定界符码）
    DelCode,
    // ETRIP 冲刺：\muskip/\muskipdef（mu 胶量寄存器；1mu = 65536 单位）
    Muskip,
    Muskipdef,
    // ETRIP 冲刺：\thinmuskip/\medmuskip/\thickmuskip（muskip 寄存器 0/1/2）
    ThinMuskip,
    MedMuskip,
    ThickMuskip,
    // ETRIP 冲刺：\lccode<char>=<num>（小写码表）
    LcCode,
    // ETRIP 冲刺：\advance<寄存器> <增量>（寄存器运算）
    Advance,
    // ETRIP 冲刺：\hyphenation{...}（断字异常词表；按语言存，断字时优先于 patterns）
    Hyphenation,
    // ETRIP 冲刺：\setbox<n>=<box>（盒子寄存器赋值）
    SetBox,
    // ETRIP 冲刺：\parfillskip（段落末行填充胶水）
    ParFillSkip,
    // ETRIP 冲刺：\␣（control space，输出一个空格 token）
    ControlSpace,
    // ETRIP 冲刺：无限阶胶水 \hfil/\hfill/\hss/\vfil/\vfill/\vss
    HFil,
    HFill,
    HSS,
    VFil,
    VFill,
    VSS,
    // ETRIP 冲刺：\vsplit<n> to/spread <dimen>（纵向拆分盒子寄存器）
    VSplit,
    // ETRIP 冲刺：\everyjob=<tokens>（作业开始 token 表；暂映射 toks 0）
    EveryJob,
    // ETRIP 冲刺：\dump（initex 收尾：写 fmt + 结束作业）
    Dump,
    // ETRIP 冲刺：TeXXeT 方向原语 \beginL/\endL/\beginR/\endR（方向节点）
    BeginL,
    EndL,
    BeginR,
    EndR,
    // e-TeX（M4-5）：\middle<delimiter>（\left...\right 内分隔符）
    Middle,
    // ETRIP 冲刺：\mark<general text>（mark 节点）与 e-TeX \marks<n><general text>
    Mark,
    Marks,
    // ETRIP 冲刺：\showbox<n>（显示盒子寄存器内容）
    ShowBox,
    // ETRIP 冲刺：\inputlineno（当前输入行号；只读整数）与 \string<token>（token 转文本）
    InputLineNo,
    String_,
    // ETRIP 冲刺：e-TeX 内部只读整数 \currentgrouplevel/\currentgrouptype/\lastnodetype
    CurrentGroupLevel,
    CurrentGroupType,
    LastNodeType,
    // ETRIP 冲刺：\discretionary{pre}{post}{replace}（断字节点）
    Discretionary,
    // ETRIP 冲刺：\insert<num>{<general text>}（insert 节点）与 \vadjust{...}（adjust 节点）
    Insert,
    VAdjust,
    // ETRIP 冲刺：对齐 \valign/\halign/\cr/\noalign 与 \mathchoice{}{}{}{}
    Valign,
    Halign,
    Cr,
    NoAlign,
    MathChoice,
    // ETRIP 冲刺：输出例程 \deadcycles；\tracingmacros/\tracingoutput/\errorcontextlines
    DeadCycles,
    TracingMacros,
    TracingOutput,
    ErrorContextLines,
    // ETRIP 冲刺：\raise/\lower<dimen><box>（盒子参考点位移）与 \span（对齐模板）
    Raise,
    Lower,
    Span,
    // ETRIP 冲刺：\special{<general text>}（whatsit 节点）与 \jobname（作业名）
    Special,
    JobName,
    // ETRIP 冲刺：\vcenter<box>（数学垂直居中盒，简化按 vbox）
    VCenter,
    // ETRIP 冲刺：\ifinner（内部垂直/受限水平/数学模式为真；TeX 条件原语）
    IfInner,
    // ETRIP 冲刺：\csname...\endcsname（构造控制序列名，可展开）
    Csname,
    EndCsname,
    // ETRIP 冲刺：模式/盒子/EOF 条件原语（\ifvmode/\ifhmode/\ifmmode/\ifeof/\ifvoid/\ifhbox/\ifvbox）
    IfVMode,
    IfHMode,
    IfMMode,
    IfEof,
    IfVoid,
    IfHBox,
    IfVBox,
    // ETRIP 冲刺：寄存器算术（\multiply/\divide）
    Multiply,
    Divide,
    // ETRIP 冲刺：e-TeX 只读整数（\currentiflevel/\currentiftype/\currentifbranch）
    CurrentIfLevel,
    CurrentIfType,
    CurrentIfBranch,
    // ETRIP 冲刺：\meaning<token>（可展开：token 含义文本）与 \mathchardef\cs=<num>
    Meaning,
    MathCharDef,
    // ETRIP 冲刺：胶水分量查询（\gluestretchorder/\glueshrinkorder 整数上下文、
    // \gluestretch/\glueshrink 尺寸上下文）
    GlueStretchOrder,
    GlueShrinkOrder,
    GlueStretch,
    GlueShrink,
    // ETRIP 冲刺：\showtokens{<text>}（显示展开后的 token 列表）与 \readline<n>to\cs
    ShowTokens,
    ReadLine,
    // ETRIP 冲刺：字体字符查询（\iffontchar 条件 + \fontcharwd/ht/dp/ic 度量）与
    // \showifs（显示条件嵌套）
    IfFontChar,
    FontCharWd,
    FontCharHt,
    FontCharDp,
    FontCharIc,
    ShowIfs,
    // ETRIP 冲刺：段落形状（\parshape 赋值 + \parshapelength/indent/dimen 读取）
    Parshape,
    ParshapeLength,
    ParshapeIndent,
    ParshapeDimen,
    // ETRIP 冲刺：e-TeX marks 族查询（可展开，返回字符 token 文本）
    TopMarks,
    FirstMarks,
    BotMarks,
    SplitFirstMarks,
    SplitTopMarks,
    SplitBotMarks,
    // TRIP 冲刺：可展开原语（\romannumeral/\char/\uppercase/\lowercase/\endinput/\ignorespaces/\fontname）
    RomanNumeral,
    Char,
    Uppercase,
    Lowercase,
    EndInput,
    Ignorespaces,
    FontName,
    // TRIP 冲刺：不可展开原语（\uccode 字符码表/\leaders 家族/\unkern）
    Uccode,
    Leaders,
    Cleaders,
    XLeaders,
    Unkern,
    // ETRIP 第二波：e-TeX mu 转换原语（可展开，参数为 mu/skip 胶水，输出胶水/mu 胶水 token）
    MuToGlue,
    GlueToMu,
    // ETRIP 第二波：e-TeX 惩罚数组（\interlinepenalties n p1 p2 ... pn 等）
    InterLinePenalties,
    ClubPenalties,
    WidowPenalties,
    DisplayWidowPenalties,
    // ETRIP 第二波：e-TeX 丢弃物控制整数（misc 数组）
    PageDiscards,
    SplitDiscards,
    LostChars,
    // ETRIP 第二波：盒子复制/拆包原语（\copy/\unhbox/\unvbox/\unhcopy/\unvcopy/\lastbox）
    Copy,
    UnHBox,
    UnVBox,
    UnHCopy,
    UnVCopy,
    LastBox,
    // ETRIP 第二波：盒子尺寸查询/赋值（\wd/\ht/\dp，可展开读尺寸）
    Wd,
    Ht,
    Dp,
    // ETRIP 第二波：段落/断页参数原语（胶水/尺寸/整数参数）
    LeftSkip,
    RightSkip,
    PrevDepth,
    InterLinePenalty,
    ClubPenalty,
    WidowPenalty,
    DisplayWidowPenalty,
    // TRIP 冲刺：补充标准参数原语（段落/分页/盒宽容度）
    HangIndent,
    SpaceSkip,
    TabSkip,
    LastSkip,
    Hfuzz,
    Vfuzz,
    BoxMaxDepth,
    SplitMaxDepth,
    SplitTopSkip,
    EmergencyStretch,
    DisplayIndent,
    DelimiterShortfall,
    LastKern,
    // ETRIP 第二波：列表尾操作（\unskip/\lastpenalty/\unpenalty；\lastpenalty 可展开读整数）
    UnSkip,
    LastPenalty,
    UnPenalty,
    // ETRIP 第二波：诊断原语（\showgroups/\showlists）
    ShowGroups,
    ShowLists,
    // ETRIP 第二波：折行追踪整数参数（misc 数组）
    TracingParagraphs,
    // ETRIP 第二波：对齐模板跳过（\omit；简化为 no-op，由对齐组后续实现语义）
    Omit,
    // TRIP：\mag（放大倍数整数参数；L67 赋值 2000，L160 `.5\mag` 作 dimen 乘子）
    Mag,
    // TRIP 冲刺：dimen 内部参数（initex 预定义）
    NullDelimiterSpace,
    ScriptSpace,
    OverfullRule,
    VOffset,
    HOffset,
    // TRIP 冲刺：\mathcode（字符数学码表）
    MathCode,
    // TRIP 冲刺：\noboundary（数学字符边界抑制；水平/垂直模式 no-op）
    NoBoundary,
    // TRIP 冲刺：\moveleft/\moveright<dimen><box>（盒子水平位移）
    MoveLeft,
    MoveRight,
    // TRIP 冲刺：\accent<8-bit number><字符>（读音符；数学模式报错恢复）
    Accent,
    // TRIP 冲刺：\vfilneg（plain.tex：负 1fil 的 vskip）
    VFilNeg,
    // TRIP 冲刺：\hfilneg（plain.tex：负 1fil 的 hskip）
    HFilNeg,
    // 旧格式快照编号保留；\error 不是 TeX 原语，不能在 builtins 注册。
    Error,
    // TRIP 冲刺：\varunit（plain.tex 字体标识符；TRIP L404 `\fontdimen1000=20\varunit`）
    VarUnit,
    // TRIP 冲刺：\xspaceskip（plain.tex 胶水参数；TRIP L410 `\advance\xspaceskip by-\xspaceskip`）
    XSpaceSkip,
    // TRIP 冲刺：\spacefactor（活空间因子；由排版器维护，赋值/读取实时经 sink）
    SpaceFactor,
    // TRIP 冲刺：\everymath（进入数学模式时注入的 token 列表；VM 存储）
    EveryMath,
    // TRIP 冲刺：\/（斜体校正；水平模式发 kern，数学模式为斜体校正原子）
    ItalicCorrection,
    // TRIP 冲刺：\radical<delimiter><math field>（根式原子，\sqrt 底层，带定界符号）
    Radical,
    // TRIP 冲刺：\delimiterfactor（内部整数参数，misc 数组；delimiter 缩放因子，默认 901）
    DelimiterFactor,
    // TRIP 冲刺：\\escapechar（内部整数参数，misc 数组；控制序列显示用 escape 字符，默认 `\\`）
    EscapeChar,
    // TRIP 冲刺：\\prevgraf（上一段落行数，只读内部量；misc 槽，默认 0）
    PrevGraf,
    // TRIP 冲刺：\\errmessage{...}（报错到转录；plain.tex \\error 宏的底层原语）
    ErrMessage,
    // TRIP 冲刺：\\pagetotal/\\pagegoal/\\predisplaysize（dimen 只读内部量；
    // expander 无排版状态返回 0——TRIP L56 `\\showthe\\pagetotal\\showthe\\pagegoal`）
    PageTotal,
    PageGoal,
    PreDisplaySize,
    // TRIP 冲刺：\pagestretch/\pagefilstretch/\pagefillstretch（glue 内部量；
    // TRIP L249 `\pagestretch=-1` 可写）
    PageStretch,
    PageFilStretch,
    PageFillStretch,
    // TRIP 冲刺：数学原语（存在性测试为主；简化实现"消费参数"）——
    // \mskip/\mkern 数学胶水/kern；\mathaccent/\mathchar/\delimiter 数学字段；
    // \eqno/\leqno 显示公式编号；\abovewithdelims/\overwithdelims 分数；
    // \underline/\overline 上下划线；\crcr 对齐行结束；\- 断字断点
    MSkip,
    MKern,
    MathAccent,
    MathChar,
    Delimiter,
    EqNo,
    LeqNo,
    AboveWithDelims,
    OverWithDelims,
    Underline,
    Overline,
    CrCr,
    DiscMinus,
    // TRIP 冲刺：toks 参数（\everypar/\everyhbox/\everyvbox/\everycr/\errhelp）
    // 与 \insertpenalties（int 只读）
    EveryPar,
    EveryHBox,
    EveryVBox,
    EveryCr,
    ErrHelp,
    InsertPenalties,
    // TRIP 冲刺：\above（分数）与 \atopwithdelims（带定界分数）——B 批遗漏
    Above,
    AtopWithDelims,
    // TRIP 补全批次（tex.web 标准原语 22 个）：日期时间、marks TeX 版、
    // 参数类、只读内部量
    Day,
    Month,
    Year,
    Time,
    TopMark,
    FirstMark,
    BotMark,
    SplitFirstMark,
    SplitBotMark,
    BrokenPenalty,
    ExHyphenPenalty,
    TracingPages,
    Pausing,
    SetLanguage,
    SkewChar,
    DisplayWidth,
    EveryDisplay,
    NullFont,
    OutputPenalty,
    PageDepth,
    PageFillLStretch,
    PageShrink,
    // LaTeX 兼容第八刀：pdfTeX 引擎探测/兼容原语族（伪装 pdfTeX 声明兼容层——
    // latex.ltx L1122 engine-check 探测 \pdffilesize/\filesize/\luatexversion/
    // \kanjiskip 之任一；l3kernel `\c_sys_engine_str` 靠 `\tex_pdftexversion:D`
    // 存在性取 pdftex 分支）。只注册 pdftex 一族：luatexversion/kanjiskip/
    // XeTeXversion/HINTversion 一旦同定义会把引擎串拼成无法识别的混合值。
    //
    // 探测类真实现：
    //   \pdftexversion=140、\pdftexrevision=25（pdfTeX 1.40.25；二者皆只读整数，
    //   latex.ltx L22500 `\ifnum\pdftexrevision<22` 证明 revision 是整数非字符串）、
    //   \pdftexbanner（可展开字符串）、\pdfoutput（misc 63，默认 0 = DVI 模式，
    //   与 pdfTeX 默认一致，NTex 输出 DVI）、\pdfshellescape=0、
    //   \pdfelapsedtime=0（无计时器，偏差见报告 §15）、\pdfrandomseed（misc 64
    //   只读，经 \pdfsetrandomseed 写）、\pdfuniformdeviate（可展开，确定性 LCG）。
    // 行为类真实现（l3kernel 无条件 `\cs_new_eq:NN` 别名 → 必须有）：
    //   \pdfstrcmp（→\tex_strcmp:D，l3str 全篇字符串比较）、\pdffilesize
    //   （→\tex_filesize:D，\file_full_name/n 用空返回判定"文件不存在"）。
    // 未注册占位（用到再补，见报告 §15.4）：\pdfmdfivesum/\pdffiledump/
    // \pdfsavepos/\pdfannot 等行为族——expl3 只 `\let` 别名不调用，
    // 保持未定义使误用报"未定义控制序列"而非静默空操作。
    PdfTeXVersion,
    PdfTeXRevision,
    PdfTeXBanner,
    PdfOutput,
    PdfShellEscape,
    PdfElapsedTime,
    PdfRandomSeed,
    PdfSetRandomSeed,
    PdfUniformDeviate,
    PdfStrCmp,
    PdfFileSize,
    PdfCreationDate,
    // M9 中文刀 2：\utfinputmode（内部整数参数，misc 65）——源文件输入编码开关。
    // 0 = bytes（默认，8-bit 逐字节语义原样保留，TRIP/ETRIP 口径零影响）；
    // 1 = UTF-8：scan_token 将多字节序列解码为单个 21-bit 字符 token，
    // >255 码位默认 letter（XeTeX 惯例）。门控只作用于字节→token 入口
    // （Source 帧 + \read），宏体 token 流不受影响。
    UtfInputMode,
    // M9 中文刀 5：\cjkbreakmode（内部整数参数，misc 66）——汉字字间断点开关。
    // 0 = 关（默认，TeX 原语义：汉字之间无胶水、无断点，长中文行只能 Overfull）；
    // 非 0 = 开：段落关闭时在**可断**的汉字字间插入零宽可拉伸胶水（XeTeX 的
    // inter-character skip 同款机制），折行器据此获得断点、行盒据此对齐。
    // 断点与 glue 都只作用于排版节点流，token 层语义（含 \catcode/输入编码）不变。
    CjkBreakMode,
    // ── \includegraphics 图片管线 Step A：pdfTeX 图片三原语 ──────────────
    // pdftex.def 的 \Gread@png/\Gread@pdf 以 `\pdfximage{文件}` + `\pdfrefximage`
    // 取图的自然尺寸（`\setbox\@tempboxa=\hbox{\pdfrefximage\pdflastximage}` 后读
    // \wd/\ht）——不实现这三者，graphicx 在 PDF 模式驱动下拿不到任何图尺寸。
    // 变体**追加在尾部**：`as_u16` 序数进 .fmt 快照，中插会使既有格式快照错位。
    //   \pdfximage⟨attr{..}⟩⟨page n⟩⟨pagebox 词⟩{文件}——读文件定自然尺寸、
    //     登记 xobject（id 从 1 起）、置 \pdflastximage；
    //   \pdflastximage（misc 67，最近一次 \pdfximage 的 id，初始 0 = 无图）；
    //   \pdfrefximage⟨id⟩——把该图的**零墨占位盒**拼进当前列表（DVI 无位图
    //     通路：宽=图宽、高=图高、深=0，版面占位与 pdfTeX 一致，视觉留白待
    //     Step B 位图真嵌入替换）。
    PdfXImage,
    PdfLastXImage,
    PdfRefXImage,
    // ---- 图片管线 Step B：pdfTeX PDF 变换栈三原语（变体仍追加在尾部） ----
    //   pdftex.def 的 \Gscale@start/\Grot@start 用 `\pdfsave\pdfsetmatrix{a b c d}`
    //   包裹图形内容，\Gscale@end/\Grot@end 用 `\pdfrestore` 收口（pdftex.def
    //   L537-558；scale=/angle= 都走这条矩阵路）。NTex 的 DVI 无矩阵——三原语
    //   只发 `ntex-ctm` 标记 whatsit 落进列表，缩放在 DVI 写出器走标记时生效
    //   （内容盒先排、矩阵域后开的 \Gscale@box 时序使引擎侧取不到缩放，见
    //   primitive_pdf_image.rs 头注）。
    PdfSave,
    PdfSetMatrix,
    PdfRestore,
    // e-TeX/LuaTeX catcode table primitives. LaTeX/expl3 uses these when the
    // engine exposes the LuaTeX-style cctab path; append-only to preserve .fmt
    // primitive numbering for existing variants.
    CatcodeTable,
    InitCatcodeTable,
    SaveCatcodeTable,
    // hyperref 最小路径依赖的 pdfTeX PDF 原语族（第二十三刀）：
    // 注册为 DVI 兼容 stub，按 pdfTeX 参数形态吞参并发/保留标记；PDF 后端
    // 消费 Catalog/Info/Link/Dest/ColorStack 是后续刀口。变体仍追加在尾部，
    // 保持既有 .fmt 原语编号不重排。
    PdfMinorVersion,
    PdfInfo,
    PdfCatalog,
    PdfLinkMargin,
    PdfColorStack,
    PdfDest,
    PdfStartLink,
    PdfEndLink,
    // microtype 尾刀（刀H）：字符凸出/字体扩展原语族。变体仍追加在尾部，
    // 保持既有 .fmt 原语编号不重排。RpCode/LpCode 真语义（per-font 侧表，
    // 内存态不进 .fmt——见 protrusions.rs）；PdfMatch 真语义（受限正则子集，
    // primitive_pdf_match.rs）；PdfFontExpand 吞参 stub（NTex 无字体扩展引擎）。
    RpCode,
    LpCode,
    PdfMatch,
    PdfFontExpand,
    // microtype 最后 2 错（刀 I）：\pdfprotrudechars/\pdfadjustspacing——pdfTeX
    // 内部整数参数（misc 69/70，模式开关；NTex 暂无凸出/字距扩展引擎行为，
    // 只需可赋可读）。microtype-pdftex.def L1334-1335 以 `\let` 建别名后赋值，
    // 未注册时 `\let` 自未定义 cs 传染报 Undefined。变体仍追加在尾部，
    // 保持既有 .fmt 原语编号不重排。
    PdfProtrudeChars,
    PdfAdjustSpacing,
    // pgfsys PDF backend primitives; append to preserve serialized numbering.
    PdfObj, PdfXForm, PdfRefXForm, PdfLastXForm, PdfLastObj, PdfRefObj,
    PdfLiteral, PdfSavePos, PdfLastXPos, PdfLastYPos, PdfLastForm,
    PdfPageResources, PdfImage, PdfForm,
    // l3kernel `\shellescape`（expl3-code L907 `\__kernel_primitive:NN
    // \shellescape \tex_shellescape:D`）。变体追加在尾部，保持既有 .fmt
    // 原语编号不重排（`#[repr(u16)]` 判别式按序序列化，中部插入=全部错位，
    // 2026-10-22 R24 首版实锤：最小 article 文件名解析链连环炸）。
    ShellEscape,
    // beamer/hyperref 闭环（2026-10-24）：\\pdfpageattr/\\pdfpagesattr——pdfTeX
    // 的内部 toks 参数（tex.web `local_base` 域 toks 槽，**非**普通 toks 寄存器：
    // GT 实测 \\toks32765 与 \\pdfpageattr 互相隔离，两名字独立存储）。
    // 变体追加在尾部，保持既有 .fmt 原语编号不重排。
    PdfPageAttr,
    PdfPagesAttr,
    // minted/pdftexcmds 闭环（2026-10-25）：`\pdfmdfivesum`——pdfTeX 可展开
    // 摘要原语（primitive_pdf_mdfive.rs 真语义）。变体追加在尾部，保持既有
    // .fmt 原语编号不重排。
    PdfMdfiveSum,
    // standalone.cls 闭环（2026-10-26）：`\pdffilemoddate{<file>}`——pdfTeX
    // 可展开文件时间原语，返回 PDF 日期串 `D:YYYYMMDDHHMMSS+hh'mm'`（本地
    // 时区偏移；GT pdflatex 实测）。NTex 输出 UTC + `Z`（VFS 只供 epoch 秒，
    // 无时区；混用外部本地日期串不保证一致，偏差登记 KNOWN-SIMPLIFICATIONS）。
    // 文件不存在 → 空展开（GT MISS=[] 实测；`\iffilemod@direct` 探测
    // `\pdffilemoddate` 在场性，缺注册即 `filemod` PackageError）。
    // 变体追加在尾部，保持既有 .fmt 原语编号不重排。
    PdfFileModDate,
    // amsldoc 二跑闭环（2026-10-27）：`\pdfoutline`——pdfTeX 书签原语
    //（hyperref `\BOOKMARK` 链经 hpdftex.def L1811 `\Hy@OutlineName` 发射
    // `\pdfoutline goto name{..}count..{..}`，**goto 在前 count 在后**，
    // 关键字序与手册形式 `[attr][count]<action>{title}` 相反——消费器按
    // 弹性序扫描，两形态都收）。DVI 无 outline 对象：按参数形态吞参 +
    // PDF-PRIMITIVE-STUB 标记（与 pdfdest/pdfstartlink 同纪律，不收 token
    // 进正文流）。变体追加在尾部，保持既有 .fmt 原语编号不重排。
    PdfOutline,
    // XeTeX 身份与原生字体查询；追加编号，保持旧 fmt 编码兼容。
    XeTeXVersion,
    XeTeXRevision,
    Ucharcat,
    XeTeXFontType,
    XeTeXCountVariations,
    XeTeXOTCountScripts,
    XeTeXOTCountLanguages,
    XeTeXOTCountFeatures,
    XeTeXOTScriptTag,
    XeTeXOTLanguageTag,
    XeTeXOTFeatureTag,
    XeTeXFeatureName,
    XeTeXSelectorName,
    XeTeXIsExclusiveFeature,
    Umathcode,
    // xeCJK 所需 XeTeX 字符类与字形度量原语；追加在尾部，保持既有 .fmt 原语编号不重排。
    XeTeXCharClass,
    XeTeXInterCharToks,
    XeTeXCharGlyph,
    XeTeXGlyphBounds,
}
