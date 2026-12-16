//! 内部参数（M3-2-2/3-3/M3-5/M4-4）：`\parindent`、`\baselineskip`、`\lineskip`、
//! `\lineskiplimit`、`\hsize`、`\tolerance`、`\vsize`、`\topskip`、`\maxdepth`、`\parskip`、
//! 显示数学间距（`\abovedisplayskip` 等 4 个 glue + 前后 penalty）。
//!
//! TeX 的内部参数存储在 eqtb；这里用独立结构体持有。赋值走组作用域
//! （`SavedValue::Param`），值变化经 [`CoreSink::param_changed`] 事件
//! 镜像给排版器（ntex-layout），排版器据此计算段落缩进、interline glue 与折行。

use std::collections::BTreeSet;

use crate::register::{Glue, SP_PER_PT};

/// `\interactionmode` 在 misc int 表中的槽位。
pub const MISC_INTERACTION_MODE: usize = 19;

/// 参数种类。
///
/// `Ord/PartialOrd`：增量参数归因把变化键收进 `BTreeSet<ParamKey>`（`ParamKey::Named`
/// 直接包 `ParamKind`），需要全序。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ParamKind {
    ParIndent,
    BaselineSkip,
    LineSkip,
    LineSkipLimit,
    /// `\hsize`：行目标宽度（折行用）。
    HSize,
    /// `\tolerance`：可接受的最大 badness（折行用）。
    Tolerance,
    /// `\vsize`：页目标高度（断页 DP 用，M3-5）。
    VSize,
    /// `\topskip`：每页首行顶部的胶水（M3-5）。
    TopSkip,
    /// `\maxdepth`：页面最后盒子的最大深度（M3-5）。
    MaxDepth,
    /// `\parskip`：段落之间的胶水（M3-5）。
    ParSkip,
    /// ETRIP 冲刺：`\parfillskip`：段落末行填充胶水（plain 默认 0pt plus 1fil）。
    ParFillSkip,
    /// TRIP 冲刺：`\xspaceskip`：句后空格胶水（plain 默认 0pt；L410 `\advance\xspaceskip by-\xspaceskip`）。
    XSpaceSkip,
    // M4-4 显示数学间距
    /// `\abovedisplayskip`：显示公式上方间距（末行不短时）。
    AboveDisplaySkip,
    /// `\belowdisplayskip`：显示公式下方间距（末行不短时）。
    BelowDisplaySkip,
    /// `\abovedisplayshortskip`：显示公式上方间距（末行短时）。
    AboveDisplayShortSkip,
    /// `\belowdisplayshortskip`：显示公式下方间距（末行短时）。
    BelowDisplayShortSkip,
    /// `\predisplaypenalty`：显示公式前断页惩罚（plain 默认 10000 = 禁断）。
    PreDisplayPenalty,
    /// `\postdisplaypenalty`：显示公式后断页惩罚（plain 默认 0）。
    PostDisplayPenalty,
    // ETRIP 第二波：段落/断页参数（plain 默认）
    /// `\leftskip`：段落左侧悬挂胶水（plain 默认 0pt）。
    LeftSkip,
    /// `\rightskip`：段落右侧悬挂胶水（plain 默认 0pt）。
    RightSkip,
    /// `\prevdepth`：上一行 depth（段落开头 interline glue 用；无前一行 = -1000pt（tex.web ignore_depth））。
    PrevDepth,
    /// `\interlinepenalty`：行间断页惩罚（plain 默认 0）。
    InterLinePenalty,
    /// `\clubpenalty`：段首行后断页惩罚（plain 默认 150）。
    ClubPenalty,
    /// `\widowpenalty`：段尾行（寡行）断页惩罚（plain 默认 150）。
    WidowPenalty,
    /// `\displaywidowpenalty`：显示公式前段尾行断页惩罚（plain 默认 50）。
    DisplayWidowPenalty,
    // TRIP 冲刺：补充标准参数
    /// `\hangindent`：TRIP 冲刺补充标准参数。
    HangIndent,
    /// `\spaceskip`：TRIP 冲刺补充标准参数。
    SpaceSkip,
    /// `\tabskip`：TRIP 冲刺补充标准参数。
    TabSkip,
    /// `\lastskip`：TRIP 冲刺补充标准参数。
    LastSkip,
    /// `\hfuzz`：TRIP 冲刺补充标准参数。
    Hfuzz,
    /// `\vfuzz`：TRIP 冲刺补充标准参数。
    Vfuzz,
    /// `\boxmaxdepth`：TRIP 冲刺补充标准参数。
    BoxMaxDepth,
    /// `\splitmaxdepth`：TRIP 冲刺补充标准参数。
    SplitMaxDepth,
    /// `\splittopskip`：TRIP 冲刺补充标准参数。
    SplitTopSkip,
    /// `\emergencystretch`：TRIP 冲刺补充标准参数。
    EmergencyStretch,
    /// `\displaywidth`：显示公式行宽（tex.web init_math「Calculate the length,
    /// l, and the shift amount, s」的 `l:=hsize`——进入 `$$` 时由引擎写入；
    /// `assign_dimen` 语义，用户同样可显式赋值，组内赋值随组回滚）。
    DisplayWidth,
    /// `\displayindent`：TRIP 冲刺补充标准参数。
    DisplayIndent,
    /// `\delimitershortfall`：TRIP 冲刺补充标准参数。
    DelimiterShortfall,
    /// `\mathsurround`：数学公式周围水平间距（TeX **dimen** 参数，非整数；
    /// plain 默认 0pt。此前误登记为 int 导致 `\mathsurround.11em` 报 Missing number）。
    MathSurround,
    /// `\lastkern`：TRIP 冲刺补充标准参数。
    LastKern,
    /// `\pagestretch` 等：页面胶水内部量（TRIP L249 可写）。
    PageStretch,
    PageFilStretch,
    PageFillStretch,
    // ETRIP 冲刺：TeX 内部整数参数（非排版参数，仅存储/回读）
    /// `\endlinechar`：行尾字符（TeX initex 默认 13 = CR；-1 表示不追加）。
    EndlineChar,
    /// `\newlinechar`：换行字符（TeX 默认 -1 = 未激活）。
    NewlineChar,
    /// `\defaulthyphenchar`：缺省断字符（TeX initex 默认 45 = `-`）。
    DefaultHyphenChar,
    /// `\defaultskewchar`：缺省 skew 字符（TeX 默认 -1 = 未激活）。
    DefaultSkewChar,
    /// TRIP：`\mag`：放大倍数（TeX initex 默认 1000；TRIP L67 设 2000）。
    Mag,
    // TRIP 冲刺：TeX initex 预定义 dimen 内部参数（数学/排版）
    /// `\nulldelimiterspace`：空定界符占位宽度（TeX initex 默认 1.2pt）。
    NullDelimiterSpace,
    /// `\scriptspace`：上下标与主符号间距（TeX initex 默认 0.5pt）。
    ScriptSpace,
    /// `\overfullrule`：超满提示条宽度（TeX initex 默认 5pt；0 关闭提示）。
    OverfullRule,
    /// `\voffset`：整页纵向偏移（TeX initex 默认 0pt）。
    VOffset,
    /// `\hoffset`：整页横向偏移（TeX initex 默认 0pt）。
    HOffset,
    /// pdfTeX `\pdflinkmargin`：链接矩形外扩尺寸（默认 0pt）。
    PdfLinkMargin,
    /// TeX/e-TeX 内部整数参数（ETRIP 冲刺）：`misc[idx]`（见 [`MISC_INTS`]）。
    MiscInt(usize),
}

/// 参数值：尺寸（dimen）、胶水（glue）或整数（number）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamValue {
    Dimen(i64),
    Glue(Glue),
    Number(i64),
}

/// 内部整数参数总数（TeX/e-TeX 内部整数，ETRIP/TRIP 冲刺；仅存储/回读）。
/// 下标与 [`crate::expand::int_param_index`] 的映射一致。
pub const MISC_INTS: usize = 71;

/// `\pdfoutput` 在 [`Params::misc`] 中的下标。0 选择 DVI 图形驱动；非 0
/// 让兼容宏包选择 pdfTeX 图片原语（NTex 仍可把最终页面承载为 DVI）。
pub const MISC_PDF_OUTPUT: usize = 63;

/// `\utfinputmode` 在 [`Params::misc`] 中的下标（M9 中文刀 2）：
/// 源文件输入编码开关，0 = bytes（默认）、非 0 = UTF-8 解码。
pub const MISC_UTF_INPUT_MODE: usize = 65;

/// `\cjkbreakmode` 在 [`Params::misc`] 中的下标（M9 中文刀 5）：
/// 汉字字间断点开关，0 = 关（默认，TeX 原语义——汉字之间无胶水、无断点）、
/// 非 0 = 开（段落关闭时于可断的汉字字间插入零宽可拉伸胶水，等价 XeTeX 的
/// inter-character skip；`\hsize` 装不下的中文行因此能折行而非 Overfull）。
pub const MISC_CJK_BREAK_MODE: usize = 66;

/// `\pdflastximage` 在 [`Params::misc`] 中的下标（图片管线 Step A）：
/// 最近一次 `\pdfximage` 的 xobject id，0 = 尚无图（pdfTeX 同口径）。
pub const MISC_PDF_LAST_XIMAGE: usize = 67;

/// `\pdfminorversion` 在 [`Params::misc`] 中的下标。pdfTeX 默认 PDF 版本
/// 随发行变化；DVI 模式下 hyperref 只需要可赋可读，取 5（PDF 1.5）作稳定默认。
pub const MISC_PDF_MINOR_VERSION: usize = 68;

/// microtype 尾刀（刀 I）：`\pdfprotrudechars` 在 [`Params::misc`] 中的下标。
/// pdfTeX 字符凸出模式开关：0 = 关、1 = 段落级 remap、2 = character 级。
/// NTex 暂无凸出引擎行为，但 microtype（microtype-pdftex.def L1334）以
/// `\let\MT@protrudechars\pdfprotrudechars` 建别名再 `\MT@protrudechars=…`
/// 赋值——必须可赋可读，`\let` 链才成立。
pub const MISC_PDF_PROTRUDE_CHARS: usize = 69;

/// microtype 尾刀（刀 I）：`\pdfadjustspacing` 在 [`Params::misc`] 中的下标。
/// pdfTeX 字距调整档位：0 = 关、1/2 = 以字体扩展量调整 stretch/shrink 的两档。
/// NTex 暂无字体扩展引擎行为，microtype 同样以 `\let` 别名后赋值（L1335）。
pub const MISC_PDF_ADJUST_SPACING: usize = 70;

/// `\lefthyphenmin` 在 [`Params::misc`] 中的下标（tex.web `left_hyphen_min_code`
/// = int_base+51，本地内部整数序号 10）。
///
/// 语义（tex.web §924 `hyphenate` 的 `found:` 标签、§927 的 `norm_min`）：
/// 断点 `j`（`j` = 断点**左侧**的字母数）只在 `l_hyf <= j <= hn - r_hyf` 时保留；
/// 赋值时按 `norm_min` 钳到 `[1, 63]`，故 `j = 0`（词首断点）恒不可达。
pub const MISC_LEFT_HYPHEN_MIN: usize = 10;

/// `\righthyphenmin` 在 [`Params::misc`] 中的下标（tex.web `right_hyphen_min_code`
/// = int_base+52，本地内部整数序号 11）。语义见 [`MISC_LEFT_HYPHEN_MIN`]。
pub const MISC_RIGHT_HYPHEN_MIN: usize = 11;

// ---------- 参数槽级归因（M5 阶段六第二十七刀）----------
//
// 第二十五刀把**寄存器**从"全局失效"改成槽级归因；参数此前仍整体比较。
// 第二十六刀勘察证明照抄寄存器方案不够：`\string` 隐式读 `\escapechar`（名字闭包
// 不含 escapechar），且 `\pdfrandomseed` 是 misc 64 不在 `int_param_index`。
// 本刀采用**默认全局 + 已审计白名单**的首片：`ATTRIBUTED_PARAMS` 列出的参数按
// 名字集合（读 ∪ 写，超近似）做槽级归因，其余参数一律走全局失效（默认拒绝）。

/// 参数变化键：`Named` = 54 个具名字段之一，`Misc` = `misc` 数组下标。
/// 可进 `BTreeSet`（`ParamKind` 已 `Ord`），便于穷举比较结果去重 + 确定性排序。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ParamKey {
    Named(ParamKind),
    Misc(usize),
}

/// 已审计可归因参数：键 → 触及该参数的 cs 名字集合（读 ∪ 写，超近似）。
///
/// **不在表里的参数一律走全局失效**（`ChainDelta::param_global`），保持现状行为。
/// 白名单名字集合宁多勿漏：多报只会多算几个段（性能损失），漏报会让缓存错（正确性
/// 铁律不允许）。报错消息会嵌入 escapechar，但那部分由 core 侧「出错段一律不复用」
/// 闸覆盖，不依赖这里的名字集合。
pub const ATTRIBUTED_PARAMS: &[(ParamKey, &[&str])] = &[
    // misc 64 = \pdfrandomseed：读点 scan.rs/primitive_expand.rs/expr.rs/save.rs，
    // 写点 \pdfsetrandomseed 与 \pdfuniformdeviate（后者推进种子）。
    (
        ParamKey::Misc(64),
        &["pdfrandomseed", "pdfsetrandomseed", "pdfuniformdeviate"],
    ),
    // misc 34 = \escapechar：读点分四类（第二十六/二十七刀 + review 补齐）：
    //   ① string_token / detokenize_token / pdf_detokenize_bytes：
    //      \string/\detokenize/\scantokens/\pdfstrcmp/\pdfmatch/\pdfmdfivesum；
    //   ② expand_to_string / escape_char_str 构串入口（io.rs:867、primitive.rs:336、
    //      align.rs:447）：\show/\showthe/\showbox/\showlists/\showifs/\showgroups/
    //      \meaning/\message/\errmessage/\write/\showtokens/\special/\pdfliteral/
    //      \pdfsetmatrix/\pdfximage/\mark(\mark 文本走 detokenize_token)/\marks 族/
    //      \halign/\valign preamble 名字显示；
    //   ③ tracing 族：\tracingassigns/\tracingrestores 的 changing/into/reassigning
    //      /restoring 行经 esc() 读 escapechar——tracing 开启状态本身的变化由
    //      `Params::tracing_esc_active` 闸全局失效；这里的名字只覆盖「段内临时开启、
    //      组尾恢复」使净状态中性的情形；
    //   ④ \shipout/\end/\output 触发的延迟 \write flush（flush_writes →
    //      expand_to_string）。
    // 赋值走通用 misc int 臂（词法上进 read_cs/write_cs）。
    (
        ParamKey::Misc(34),
        &[
            "escapechar",
            "string",
            "detokenize",
            "scantokens",
            "pdfstrcmp",
            "pdfmatch",
            "pdfmdfivesum",
            "show",
            "showthe",
            "showbox",
            "showlists",
            "showifs",
            "showgroups",
            "showtokens",
            "meaning",
            "message",
            "errmessage",
            "write",
            "special",
            "pdfliteral",
            "pdfsetmatrix",
            "pdfximage",
            "mark",
            "marks",
            "topmark",
            "firstmark",
            "botmark",
            "splitfirstmark",
            "splitbotmark",
            "topmarks",
            "firstmarks",
            "botmarks",
            "splitfirstmarks",
            "splittopmarks",
            "halign",
            "valign",
            "tracingstats",
            "tracinglostchars",
            "tracingonline",
            "tracingcommands",
            "tracingrestores",
            "tracingassigns",
            "tracinggroups",
            "tracingifs",
            "tracingscantokens",
            "tracingnesting",
            "tracingpages",
            "tracingmacros",
            "tracingoutput",
            "tracingparagraphs",
            "shipout",
            "end",
            "output",
        ],
    ),
];

/// 该键是否已审计可归因（在白名单里）。
pub fn is_attributed_param(key: &ParamKey) -> bool {
    ATTRIBUTED_PARAMS.iter().any(|(k, _)| k == key)
}

/// 系统时间 → (日, 月, 年, 自午夜分钟数)（tex.web `date_and_time`；\day/\month/\year/\time）。
/// 公历转换用 Howard Hinnant 的 days-from-civil 逆算法（无外部依赖）。
fn system_date_time() -> [i64; 4] {
    // WASM（M8-A 骨架线）：wasm32-unknown-unknown 的 std 无 OS 时钟（SystemTime::now()
    // 直接 panic），而 js-sys Date 会把 wasm-bindgen 系依赖引进 ntex-core——取固定值。
    // 偏差：wasm 侧 \day/\month/\year/\time 不反映宿主时钟，恒为 1970-01-01 00:00
    // （换确定性：同输入同输出）；接真实时钟留给 B 档（js-sys 只进 ntex-wasm）。
    #[cfg(target_arch = "wasm32")]
    let secs: i64 = 0;
    #[cfg(not(target_arch = "wasm32"))]
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let minutes = secs.rem_euclid(86_400) / 60;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    [d, m, y, minutes]
}

/// 内部整数参数默认值（TeX INITEX 初表）。
pub fn default_misc() -> [i64; MISC_INTS] {
    // 日期时间（tex.web date_and_time）：系统时钟 → (日, 月, 年, 分钟)
    let dt = system_date_time();
    [
        0,     // 0 TracingStats
        1,     // 1 TracingLostChars（既有兼容默认）
        0,     // 2 TracingOnline
        0,     // 3 TracingCommands
        0,     // 4 TracingRestores
        0,     // 5 TracingAssigns
        0,     // 6 TracingGroups
        0,     // 7 TracingIfs
        0,     // 8 TracingScantokens
        0,     // 9 TracingNesting
        2,     // 10 LeftHyphenMin
        3,     // 11 RightHyphenMin
        1000,  // 12 HBadness
        100,   // 13 PreTolerance
        0,     // 14 ShowBoxDepth
        5,     // 15 ShowBoxBreadth
        0,     // 16 Language
        0,     // 17 SavingHyphCodes
        0,     // 18 SavingVDiscards
        0,     // 19 InteractionMode（驱动以 batchmode 启动）
        0,     // 20 TeXXeTState
        0,     // 21 (unused；曾是 \mathsurround，已改 dimen 参数)
        0,     // 22 LastLineFit
        0,     // 23 PredisplayDirection
        -1,    // 24（曾映射 \everyeof，已改 toks 字段语义，槽位保留占位）
        0,     // 25 DeadCycles（输出例程循环计数）
        0,     // 26 TracingMacros
        0,     // 27 TracingOutput
        100,   // 28 ErrorContextLines
        0,     // 29 TracingParagraphs（折行追踪；plain 默认 0）
        0,     // 30 PageDiscards（e-TeX：保存页面丢弃物；0=不保存）
        0,     // 31 SplitDiscards（e-TeX：保存 vsplit 丢弃物；0=不保存）
        2,     // 32 LostChars
        901,   // 33 DelimiterFactor
        92,    // 34 EscapeChar（initex 默认 92 = `\`；控制序列显示用 escape 字符）
        1000,  // 35 VBadness
        0,     // 36 GlobalDefs（plain 默认 0）
        0,     // 37 FloatingPenalty（plain 默认 0）
        10,    // 38 LinePenalty
        700,   // 39 BinoPenalty
        500,   // 40 RelPenalty
        10000, // 41 AdjDemerits
        0,     // 42 Looseness（plain 默认 0）
        25,    // 43 MaxDeadCycles（plain 默认 25）
        1,     // 44 HangAfter（plain 默认 1）
        1,     // 45 Uchyph
        -1,    // 46 Fam（plain 默认 -1）
        50,    // 47 HyphenPenalty
        10000, // 48 DoubleHyphenDemerits
        5000,  // 49 FinalHyphenDemerits
        0,     // 50 HoldingInserts（plain 默认 0）
        0,     // 51 PrevGraf（只读内部量：上一段落行数；plain 默认 0）
        0,     // 52 InsertPenalties（只读内部量：插入惩罚；plain 默认 0）
        // 53-56：日期时间（TeX initex 启动时设为系统时间 date_and_time）
        dt[0], // 53 Day
        dt[1], // 54 Month
        dt[2], // 55 Year
        dt[3], // 56 Time（自午夜分钟数）
        0,     // 57 BrokenPenalty（断行惩罚；plain 默认 0）
        0,     // 58 ExHyphenPenalty（显式连字符惩罚；plain 默认 0）
        0,     // 59 TracingPages（断页追踪开关；plain 默认 0）
        0,     // 60 Pausing（交互暂停开关；plain 默认 0）
        0,     // 61 SetLanguage（当前语言；plain 默认 0）
        0,     // 62 OutputPenalty（\\output 时惩罚；plain 默认 0）
        // LaTeX 兼容第八刀：pdfTeX 原语状态
        0, // 63 \pdfoutput（pdfTeX 默认 0 = DVI 模式；NTex 亦输出 DVI）
        1, // 64 \pdfrandomseed（随机种子状态；\pdfsetrandomseed 写、
        //        \pdfuniformdeviate 推进。pdfTeX 出厂种子非 0，取 1 避免首个
        //        随机数序列恒 0——LCG 平凡不动点）
        // M9 中文刀 2：\utfinputmode（源文件输入编码开关；initex 默认 0 = bytes——
        // 8-bit 逐字节语义原样保留，TRIP/ETRIP 口径零影响；置 1 后源码按 UTF-8
        // 解码，多字节序列合并为单个 21-bit 字符 token，>255 码位默认 letter）
        0,
        // M9 中文刀 5：\cjkbreakmode（汉字字间断点开关；initex 默认 0 = 关——
        // TeX 原语义：汉字之间既无胶水也无断点，长中文行只能 Overfull 出页；
        // 置 1 后段落关闭时于可断字间插入零宽可拉伸胶水，行得以折行并按字间
        // 距对齐。默认关保证 TRIP/ETRIP/expl3 的逐字节口径零影响）
        0,
        // 图片管线 Step A：\pdflastximage（最近一次 \pdfximage 的 xobject id；
        // initex 默认 0 = 无图。运行时状态，不入 .fmt 语义）
        0,
        // hyperref PDF 原语 stub：\pdfminorversion（可赋可读；不影响 DVI 输出）
        5,
        // microtype 尾刀（刀 I）：\pdfprotrudechars（pdfTeX 默认 0 = 关凸出；
        // NTex 暂无凸出引擎行为，仅可赋可读供 \let 别名链）
        0,
        // microtype 尾刀（刀 I）：\pdfadjustspacing（pdfTeX 默认 0 = 关字距调整；
        // NTex 暂无字体扩展引擎行为，仅可赋可读供 \let 别名链）
        0,
    ]
}

/// 内部参数集合（单位 sp）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Params {
    /// `\parindent`：段落首行缩进（可为负）。
    pub parindent: i64,
    /// `\baselineskip`：行间胶水。
    pub baselineskip: Glue,
    /// `\lineskip`：行间距小于 `\lineskiplimit` 时使用的胶水。
    pub lineskip: Glue,
    /// `\lineskiplimit`：行间胶水切换阈值。
    pub lineskiplimit: i64,
    /// `\hsize`：行目标宽度（TeX INITEX 默认 0pt）。
    pub hsize: i64,
    /// `\tolerance`：可接受最大 badness（TeX INITEX 默认 10000）。
    pub tolerance: i64,
    /// `\vsize`：页目标高度（TeX INITEX 默认 0pt）。
    pub vsize: i64,
    /// `\topskip`：页首行顶部胶水（TeX INITEX 默认 0pt）。
    pub topskip: Glue,
    /// `\maxdepth`：页面最后盒子最大深度（TeX INITEX 默认 0pt）。
    pub maxdepth: i64,
    /// `\parskip`：段落间胶水（plain 默认 0pt plus 1pt）。
    pub parskip: Glue,
    /// `\parfillskip`：段落末行填充胶水（plain 默认 0pt plus 1fil；fil 阶隐含）。
    pub parfillskip: Glue,
    /// `\xspaceskip`：句后空格胶水（plain 默认 0pt）。
    pub xspaceskip: Glue,
    // M4-4 显示数学间距（plain 默认）
    /// `\abovedisplayskip`（plain 默认 12pt plus 3pt minus 9pt）。
    pub abovedisplayskip: Glue,
    /// `\belowdisplayskip`（plain 默认 12pt plus 3pt minus 9pt）。
    pub belowdisplayskip: Glue,
    /// `\abovedisplayshortskip`（plain 默认 0pt plus 3pt）。
    pub abovedisplayshortskip: Glue,
    /// `\belowdisplayshortskip`（plain 默认 7pt plus 3pt minus 4pt）。
    pub belowdisplayshortskip: Glue,
    /// `\predisplaypenalty`（plain 默认 10000）。
    pub predisplaypenalty: i64,
    /// `\postdisplaypenalty`（plain 默认 0）。
    pub postdisplaypenalty: i64,
    // ETRIP 第二波：段落/断页参数
    /// `\leftskip`（plain 默认 0pt）。
    pub leftskip: Glue,
    /// `\rightskip`（plain 默认 0pt）。
    pub rightskip: Glue,
    /// `\prevdepth`（initex 默认 -1000pt = ignore_depth；单位 sp）。
    pub prevdepth: i64,
    /// `\interlinepenalty`（plain 默认 0）。
    pub interlinepenalty: i64,
    /// `\clubpenalty`（plain 默认 150）。
    pub clubpenalty: i64,
    /// `\widowpenalty`（plain 默认 150）。
    pub widowpenalty: i64,
    /// `\displaywidowpenalty`（plain 默认 50）。
    pub displaywidowpenalty: i64,
    /// TRIP 冲刺补充：`\hangindent`。
    pub hangindent: Glue,
    /// TRIP 冲刺补充：`\spaceskip`。
    pub spaceskip: Glue,
    /// TRIP 冲刺补充：`\tabskip`。
    pub tabskip: Glue,
    /// TRIP 冲刺补充：`\lastskip`。
    pub lastskip: Glue,
    /// TRIP 冲刺补充：`\hfuzz`。
    pub hfuzz: i64,
    /// TRIP 冲刺补充：`\vfuzz`。
    pub vfuzz: i64,
    /// TRIP 冲刺补充：`\boxmaxdepth`。
    pub boxmaxdepth: i64,
    /// TRIP 冲刺补充：`\splitmaxdepth`。
    pub splitmaxdepth: i64,
    /// TRIP 冲刺补充：`\splittopskip`。
    pub splittopskip: Glue,
    /// TRIP 冲刺补充：`\emergencystretch`。
    pub emergencystretch: i64,
    /// `\displaywidth`：显示公式行宽（进入 `$$` 时引擎写 `\hsize`；
    /// LaTeX `displaylines`/`amsmath multline` 赖此定行盒宽）。
    pub displaywidth: i64,
    /// TRIP 冲刺补充：`\displayindent`。
    pub displayindent: i64,
    /// TRIP 冲刺补充：`\delimitershortfall`。
    pub delimitershortfall: i64,
    /// `\mathsurround`：数学公式周围水平间距（dimen；plain 默认 0pt）。
    pub mathsurround: i64,
    /// TRIP 冲刺补充：`\lastkern`。
    pub lastkern: i64,
    /// TRIP 冲刺补充：`\pagestretch`（页面自然胶水）。
    pub pagestretch: Glue,
    /// TRIP 冲刺补充：`\pagefilstretch`。
    pub pagefilstretch: Glue,
    /// TRIP 冲刺补充：`\pagefillstretch`。
    pub pagefillstretch: Glue,
    /// `\endlinechar`（TeX initex 默认 13）。
    pub endlinechar: i64,
    /// `\newlinechar`（TeX 默认 -1 = 未激活）。
    pub newlinechar: i64,
    /// `\defaulthyphenchar`（TeX initex 默认 45 = `-`）。
    pub defaulthyphenchar: i64,
    /// `\defaultskewchar`（TeX 默认 -1 = 未激活）。
    pub defaultskewchar: i64,
    /// TRIP：`\mag`：放大倍数（TeX initex 默认 1000）。
    pub mag: i64,
    /// `\nulldelimiterspace`（TeX initex 默认 1.2pt = 78643sp）。
    pub nulldelimiterspace: i64,
    /// `\scriptspace`（TeX initex 默认 0.5pt）。
    pub scriptspace: i64,
    /// `\overfullrule`（TeX initex 默认 5pt）。
    pub overfullrule: i64,
    /// `\voffset`（TeX initex 默认 0pt）。
    pub voffset: i64,
    /// `\hoffset`（TeX initex 默认 0pt）。
    pub hoffset: i64,
    /// `\pdflinkmargin`（pdfTeX PDF 链接矩形边距；默认 0pt）。
    pub pdflinkmargin: i64,
    /// TeX/e-TeX 内部整数参数（ETRIP 冲刺；下标见 [`MISC_INTS`]）。
    pub misc: [i64; MISC_INTS],
}

impl Default for Params {
    /// TeX INITEX 初表（tex.web L4703/L5233-5236 + 10-15 iniTeX 实测探针）：
    /// glue/dimen 表全零（`\the\baselineskip`=0.0pt、`\the\parfillskip`=0.0pt、
    /// `\the\abovedisplayskip`=0.0pt）；整数表仅 `mag=1000、tolerance=10000、
    /// hangafter=1、maxdeadcycles=25、escapechar='\', endlinechar=13` 非零。
    /// plain 格式层负责排版默认值（`\hsize=6.5in、\tolerance=200` 等——
    /// resources/plain.tex L279-380 自带全套）。misc 整数表维持 plain 兼容
    /// 默认（偏离 INITEX 的保护性分歧，见 KNOWN-SIMPLIFICATIONS）。
    fn default() -> Self {
        Self {
            parindent: 0,
            baselineskip: Glue::ZERO,
            lineskip: Glue::new(0, 0, 0),
            lineskiplimit: 0,
            hsize: 0,
            // tex.web L5235：tolerance:=10000（INITEX 唯一非零断点容忍度；
            // plain.tex L282 自行降为 200）。历史上 A1 曾为旧折行器 O(n²)
            // 借 200 掩护——分层后由 plain 层供 200，引擎初表对齐 tex.web。
            tolerance: 10_000,
            vsize: 0,
            topskip: Glue::ZERO,
            maxdepth: 0,
            parskip: Glue::ZERO,
            parfillskip: Glue::ZERO,
            xspaceskip: Glue::new(0, 0, 0),
            // M4-4 显示数学间距：INITEX 全零（GT 探针 ABV/BLW/ABVS/BLWS=0.0pt）；
            // plain.tex L360-363 供 12pt plus3pt minus9pt 等。
            abovedisplayskip: Glue::ZERO,
            belowdisplayskip: Glue::ZERO,
            abovedisplayshortskip: Glue::ZERO,
            belowdisplayshortskip: Glue::ZERO,
            predisplaypenalty: 0,
            postdisplaypenalty: 0,
            // ETRIP 第二波：段落/断页参数（plain 默认；INITEX 口径全零，
            // plain.tex L287-293 供 150/150/50——暂维持，随 misc 表同批处理）
            leftskip: Glue::ZERO,
            rightskip: Glue::ZERO,
            prevdepth: -1_000 * SP_PER_PT, // tex.web ignore_depth，LaTeX 按精确值判断
            interlinepenalty: 0,
            clubpenalty: 150,
            widowpenalty: 150,
            displaywidowpenalty: 50,
            hangindent: Glue::ZERO,
            spaceskip: Glue::ZERO,
            tabskip: Glue::ZERO,
            lastskip: Glue::ZERO,
            hfuzz: 0,
            vfuzz: 0,
            boxmaxdepth: 0,
            splitmaxdepth: 0,
            splittopskip: Glue::ZERO,
            emergencystretch: 0,
            displaywidth: 0,
            displayindent: 0,
            delimitershortfall: 0,
            mathsurround: 0,
            lastkern: 0,
            pagestretch: Glue::new(0, 0, 0),
            pagefilstretch: Glue::new(0, 0, 0),
            pagefillstretch: Glue::new(0, 0, 0),
            // TeX 内部整数参数（initex 默认）
            endlinechar: 13,
            newlinechar: -1,
            defaulthyphenchar: 45,
            defaultskewchar: -1,
            mag: 1000,
            // TRIP 冲刺：TeX initex 默认（TeXbook 附录 D）
            nulldelimiterspace: 0,
            scriptspace: 0,
            overfullrule: 0,
            voffset: 0,
            hoffset: 0,
            pdflinkmargin: 0,
            misc: default_misc(),
        }
    }
}

impl Params {
    /// 逐字段解构比较（54 个具名字段 + misc 71 下标）——新增字段时「全量解构」
    /// 会在编译期强制在这里决定归因口径，漏比较会编译错。
    ///
    /// 相等字段不进集合；misc 逐下标比较（相等不进集合）。产出可进 `BTreeSet`
    /// 的确定性键集，供 `ChainDelta` 分拣白名单/全局失效。
    pub fn changed_keys(&self, other: &Params) -> BTreeSet<ParamKey> {
        let Params {
            parindent,
            baselineskip,
            lineskip,
            lineskiplimit,
            hsize,
            tolerance,
            vsize,
            topskip,
            maxdepth,
            parskip,
            parfillskip,
            xspaceskip,
            abovedisplayskip,
            belowdisplayskip,
            abovedisplayshortskip,
            belowdisplayshortskip,
            predisplaypenalty,
            postdisplaypenalty,
            leftskip,
            rightskip,
            prevdepth,
            interlinepenalty,
            clubpenalty,
            widowpenalty,
            displaywidowpenalty,
            hangindent,
            spaceskip,
            tabskip,
            lastskip,
            hfuzz,
            vfuzz,
            boxmaxdepth,
            splitmaxdepth,
            splittopskip,
            emergencystretch,
            displaywidth,
            displayindent,
            delimitershortfall,
            mathsurround,
            lastkern,
            pagestretch,
            pagefilstretch,
            pagefillstretch,
            endlinechar,
            newlinechar,
            defaulthyphenchar,
            defaultskewchar,
            mag,
            nulldelimiterspace,
            scriptspace,
            overfullrule,
            voffset,
            hoffset,
            pdflinkmargin,
            misc,
        } = self;
        let mut out = BTreeSet::new();
        macro_rules! named {
            ($field:ident => $kind:ident) => {
                if $field != &other.$field {
                    out.insert(ParamKey::Named(ParamKind::$kind));
                }
            };
        }
        named!(parindent => ParIndent);
        named!(baselineskip => BaselineSkip);
        named!(lineskip => LineSkip);
        named!(lineskiplimit => LineSkipLimit);
        named!(hsize => HSize);
        named!(tolerance => Tolerance);
        named!(vsize => VSize);
        named!(topskip => TopSkip);
        named!(maxdepth => MaxDepth);
        named!(parskip => ParSkip);
        named!(parfillskip => ParFillSkip);
        named!(xspaceskip => XSpaceSkip);
        named!(abovedisplayskip => AboveDisplaySkip);
        named!(belowdisplayskip => BelowDisplaySkip);
        named!(abovedisplayshortskip => AboveDisplayShortSkip);
        named!(belowdisplayshortskip => BelowDisplayShortSkip);
        named!(predisplaypenalty => PreDisplayPenalty);
        named!(postdisplaypenalty => PostDisplayPenalty);
        named!(leftskip => LeftSkip);
        named!(rightskip => RightSkip);
        named!(prevdepth => PrevDepth);
        named!(interlinepenalty => InterLinePenalty);
        named!(clubpenalty => ClubPenalty);
        named!(widowpenalty => WidowPenalty);
        named!(displaywidowpenalty => DisplayWidowPenalty);
        named!(hangindent => HangIndent);
        named!(spaceskip => SpaceSkip);
        named!(tabskip => TabSkip);
        named!(lastskip => LastSkip);
        named!(hfuzz => Hfuzz);
        named!(vfuzz => Vfuzz);
        named!(boxmaxdepth => BoxMaxDepth);
        named!(splitmaxdepth => SplitMaxDepth);
        named!(splittopskip => SplitTopSkip);
        named!(emergencystretch => EmergencyStretch);
        named!(displaywidth => DisplayWidth);
        named!(displayindent => DisplayIndent);
        named!(delimitershortfall => DelimiterShortfall);
        named!(mathsurround => MathSurround);
        named!(lastkern => LastKern);
        named!(pagestretch => PageStretch);
        named!(pagefilstretch => PageFilStretch);
        named!(pagefillstretch => PageFillStretch);
        named!(endlinechar => EndlineChar);
        named!(newlinechar => NewlineChar);
        named!(defaulthyphenchar => DefaultHyphenChar);
        named!(defaultskewchar => DefaultSkewChar);
        named!(mag => Mag);
        named!(nulldelimiterspace => NullDelimiterSpace);
        named!(scriptspace => ScriptSpace);
        named!(overfullrule => OverfullRule);
        named!(voffset => VOffset);
        named!(hoffset => HOffset);
        named!(pdflinkmargin => PdfLinkMargin);
        for (i, (a, b)) in misc.iter().zip(other.misc.iter()).enumerate() {
            if a != b {
                out.insert(ParamKey::Misc(i));
            }
        }
        out
    }

    /// 当前 `\tracingcommands`(misc 3) / `\tracingrestores`(misc 4) /
    /// `\tracingassigns`(misc 5) 是否有任一开启。
    ///
    /// 这些 tracing 的赋值/恢复追踪行经 `esc()` 读取 `\escapechar`（隐式读，
    /// 段内不必出现白名单名字）——`Misc(34)` 变化时 `ChainDelta::capture` 用本
    /// 方法判定是否必须全局失效（第二十七刀 review P1）；原语名集合只覆盖
    /// 「段内临时开启后组尾恢复」的净中性情形。
    pub fn tracing_esc_active(&self) -> bool {
        self.misc[3] > 0 || self.misc[4] > 0 || self.misc[5] > 0
    }

    /// 除**已审计白名单参数**外全部相等（白名单参数被 layout 忽略——排版器不读
    /// 它们，见第二十六刀 grep 证据：layout 非测试代码 `misc[34]`/`misc[64]` 零命中）。
    /// 这是本刀唯一的"忽略"面，不扩大到 layout 读集合推断。
    pub fn equal_except_attributed(&self, other: &Params) -> bool {
        self.changed_keys(other).iter().all(is_attributed_param)
    }

    pub fn get(&self, kind: ParamKind) -> ParamValue {
        match kind {
            ParamKind::ParIndent => ParamValue::Dimen(self.parindent),
            ParamKind::BaselineSkip => ParamValue::Glue(self.baselineskip),
            ParamKind::LineSkip => ParamValue::Glue(self.lineskip),
            ParamKind::LineSkipLimit => ParamValue::Dimen(self.lineskiplimit),
            ParamKind::HSize => ParamValue::Dimen(self.hsize),
            ParamKind::Tolerance => ParamValue::Number(self.tolerance),
            ParamKind::VSize => ParamValue::Dimen(self.vsize),
            ParamKind::TopSkip => ParamValue::Glue(self.topskip),
            ParamKind::MaxDepth => ParamValue::Dimen(self.maxdepth),
            ParamKind::ParSkip => ParamValue::Glue(self.parskip),
            ParamKind::ParFillSkip => ParamValue::Glue(self.parfillskip),
            ParamKind::XSpaceSkip => ParamValue::Glue(self.xspaceskip),
            ParamKind::AboveDisplaySkip => ParamValue::Glue(self.abovedisplayskip),
            ParamKind::BelowDisplaySkip => ParamValue::Glue(self.belowdisplayskip),
            ParamKind::AboveDisplayShortSkip => ParamValue::Glue(self.abovedisplayshortskip),
            ParamKind::BelowDisplayShortSkip => ParamValue::Glue(self.belowdisplayshortskip),
            ParamKind::PreDisplayPenalty => ParamValue::Number(self.predisplaypenalty),
            ParamKind::PostDisplayPenalty => ParamValue::Number(self.postdisplaypenalty),
            ParamKind::LeftSkip => ParamValue::Glue(self.leftskip),
            ParamKind::RightSkip => ParamValue::Glue(self.rightskip),
            ParamKind::PrevDepth => ParamValue::Dimen(self.prevdepth),
            ParamKind::InterLinePenalty => ParamValue::Number(self.interlinepenalty),
            ParamKind::ClubPenalty => ParamValue::Number(self.clubpenalty),
            ParamKind::WidowPenalty => ParamValue::Number(self.widowpenalty),
            ParamKind::DisplayWidowPenalty => ParamValue::Number(self.displaywidowpenalty),
            ParamKind::HangIndent => ParamValue::Glue(self.hangindent),
            ParamKind::SpaceSkip => ParamValue::Glue(self.spaceskip),
            ParamKind::TabSkip => ParamValue::Glue(self.tabskip),
            ParamKind::LastSkip => ParamValue::Glue(self.lastskip),
            ParamKind::Hfuzz => ParamValue::Dimen(self.hfuzz),
            ParamKind::Vfuzz => ParamValue::Dimen(self.vfuzz),
            ParamKind::BoxMaxDepth => ParamValue::Dimen(self.boxmaxdepth),
            ParamKind::SplitMaxDepth => ParamValue::Dimen(self.splitmaxdepth),
            ParamKind::SplitTopSkip => ParamValue::Glue(self.splittopskip),
            ParamKind::EmergencyStretch => ParamValue::Dimen(self.emergencystretch),
            ParamKind::DisplayWidth => ParamValue::Dimen(self.displaywidth),
            ParamKind::DisplayIndent => ParamValue::Dimen(self.displayindent),
            ParamKind::DelimiterShortfall => ParamValue::Dimen(self.delimitershortfall),
            ParamKind::MathSurround => ParamValue::Dimen(self.mathsurround),
            ParamKind::LastKern => ParamValue::Dimen(self.lastkern),
            ParamKind::PageStretch => ParamValue::Glue(self.pagestretch),
            ParamKind::PageFilStretch => ParamValue::Glue(self.pagefilstretch),
            ParamKind::PageFillStretch => ParamValue::Glue(self.pagefillstretch),
            ParamKind::EndlineChar => ParamValue::Number(self.endlinechar),
            ParamKind::NewlineChar => ParamValue::Number(self.newlinechar),
            ParamKind::DefaultHyphenChar => ParamValue::Number(self.defaulthyphenchar),
            ParamKind::DefaultSkewChar => ParamValue::Number(self.defaultskewchar),
            ParamKind::Mag => ParamValue::Number(self.mag),
            ParamKind::NullDelimiterSpace => ParamValue::Dimen(self.nulldelimiterspace),
            ParamKind::ScriptSpace => ParamValue::Dimen(self.scriptspace),
            ParamKind::OverfullRule => ParamValue::Dimen(self.overfullrule),
            ParamKind::VOffset => ParamValue::Dimen(self.voffset),
            ParamKind::HOffset => ParamValue::Dimen(self.hoffset),
            ParamKind::PdfLinkMargin => ParamValue::Dimen(self.pdflinkmargin),
            ParamKind::MiscInt(idx) => ParamValue::Number(self.misc[idx]),
        }
    }

    pub fn set(&mut self, kind: ParamKind, value: ParamValue) {
        match (kind, value) {
            (ParamKind::ParIndent, ParamValue::Dimen(v)) => self.parindent = v,
            (ParamKind::BaselineSkip, ParamValue::Glue(g)) => self.baselineskip = g,
            (ParamKind::LineSkip, ParamValue::Glue(g)) => self.lineskip = g,
            (ParamKind::LineSkipLimit, ParamValue::Dimen(v)) => self.lineskiplimit = v,
            (ParamKind::HSize, ParamValue::Dimen(v)) => self.hsize = v,
            (ParamKind::Tolerance, ParamValue::Number(v)) => self.tolerance = v,
            (ParamKind::VSize, ParamValue::Dimen(v)) => self.vsize = v,
            (ParamKind::TopSkip, ParamValue::Glue(g)) => self.topskip = g,
            (ParamKind::MaxDepth, ParamValue::Dimen(v)) => self.maxdepth = v,
            (ParamKind::ParSkip, ParamValue::Glue(g)) => self.parskip = g,
            (ParamKind::ParFillSkip, ParamValue::Glue(g)) => self.parfillskip = g,
            (ParamKind::XSpaceSkip, ParamValue::Glue(g)) => self.xspaceskip = g,
            (ParamKind::AboveDisplaySkip, ParamValue::Glue(g)) => self.abovedisplayskip = g,
            (ParamKind::BelowDisplaySkip, ParamValue::Glue(g)) => self.belowdisplayskip = g,
            (ParamKind::AboveDisplayShortSkip, ParamValue::Glue(g)) => {
                self.abovedisplayshortskip = g
            }
            (ParamKind::BelowDisplayShortSkip, ParamValue::Glue(g)) => {
                self.belowdisplayshortskip = g
            }
            (ParamKind::PreDisplayPenalty, ParamValue::Number(v)) => self.predisplaypenalty = v,
            (ParamKind::PostDisplayPenalty, ParamValue::Number(v)) => self.postdisplaypenalty = v,
            (ParamKind::LeftSkip, ParamValue::Glue(g)) => self.leftskip = g,
            (ParamKind::RightSkip, ParamValue::Glue(g)) => self.rightskip = g,
            (ParamKind::PrevDepth, ParamValue::Dimen(v)) => self.prevdepth = v,
            (ParamKind::InterLinePenalty, ParamValue::Number(v)) => self.interlinepenalty = v,
            (ParamKind::ClubPenalty, ParamValue::Number(v)) => self.clubpenalty = v,
            (ParamKind::WidowPenalty, ParamValue::Number(v)) => self.widowpenalty = v,
            (ParamKind::DisplayWidowPenalty, ParamValue::Number(v)) => self.displaywidowpenalty = v,
            (ParamKind::HangIndent, ParamValue::Glue(v)) => self.hangindent = v,
            (ParamKind::SpaceSkip, ParamValue::Glue(v)) => self.spaceskip = v,
            (ParamKind::TabSkip, ParamValue::Glue(v)) => self.tabskip = v,
            (ParamKind::LastSkip, ParamValue::Glue(v)) => self.lastskip = v,
            (ParamKind::Hfuzz, ParamValue::Dimen(v)) => self.hfuzz = v,
            (ParamKind::Vfuzz, ParamValue::Dimen(v)) => self.vfuzz = v,
            (ParamKind::BoxMaxDepth, ParamValue::Dimen(v)) => self.boxmaxdepth = v,
            (ParamKind::SplitMaxDepth, ParamValue::Dimen(v)) => self.splitmaxdepth = v,
            (ParamKind::SplitTopSkip, ParamValue::Glue(v)) => self.splittopskip = v,
            (ParamKind::EmergencyStretch, ParamValue::Dimen(v)) => self.emergencystretch = v,
            (ParamKind::DisplayWidth, ParamValue::Dimen(v)) => self.displaywidth = v,
            (ParamKind::DisplayIndent, ParamValue::Dimen(v)) => self.displayindent = v,
            (ParamKind::DelimiterShortfall, ParamValue::Dimen(v)) => self.delimitershortfall = v,
            (ParamKind::MathSurround, ParamValue::Dimen(v)) => self.mathsurround = v,
            (ParamKind::LastKern, ParamValue::Dimen(v)) => self.lastkern = v,
            (ParamKind::PageStretch, ParamValue::Glue(g)) => self.pagestretch = g,
            (ParamKind::PageFilStretch, ParamValue::Glue(g)) => self.pagefilstretch = g,
            (ParamKind::PageFillStretch, ParamValue::Glue(g)) => self.pagefillstretch = g,
            (ParamKind::EndlineChar, ParamValue::Number(v)) => self.endlinechar = v,
            (ParamKind::NewlineChar, ParamValue::Number(v)) => self.newlinechar = v,
            (ParamKind::DefaultHyphenChar, ParamValue::Number(v)) => self.defaulthyphenchar = v,
            (ParamKind::DefaultSkewChar, ParamValue::Number(v)) => self.defaultskewchar = v,
            (ParamKind::Mag, ParamValue::Number(v)) => self.mag = v,
            (ParamKind::NullDelimiterSpace, ParamValue::Dimen(v)) => self.nulldelimiterspace = v,
            (ParamKind::ScriptSpace, ParamValue::Dimen(v)) => self.scriptspace = v,
            (ParamKind::OverfullRule, ParamValue::Dimen(v)) => self.overfullrule = v,
            (ParamKind::VOffset, ParamValue::Dimen(v)) => self.voffset = v,
            (ParamKind::HOffset, ParamValue::Dimen(v)) => self.hoffset = v,
            (ParamKind::PdfLinkMargin, ParamValue::Dimen(v)) => self.pdflinkmargin = v,
            (ParamKind::MiscInt(idx), ParamValue::Number(v)) => self.misc[idx] = v,
            // 类型不匹配忽略（VM 侧保证参数种类与值类型匹配）
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initex_parameter_tables_keep_only_tex_web_engine_initializers() {
        let p = Params::default();
        // tex.web L4703: all glue parameters init to zero_glue（GT `\the` 探针
        // 10-15：baselineskip/parfillskip/abovedisplayskip 全 0.0pt）。
        assert_eq!(p.baselineskip, Glue::ZERO);
        assert_eq!(p.topskip, Glue::ZERO);
        assert_eq!(p.parfillskip, Glue::ZERO);
        assert_eq!(p.parskip, Glue::ZERO);
        assert_eq!(p.abovedisplayskip, Glue::ZERO);
        assert_eq!(p.splittopskip, Glue::ZERO);
        assert_eq!(p.hsize, 0);
        assert_eq!(p.vsize, 0);
        assert_eq!(p.maxdepth, 0);
        assert_eq!(p.boxmaxdepth, 0);
        assert_eq!(p.nulldelimiterspace, 0);
        assert_eq!(p.overfullrule, 0);
        assert_eq!(
            p.prevdepth,
            -1_000 * SP_PER_PT,
            "tex.web ignore_depth 必须逐 sp 一致"
        );

        // tex.web L5234-5236 整数表全零，仅这六个引擎初值非零
        // （GT iniTeX 探针 TOL=10000 实证）。
        assert_eq!(p.tolerance, 10_000);
        assert_eq!(p.mag, 1000);
        assert_eq!(p.misc[34], i64::from(b'\\'));
        assert_eq!(p.endlinechar, 13);
        assert_eq!(p.misc[43], 25);
        assert_eq!(p.misc[44], 1);
        // plain 兼容默认（保护性分歧，INITEX 应为 0，plain 层同值冗余供给）。
        assert_eq!(p.misc[10], 2);
        assert_eq!(p.misc[12], 1000);
        assert_eq!(p.misc[38], 10);
    }

    #[test]
    fn changed_keys_exhaustive_named_and_misc() {
        let a = Params::default();
        assert!(a.changed_keys(&a).is_empty());
        assert!(a.equal_except_attributed(&a));

        let mut b = a;
        b.misc[34] = 33; // escapechar：白名单内
        assert_eq!(b.changed_keys(&a), BTreeSet::from([ParamKey::Misc(34)]));
        assert!(b.equal_except_attributed(&a));

        let mut c = a;
        c.misc[64] = 456; // pdfrandomseed：白名单内
        assert_eq!(c.changed_keys(&a), BTreeSet::from([ParamKey::Misc(64)]));
        assert!(c.equal_except_attributed(&a));

        let mut d = a;
        d.parindent = 20; // 白名单外具名字段
        assert_eq!(
            d.changed_keys(&a),
            BTreeSet::from([ParamKey::Named(ParamKind::ParIndent)])
        );
        assert!(!d.equal_except_attributed(&a));
    }
}
