//! 排版节点模型（M3-1）。
//!
//! 语义对齐 TeX the Program 的节点体系，用 Rust enum 表达：
//!
//! | TeX 节点        | 本模块                  |
//! |-----------------|-------------------------|
//! | `char_node`     | [`Node::Char`]          |
//! | `hlist/vlist`   | [`Node::Box`]           |
//! | `rule_node`     | [`Node::Rule`]          |
//! | `glue_node`     | [`Node::Glue`]          |
//! | `kern_node`     | [`Node::Kern`]          |
//! | `penalty_node`  | [`Node::Penalty`]       |
//! | `leader_node`   | [`Node::Leaders`]       |
//!
//! 所有维度（width/height/depth）与胶水量统一以 scaled point（sp）为单位，
//! `1pt = 65536sp`（见 [`ntex_core::register::SP_PER_PT`]），与展开引擎的
//! 寄存器模型一致。
//!
//! # 盒子维度（TeXbook p.81 / tex.web hpackage / vpackage）
//!
//! **hbox**：`width` = 子节点 width 之和；`height` = 有纵向维度的子节点
//! （char/box/rule/leaders）height 最大值；`depth` = 同集合 depth 最大值。
//!
//! **vbox**：`width` = 竖直列表里 box/rule/leaders 的横向占用最大值
//! （见 [`vlist_width`]：子盒 `width + shift`、规则 `width`、leaders 取被重复
//! 盒宽）；`height + depth` 总和 = 有纵向维度的子节点各自 `height + depth`
//! 之和（glue/kern 只推进自然高）；`height` = 第一个有纵向维度的子节点的
//! height（无则 0）；`depth` = 总和 − height。
//!
//! 胶水/字距/惩罚不参与 height/depth：水平列表里它们有 width，垂直列表里无维度。

use ntex_core::register::Glue;

/// 字体标识：由字体表（M3-4 TFM 解析）分配；`FontId(0)` 为默认字体。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontId(pub u32);

/// 盒子种类（`\hbox` / `\vbox`；`\vtop` 通过 [`BoxNode`] 的 `shift` 表达）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxKind {
    HBox,
    VBox,
}

/// 盒子的宽/高/深（单位 sp）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BoxDimensions {
    pub width: i64,
    pub height: i64,
    pub depth: i64,
}

impl BoxDimensions {
    /// 全零维度。
    pub const ZERO: Self = Self {
        width: 0,
        height: 0,
        depth: 0,
    };

    /// height + depth：垂直方向总占据。
    pub fn total(self) -> i64 {
        self.height + self.depth
    }
}

/// 引导符（`\leaders`/`\cleaders`/`\xleaders`）种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeadersKind {
    /// `\leaders`：被重复的 box 与间隙等宽。
    Leaders,
    /// `\cleaders`：box 居中。
    Cleaders,
    /// `\xleaders`：box 与间隙交替至两端。
    Xleaders,
}

/// 胶水无穷阶（tex.web `glue_ord`）：0=普通，1=fil，2=fill，3=filll。
pub type GlueOrder = u8;

/// `fil` 阶常量。
pub const GLUE_ORDER_FIL: GlueOrder = 1;

/// `fill` 阶常量（`\hfill`/`\vfill` 等）。
pub const GLUE_ORDER_FILL: GlueOrder = 2;

/// 盒子节点：维度在构建时固化并存储（与 TeX 的 box 节点一致），
/// `\raise`/`\lower`/`\vtop` 等通过 `shift` 表达参考点位移。
#[derive(Debug, Clone, PartialEq)]
pub struct BoxNode {
    pub kind: BoxKind,
    pub width: i64,
    pub height: i64,
    pub depth: i64,
    /// 参考点位移（sp），默认 0。
    pub shift: i64,
    /// 子节点写时复制；克隆盒子共享内容，写入须经 `Rc::make_mut`。
    pub children: std::rc::Rc<Vec<Node>>,
}

impl BoxNode {
    /// 构建 hbox，维度按 [`hbox_dimensions`] 计算。
    pub fn new_hbox(children: Vec<Node>) -> Self {
        let d = hbox_dimensions(&children);
        Self {
            kind: BoxKind::HBox,
            width: d.width,
            height: d.height,
            depth: d.depth,
            shift: 0,
            children: std::rc::Rc::new(children),
        }
    }

    /// 构建 vbox，维度按 [`vbox_dimensions`] 计算。
    pub fn new_vbox(children: Vec<Node>) -> Self {
        let d = vbox_dimensions(&children);
        Self {
            kind: BoxKind::VBox,
            width: d.width,
            height: d.height,
            depth: d.depth,
            shift: 0,
            children: std::rc::Rc::new(children),
        }
    }

    /// 已固化的维度。
    pub fn dimensions(&self) -> BoxDimensions {
        BoxDimensions {
            width: self.width,
            height: self.height,
            depth: self.depth,
        }
    }

    /// 零尺寸且无子节点的空盒。
    ///
    /// 页构建器用它区分 LaTeX `\clearpage` 在空页上留下的 `\vbox{}` 与真正
    /// 建立 `page_contents` 的盒子；`\hbox to \hsize{}` 这类有宽度的 eject
    /// 材料不属于此类。
    pub fn is_zero_empty(&self) -> bool {
        self.children.is_empty() && self.width == 0 && self.height == 0 && self.depth == 0
    }
}

/// 排版节点（TeX 节点体系的 Rust 表达）。
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// 字符：维度来自字体表（TFM，M3-4 实现）；在此由调用方填充。
    Char {
        font: FontId,
        charcode: u32,
        width: i64,
        height: i64,
        depth: i64,
    },
    /// 连字节点（tex.web ligature_node；lastnodetype=7）：`x y =: z` 程序匹配后
    /// 左字符替换为结果字符、右字符被消费。`components` = 组成字符序列
    /// （showbox 显示 `.\trip r (ligature u|)`——组成用 `|` 连接）。
    /// 连续连字（ffi）时尾 Ligature 继续参与匹配，components 累积。
    Ligature {
        font: FontId,
        charcode: u32,
        width: i64,
        height: i64,
        depth: i64,
        components: Vec<u8>,
    },
    /// 盒子（hlist / vlist）。
    Box(BoxNode),
    /// 规则（`\hrule` / `\vrule`）。
    Rule {
        width: i64,
        height: i64,
        depth: i64,
    },
    /// 胶水：可拉伸 / 可收缩。
    Glue {
        /// 来源名（\thinmuskip/\medmuskip/\thickmuskip 等；showbox 显示
        /// `\glue(\thinmuskip)`——tex.web glue_spec 的来源标记）。
        name: Option<&'static str>,
        width: i64,
        stretch: i64,
        shrink: i64,
        /// 拉伸无穷阶（0=普通，1=fil，2=fill，3=filll）。
        stretch_order: GlueOrder,
        /// 收缩无穷阶。
        shrink_order: GlueOrder,
    },
    /// 字距（不可拉伸）。
    Kern {
        width: i64,
    },
    /// 断行惩罚；`penalty < 0` 表示可选断行点，`penalty >= 10000` 禁止断行。
    Penalty {
        penalty: i64,
    },
    /// 引导符：行为类似胶水（width/stretch/shrink），内部重复 box 提供 height/depth。
    Leaders {
        kind: LeadersKind,
        /// 被重复的 box（或 rule——`\leaders\hrule\hskip10pt`，TeX 允许 rule 作引导内容）。
        inner: Box<Node>,
        /// 胶水规格。tex.web 的引导符节点就是 glue_node（subtype=leader 旗标 +
        /// leader_ptr），故拉伸/收缩连同**无穷阶**一并携带——`\@dottedtocline`
        /// 行的 `\hfill`（1fill）须压过 `\parfillskip=-\rightskip` 的 -1fil，
        /// 阶丢失会让 hpack 按 fil 阶结算、点线不铺。
        width: i64,
        stretch: i64,
        shrink: i64,
        stretch_order: GlueOrder,
        shrink_order: GlueOrder,
    },
    /// 断字节点（M4-6）：三段式 pre/post/replace。
    ///
    /// - 折行断在该点：当前行行尾取 `pre`（含连字符）、下一行行首取 `post`；
    /// - 未断：取 `replace`（本实现中字母留在主列表，pre 仅含连字符、post/replace 为空，
    ///   故未断时自身宽度为 0，连字符只在断点处计入行宽）。
    Discretionary {
        pre: Vec<Node>,
        post: Vec<Node>,
        replace: Vec<Node>,
    },
    /// TeXXeT 方向节点（e-TeX `\beginL`/`\endL`/`\beginR`/`\endR`；宽度 0）。
    Direction {
        kind: ntex_core::sink::DirectionKind,
    },
    /// mark 节点（`\mark`/`\marks<n>`；无维度）：class 为 `\marks` 的寄存器号，
    /// `\mark` 为 None。
    Mark {
        class: Option<i64>,
        text: String,
        tokens: Vec<ntex_core::Token>,
    },
    /// insert 节点（`\insert<num>{...}`；无维度）：class 为插入寄存器号。
    ///
    /// tex.web `begin_insert_or_adjust`：类号扫入后 `new_save_level(insert_group)`、
    /// `push_nest; mode:=-vmode`——组体在**内部垂直模式**由主循环照常排版，
    /// `}` 处（insert_group）`end_graf; vpack(natural)` 后挂上 `ins_node`，
    /// `\splittopskip`/`\splitmaxdepth`/`\floatingpenalty` 同站读入。
    /// NTex 同构：组体经 [`crate::typeset::GroupKind::Insert`] 组在主循环执行，
    /// 此处 `body` 即排版后的 vlist（脚注文本由此真正可回流到页底）。
    Ins {
        class: usize,
        /// 组体排版后的垂直列表（tex.web `ins_ptr`；`\ifvoid`/`\unvbox` 的回流内容）
        body: BoxNode,
        /// `\splittopskip`（tex.web `split_top_ptr`）
        split_top_skip: Glue,
        /// `\splitmaxdepth`（tex.web `depth`）
        split_max_depth: i64,
        /// `\floatingpenalty`（tex.web `float_cost`）
        float_cost: i64,
    },
    /// adjust 节点（`\vadjust{<vertical material>}`；无维度）。
    Adjust {
        /// 组体排版后的垂直列表；段落折行时剥出并接到对应行盒之后。
        body: BoxNode,
    },
    /// whatsit 节点（`\write<n>{...}` 与 `\special{...}`；无维度）。
    /// tex.web 里两者同型（write_node/special_node 都归 whatsit），但 shipout
    /// 出口不同：`\write` 写流（不进 DVI），`\special` 经 DVI xxx 落后端——
    /// `special: true` 标后者（DVI 写出器据此发 xxx，见 ntex-dvi hlist/vlist）。
    Whatsit {
        text: String,
        /// `\special` 通道（shipout → DVI xxx）；false = 延迟 `\write`。
        special: bool,
    },
    /// 行内数学边界标记（tex.web math_node）：`$` 进入/退出时插入；
    /// 无维度。`surrounded` = 当时的 `\\mathsurround`（showbox 显示
    /// `\\mathon, surrounded 12.3`）。
    MathOn {
        surrounded: i64,
    },
    MathOff {
        surrounded: i64,
    },
}

impl Node {
    /// 该节点的 width/height/depth。
    pub fn dimensions(&self) -> BoxDimensions {
        match self {
            Node::Char {
                width,
                height,
                depth,
                ..
            } => BoxDimensions {
                width: *width,
                height: *height,
                depth: *depth,
            },
            Node::Ligature {
                width,
                height,
                depth,
                ..
            } => BoxDimensions {
                width: *width,
                height: *height,
                depth: *depth,
            },
            Node::Box(b) => b.dimensions(),
            Node::Rule {
                width,
                height,
                depth,
            } => BoxDimensions {
                width: *width,
                height: *height,
                depth: *depth,
            },
            Node::Glue { width, .. } => BoxDimensions {
                width: *width,
                height: 0,
                depth: 0,
            },
            Node::Kern { width } => BoxDimensions {
                width: *width,
                height: 0,
                depth: 0,
            },
            Node::Penalty { .. } => BoxDimensions::ZERO,
            Node::Leaders { width, inner, .. } => {
                let dims = inner.dimensions();
                BoxDimensions {
                    width: *width,
                    height: dims.height,
                    depth: dims.depth,
                }
            }
            // 断字节点：未断时宽度 = replace（本实现为空 → 0）；连字符只在断点计入行宽。
            Node::Discretionary { replace, .. } => {
                if replace.is_empty() {
                    BoxDimensions::ZERO
                } else {
                    hbox_dimensions(replace)
                }
            }
            // 方向节点：宽度 0（TeX：begin_L/end_L 无维度）。
            Node::Direction { .. } => BoxDimensions::ZERO,
            // mark 节点：无维度。
            Node::Mark { .. } => BoxDimensions::ZERO,
            // insert/adjust/whatsit 节点：无维度。
            Node::Ins { .. }
            | Node::Adjust { .. }
            | Node::Whatsit { .. }
            | Node::MathOn { .. }
            | Node::MathOff { .. } => BoxDimensions::ZERO,
        }
    }

    /// e-TeX `\lastnodetype` 节点类型码（char=0 ... penalty=13）。
    ///
    /// 对齐 e-TeX 的 node type 编号：char 0、hlist 1、vlist 2、rule 3、ins 4、
    /// mark 5、adjust 6、disc 8、whatsit 9、math 10、glue 11、kern 12、
    /// penalty 13。方向节点在 e-TeX 中是 math_node 子类型（10）。
    pub fn node_type_code(&self) -> i64 {
        match self {
            Node::Char { .. } => 0,
            // tex.web：ligature_node 类型码 7
            Node::Ligature { .. } => 7,
            Node::Box(b) => match b.kind {
                BoxKind::HBox => 1,
                BoxKind::VBox => 2,
            },
            Node::Rule { .. } => 3,
            Node::Ins { .. } => 4,
            Node::Mark { .. } => 5,
            Node::Adjust { .. } => 6,
            Node::Discretionary { .. } => 8,
            Node::Whatsit { .. } => 9,
            // tex.web：math_node（\mathon/\mathoff）类型码 10；15 是伪节点
            // math_mode_node（空数学列表的 lastnodetype 值），不是真实节点类型
            Node::MathOn { .. } | Node::MathOff { .. } => 10,
            Node::Direction { .. } => 10,
            Node::Glue { .. } | Node::Leaders { .. } => 11,
            Node::Kern { .. } => 12,
            Node::Penalty { .. } => 13,
        }
    }

    /// 是否具有纵向维度（参与盒子 height/depth 计算）。
    pub fn has_vertical_extent(&self) -> bool {
        matches!(
            self,
            Node::Char { .. }
                | Node::Ligature { .. }
                | Node::Box(_)
                | Node::Rule { .. }
                | Node::Leaders { .. }
        )
    }

    /// 是否可丢弃节点（折行时 glue/kern/penalty 在断行点可被丢弃）。
    pub fn is_discardable(&self) -> bool {
        matches!(
            self,
            Node::Glue { .. } | Node::Kern { .. } | Node::Penalty { .. }
        )
    }
}

/// hbox 维度计算（TeXbook p.81 / tex.web `hpackage`）：
/// `width` = Σ 子节点 width；`height`/`depth` = 有纵向维度的子节点各自的最大值。
pub fn hbox_dimensions(children: &[Node]) -> BoxDimensions {
    let mut dims = BoxDimensions::ZERO;
    for c in children {
        let d = c.dimensions();
        dims.width += d.width;
        match c {
            // tex.web `@<Incorporate box dimensions...@>`（L12976）：盒的
            // shift 计入垂直占比——`h:=height-s`、`d:=depth+s`（s 仅盒有，
            // 规则/字符恒 0）；初值 0、严格大于才更新，负占比不回压下界。
            Node::Box(b) => {
                dims.height = dims.height.max(b.height - b.shift);
                dims.depth = dims.depth.max(b.depth + b.shift);
            }
            _ if c.has_vertical_extent() => {
                dims.height = dims.height.max(d.height);
                dims.depth = dims.depth.max(d.depth);
            }
            _ => {}
        }
    }
    dims
}

/// 竖直列表宽度（tex.web `vpackage` L13201-13206
/// `<Incorporate box dimensions...>`）：**只有 box/rule/leaders** 贡献宽度，
/// 竖直 glue/kern 只推进自然高（L13209/L13196），其 `width` 不是横向占用。
///
/// - box：`width + shift_amount`（shift 是 vlist 里的横向偏移）；
/// - rule：`width`（`type(p)>=rule_node` 时 `s:=0`，规则无 shift）；
/// - leaders：被重复的 `leader_ptr` 盒宽 `width(g)`（tex.web L13216-13218
///   glue 归并块内），不是承载它的胶水宽度；
/// - 其余节点（glue/kern/penalty/ins/mark/…）：0。
///
/// 这是 `vpack` / `\vsplit` / 插入体 / 页盒装配的**单一宽度口径**。
pub fn vlist_width(children: &[Node]) -> i64 {
    let mut width = 0;
    for c in children {
        let w = match c {
            Node::Box(b) => b.width + b.shift,
            Node::Rule { width, .. } => *width,
            Node::Leaders { inner, .. } => inner.dimensions().width,
            _ => 0,
        };
        width = width.max(w);
    }
    width
}

/// vbox 维度计算（tex.web `vpackage` L13175-13211 的自然维度归并）：
/// `width` 走 [`vlist_width`]（box/rule/leaders 的横向占用）；纵向用 (x, d)
/// 二元组推进——
///
/// - 盒/规则：`x += d + height; d = depth`（把上一件的挂起深度结转进自然高）；
/// - **glue/kern**：`x += d + width; d = 0`（tex.web L13196/L13209——胶水宽度
///   计入自然高）。vbox 里的 `\vskip` 与断行插入的行间 `\baselineskip` glue
///   都必须占高，否则多行段落折进 `\vtop` 时行间 glue 归零、行盒相互贴死
///   （resume-plain.tex 换行条目行距消失的根因）；
/// - leaders 兼具 glue 推进（按 width）与宽度归并；其余节点不推进。
///
/// `height` = x（自然高，不含末件挂起深度）；`depth` = d（最后一件的深度）。
/// 空列表 → 零维度。
pub fn vbox_dimensions(children: &[Node]) -> BoxDimensions {
    let mut x = 0; // 已结转的自然高（tex.web 的 x）
    let mut d = 0; // 挂起深度（tex.web 的 d：最后一件的 depth，下一件到来时结转）
    for c in children {
        let dims = c.dimensions();
        match c {
            Node::Box(b) => {
                x += d + b.height;
                d = b.depth;
            }
            Node::Rule { height, depth, .. } => {
                x += d + height;
                d = *depth;
            }
            // 纵向字符/连字（实际 vlist 不出现，测试与既有行为保留）：与盒同规
            Node::Char { .. } | Node::Ligature { .. } => {
                x += d + dims.height;
                d = dims.depth;
            }
            Node::Glue { width: gw, .. } => {
                x += d + gw;
                d = 0;
            }
            Node::Kern { width: kw } => {
                x += d + kw;
                d = 0;
            }
            Node::Leaders { width: lw, .. } => {
                x += d + lw;
                d = 0;
            }
            _ => {}
        }
    }
    BoxDimensions {
        width: vlist_width(children),
        height: x,
        depth: d,
    }
}

/// `vpack`（tex.web §661 "vpackage"）：把垂直列表打包为总高（height+depth）**恰好**
/// `height` 的 vbox；`max_depth` 为深度上限（tex.web vpackage 第四参——\vbox 的
/// boxmaxdepth；自然深度超限 → 深度钳到限制）。
///
/// 占位度量阶段简化：差额直接调整维度（高度优先，超 `maxdepth` 语义部分建模——
/// 只钳 depth 不动 height；exactly 目标下差额由高度吸收（TRIP L316
/// `\vbox to10pt{\boxmaxdepth=-1pt\mark{vii}}` → (10.0+-1.0) 对齐参考））。
/// 无差额时与 [`BoxNode::new_vbox`] 等价。
pub fn vpack(children: Vec<Node>, height: i64, max_depth: i64) -> BoxNode {
    // tex.web vpackage：`list_ptr(r):=p`——整表保留，**不剥前导 discardable**。
    // 真 pdflatex `\@outputpage` 的 ship 盒首子 `.\glue 16.0`（\topmargin）为证。
    // （旧版曾在此剥前导 glue，与 package_box 侧的 vbox_dimensions 全表度量
    // 相矛盾：glue 计入目标高、却被剥出 children——高度被"幻影"烘焙、glue 节点
    // 丢失，页盒 y 定位短 16pt。）
    let natural = vbox_dimensions(&children);
    let diff = height - (natural.height + natural.depth);
    let adjusted = vpack_adjust_glue(&children, diff);
    let adjusted_dims = vbox_dimensions(&adjusted);
    let mut b = BoxNode::new_vbox(adjusted);
    let residual = height - (adjusted_dims.height + adjusted_dims.depth);
    if residual >= 0 {
        b.height += residual;
    } else {
        let dh = b.height.min(-residual);
        b.height -= dh;
        let dd = (-residual - dh).min(b.depth);
        b.depth -= dd;
    }
    // tex.web vpackage L13176-13179：`if d>l then x:=x+d-l; depth(r):=l`——
    // 深度超出量计入高度差额 x（glue set / height 调整吸收），**不消失**。
    // 本函数 glue/height 调整已完成，故钳 depth 时把超出量还回高度
    // （盒总高 h+d 守恒，与 exactly 目标下 tex.web 语义等价）。
    // 旧简化「只钳不补」在 \\boxmaxdepth=0（INITEX 初表，刀AE 实测）下
    // 曾把体 depth 静默吞掉——vcenter 中心分割 delta 丢 4pt 实锤。
    if b.depth > max_depth {
        let excess = b.depth - max_depth;
        b.depth = max_depth;
        b.height += excess;
    }
    b
}

fn vpack_adjust_glue(children: &[Node], diff: i64) -> Vec<Node> {
    let mut total_stretch = [0i64; 4];
    let mut total_shrink = [0i64; 4];
    for c in children {
        if let Node::Glue {
            stretch,
            shrink,
            stretch_order,
            shrink_order,
            ..
        } = c
        {
            total_stretch[*stretch_order as usize] += stretch;
            total_shrink[*shrink_order as usize] += shrink;
        }
    }
    #[derive(Clone, Copy)]
    enum Sign {
        Normal,
        Stretch,
        Shrink,
    }
    let (sign, order, gs) = if diff == 0 {
        (Sign::Normal, 0, 0.0)
    } else if diff > 0 {
        match (0..4).rev().find(|&o| total_stretch[o] != 0) {
            Some(o) => (Sign::Stretch, o, diff as f64 / total_stretch[o] as f64),
            None => (Sign::Normal, 0, 0.0),
        }
    } else {
        match (0..4).rev().find(|&o| total_shrink[o] != 0) {
            Some(o) => {
                let gs = (-diff) as f64 / total_shrink[o] as f64;
                let gs = if o == 0 && total_shrink[o] < -diff {
                    1.0
                } else {
                    gs
                };
                (Sign::Shrink, o, gs)
            }
            None => (Sign::Normal, 0, 0.0),
        }
    };
    let mut out = Vec::with_capacity(children.len());
    let mut cum = 0f64;
    let mut prev_g = 0f64;
    for c in children {
        match c {
            Node::Glue {
                name,
                width,
                stretch,
                shrink,
                stretch_order,
                shrink_order,
            } => {
                let mut width = *width;
                match sign {
                    Sign::Stretch if *stretch_order as usize == order => {
                        cum += *stretch as f64;
                        let g = (gs * cum).round();
                        width += g as i64 - prev_g as i64;
                        prev_g = g;
                    }
                    Sign::Shrink if *shrink_order as usize == order => {
                        cum -= *shrink as f64;
                        let g = (gs * cum).round();
                        width += g as i64 - prev_g as i64;
                        prev_g = g;
                    }
                    _ => {}
                }
                out.push(Node::Glue {
                    name: *name,
                    width,
                    stretch: *stretch,
                    shrink: *shrink,
                    stretch_order: *stretch_order,
                    shrink_order: *shrink_order,
                });
            }
            other => out.push(other.clone()),
        }
    }
    out
}

/// `vsplit`（tex.web §1168）：把 vbox 从顶部切出高为 `height` 的部分。
/// 返回 (顶部结果, 底部余量)。纵向距离累计：盒子/规则按 h+d、胶水/字距按 width。
pub fn split_vbox(b: BoxNode, height: i64, splittopskip: Glue) -> (BoxNode, BoxNode) {
    // `split_vbox` has no parameter snapshot of `\splitmaxdepth`; the engine's
    // existing box path has historically used zero here (the iniTeX default),
    // which also prevents an overfull late breakpoint from masking an earlier
    // legal one.
    let split = vert_break(&b, height, 0);
    // `vert_break` returns q, the breakpoint itself.  q is not linked into the
    // extracted list (tex.web `prune_page_top` owns it), so a breakpoint
    // penalty/glue/kern cannot leak into the split box.
    let top = b.children[..split.cut].to_vec();
    // tex.web vsplit 的顶盒 = marks 采集循环截断到 q 的 `p` 链（L19084-19101，
    // `link(p)=q → link(p):=null`）：紧邻断点前的 glue/kern/penalty **保留在
    // 顶盒**（GT 铁证 vk2 探针：`\vbox{A\kern3pt\penalty-10000 B}` 切 5pt，
    // 真 TeX 顶盒 showbox 含 `.\kern 3.0`）。`prune_page_top` 只作用于余量
    // 侧 q 起（L19062），不得提前到顶盒。
    let mut rest = b.children[split.cut..].to_vec();
    prune_vsplit_top(&mut rest, splittopskip);
    // tex.web L19060-19064：q=null ⇒ `box(n):=null`（余量整个置空），切出的顶盒
    // 仍是 vpackage(p,h,exactly)。没有「按尺寸累计硬切」的兜底——列表末尾的
    // eject 候选永远参与竞争（见 vert_break 尾注），q=null 即「全部进顶盒、
    // 余量置空」（GT 铁证 mk1/mk3 探针）。
    (vpack(top, height, i64::MAX), BoxNode::new_vbox(rest))
}

/// Result of the shared `vert_break` search (tex.web §868).
///
/// `cut` is the index of q, the first node of the remainder; `None` penalty
/// denotes q=null / the artificial eject breakpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VertBreak {
    pub penalty: Option<i64>,
    pub taken: i64,
    pub cut: usize,
}

const INF_PENALTY: i64 = 10_000;
const EJECT_PENALTY: i64 = -INF_PENALTY;
const INF_BAD: i64 = 10_000;
const AWFUL_BAD: i64 = (1 << 30) - 1;
const DEPLORABLE: i64 = 100_000;

/// Find TeX's least-cost vertical breakpoint.  This is shared by insertion
/// splitting and `\vsplit`, whose difference is only what the caller does
/// with q afterwards.
pub(crate) fn vert_break(body: &BoxNode, h: i64, d: i64) -> VertBreak {
    let mut cur_height = 0i64;
    let mut prev_dp = 0i64;
    // tex.web `active_height[2..6]`: vertical breaking measures natural
    // height, stretch by order, and normal shrink separately.  In particular,
    // a preceding `\vfil` makes an underfull candidate have badness zero; it
    // does not change the natural `best_height_plus_depth` we return.
    let mut stretch = [0i64; 4];
    let mut shrink = 0i64;
    let mut least_cost = AWFUL_BAD;
    let mut best_place = None;
    let mut best_penalty = None;
    let mut best_hpd = 0i64;
    let n = body.children.len();
    macro_rules! champion {
        ($pen:expr, $hpd:expr, $place:expr) => {{
            let pen: i64 = $pen;
            let b_raw = if cur_height < h {
                if stretch[1] != 0 || stretch[2] != 0 || stretch[3] != 0 {
                    0
                } else {
                    crate::linebreak::badness(h - cur_height, stretch[0]) as i64
                }
            } else if cur_height - h > shrink {
                AWFUL_BAD
            } else {
                crate::linebreak::badness(cur_height - h, shrink) as i64
            };
            let b = if b_raw < AWFUL_BAD {
                if pen <= EJECT_PENALTY {
                    pen
                } else if b_raw < INF_BAD {
                    b_raw + pen
                } else {
                    DEPLORABLE
                }
            } else {
                b_raw
            };
            if b <= least_cost {
                least_cost = b;
                best_place = Some($place);
                best_penalty = Some(pen);
                best_hpd = $hpd;
            }
            b == AWFUL_BAD || pen <= EJECT_PENALTY
        }};
    }
    for (i, node) in body.children.iter().enumerate() {
        let (pi, update_glue) = match node {
            Node::Box(b) => {
                cur_height += prev_dp + b.height;
                prev_dp = b.depth;
                (None, None)
            }
            Node::Rule { height, depth, .. } => {
                cur_height += prev_dp + height;
                prev_dp = *depth;
                (None, None)
            }
            Node::Glue {
                width,
                stretch: node_stretch,
                shrink: node_shrink,
                stretch_order,
                ..
            } => {
                let precedes_break = i != 0
                    && matches!(
                        body.children[i - 1],
                        Node::Box(_)
                            | Node::Rule { .. }
                            | Node::Ins { .. }
                            | Node::Mark { .. }
                            | Node::Adjust { .. }
                            | Node::Discretionary { .. }
                            | Node::Whatsit { .. }
                    );
                if precedes_break {
                    // tex.web reaches `update_heights` after testing a glue
                    // breakpoint.  Keep the update payload so the next
                    // candidate sees this glue's natural/stretch/shrink.
                    (
                        Some(0),
                        Some((*width, *node_stretch, *node_shrink, *stretch_order)),
                    )
                } else {
                    cur_height += prev_dp + width;
                    prev_dp = 0;
                    stretch[*stretch_order as usize] += *node_stretch;
                    shrink += *node_shrink;
                    (None, None)
                }
            }
            Node::Kern { width } => {
                if i + 1 == n {
                    (Some(i64::MIN), None)
                } else if matches!(body.children[i + 1], Node::Glue { .. }) {
                    (Some(0), Some((*width, 0, 0, 0)))
                } else {
                    cur_height += prev_dp + width;
                    prev_dp = 0;
                    (None, None)
                }
            }
            Node::Penalty { penalty } => (Some(*penalty), None),
            Node::Mark { .. } | Node::Ins { .. } => (None, None),
            _ => (None, None),
        };
        let is_end = pi == Some(i64::MIN);
        if let Some(pen) = pi.filter(|_| !is_end) {
            if pen < INF_PENALTY && champion!(pen, cur_height + prev_dp, i) {
                return VertBreak {
                    penalty: best_penalty,
                    taken: best_hpd,
                    cut: best_place.unwrap_or(n),
                };
            }
        }
        if let Some((width, node_stretch, node_shrink, stretch_order)) = update_glue {
            cur_height += prev_dp + width;
            prev_dp = 0;
            stretch[stretch_order as usize] += node_stretch;
            shrink += node_shrink;
        }
        if prev_dp > d {
            cur_height += prev_dp - d;
            prev_dp = d;
        }
    }
    let b_raw = if cur_height < h {
        if stretch[1] != 0 || stretch[2] != 0 || stretch[3] != 0 {
            0
        } else {
            crate::linebreak::badness(h - cur_height, stretch[0]) as i64
        }
    } else if cur_height - h > shrink {
        AWFUL_BAD
    } else {
        crate::linebreak::badness(cur_height - h, shrink) as i64
    };
    let b = if b_raw < AWFUL_BAD {
        EJECT_PENALTY
    } else {
        b_raw
    };
    // tex.web `vert_break` 总是以 p=null（列表末尾）收尾：pi:=eject_penalty
    // （tex.web L18977 + L18945），它与既有候选同规则竞争冠军（b<=least_cost），
    // 赢则 best_place=null 返回——调用方据此判 q=null（`\vsplit` 余量置空 /
    // 页构建器记 eject_penalty）。不存在「末尾候选可选」参数；该候选必须永远
    // 参与（GT 铁证：`\vsplit\tb to \maxdimen` 中部 penalty100 列表，真 TeX
    // 余量为空——末尾 eject 胜出）。
    if b <= least_cost {
        VertBreak {
            penalty: None,
            taken: cur_height + prev_dp,
            cut: n,
        }
    } else if let Some(cut) = best_place {
        VertBreak {
            penalty: best_penalty,
            taken: best_hpd,
            cut,
        }
    } else {
        VertBreak {
            penalty: None,
            taken: 0,
            cut: n,
        }
    }
}

/// `prune_page_top(q)` for `\vsplit`: discard glue/kern/penalty until the
/// first box/rule, passing through marks and other dimensionless nodes.
pub(crate) fn prune_vsplit_top(nodes: &mut Vec<Node>, splittopskip: Glue) {
    let mut i = 0;
    while i < nodes.len() {
        match &nodes[i] {
            Node::Glue { .. } | Node::Kern { .. } | Node::Penalty { .. } => {
                nodes.remove(i);
            }
            Node::Box(_) | Node::Rule { .. } => {
                let width = (splittopskip.width - nodes[i].dimensions().height).max(0);
                nodes.insert(
                    i,
                    Node::Glue {
                        name: Some("splittopskip"),
                        width,
                        stretch: splittopskip.stretch,
                        shrink: splittopskip.shrink,
                        stretch_order: splittopskip.stretch_order,
                        shrink_order: splittopskip.shrink_order,
                    },
                );
                break;
            }
            _ => i += 1,
        }
    }
}

/// `hpack`（tex.web §656 "hpackage"）：把水平列表打包成**恰好** `width` 宽的 hbox。
///
/// 行盒语义（`\hbox to \hsize`）：宽度锁定为目标值，胶水按 glue_set 拉伸/收缩，
/// 调整量按累积舍入（tex.web `hlist_out` 的 `cur_g`）烘焙进胶水宽度。
/// height/depth 保持自然值（hbox_dimensions）。
pub fn hpack(children: &[Node], width: i64) -> BoxNode {
    let natural = hbox_dimensions(children);
    let mut total_stretch = [0i64; 4];
    let mut total_shrink = [0i64; 4];
    // 计入**全部** glue：`name` 只是 showbox 转录标签（`\glue(\leftskip)`），
    // 不参与 glue set 语义。此前按 `name: None` 过滤，行首/行尾 `\leftskip`、
    // `\rightskip`（带名）被排除在拉伸之外——`\centering` 的
    // `\leftskip=\@flushglue`（0pt plus 1fil）永不拉伸，居中/flushleft 全失效。
    // 引导符节点在 tex.web 里就是 glue_node（subtype=leader 旗标 + leader_ptr），
    // 拉伸/收缩与普通胶水同权：`\@dottedtocline` 行的全部可伸量都在
    // `\leaders\hbox{…}\hfill` 上，漏计则页码推不到右边距。
    for c in children {
        match c {
            Node::Glue {
                stretch,
                shrink,
                stretch_order,
                shrink_order,
                ..
            }
            | Node::Leaders {
                stretch,
                shrink,
                stretch_order,
                shrink_order,
                ..
            } => {
                total_stretch[*stretch_order as usize] += stretch;
                total_shrink[*shrink_order as usize] += shrink;
            }
            _ => {}
        }
    }
    let excess = width - natural.width;
    #[derive(Clone, Copy)]
    enum Sign {
        Normal,
        Stretch,
        Shrink,
    }
    let (sign, order, gs) = if excess == 0 {
        (Sign::Normal, 0, 0.0)
    } else if excess > 0 {
        match (0..4).rev().find(|&o| total_stretch[o] != 0) {
            Some(o) => (Sign::Stretch, o, excess as f64 / total_stretch[o] as f64),
            None => (Sign::Normal, 0, 0.0),
        }
    } else {
        match (0..4).rev().find(|&o| total_shrink[o] != 0) {
            Some(o) => {
                let gs = (-excess) as f64 / total_shrink[o] as f64;
                let gs = if o == 0 && total_shrink[o] < -excess {
                    1.0
                } else {
                    gs
                };
                (Sign::Shrink, o, gs)
            }
            None => (Sign::Normal, 0, 0.0),
        }
    };
    let mut out: Vec<Node> = Vec::with_capacity(children.len());
    let mut cum = 0f64;
    let mut prev_g = 0f64;
    for c in children {
        match c {
            Node::Glue {
                name,
                width: w,
                stretch,
                shrink,
                stretch_order,
                shrink_order,
            } => {
                let mut w = *w;
                match sign {
                    Sign::Stretch if *stretch_order as usize == order => {
                        cum += *stretch as f64;
                        let g = (gs * cum).round();
                        w += g as i64 - prev_g as i64;
                        prev_g = g;
                    }
                    Sign::Shrink if *shrink_order as usize == order => {
                        cum -= *shrink as f64;
                        let g = (gs * cum).round();
                        w += g as i64 - prev_g as i64;
                        prev_g = g;
                    }
                    _ => {}
                }
                out.push(Node::Glue {
                    name: *name,
                    width: w,
                    stretch: *stretch,
                    shrink: *shrink,
                    stretch_order: *stretch_order,
                    shrink_order: *shrink_order,
                });
            }
            // 引导符节点宽度同胶水结算（tex.web hlist_out 的 leader glue 取同一
            // glue_set）——结算后 shipout 物化时才知道点线要铺多宽。
            Node::Leaders {
                kind,
                inner,
                width: w,
                stretch,
                shrink,
                stretch_order,
                shrink_order,
            } => {
                let mut w = *w;
                match sign {
                    Sign::Stretch if *stretch_order as usize == order => {
                        cum += *stretch as f64;
                        let g = (gs * cum).round();
                        w += g as i64 - prev_g as i64;
                        prev_g = g;
                    }
                    Sign::Shrink if *shrink_order as usize == order => {
                        cum -= *shrink as f64;
                        let g = (gs * cum).round();
                        w += g as i64 - prev_g as i64;
                        prev_g = g;
                    }
                    _ => {}
                }
                out.push(Node::Leaders {
                    kind: *kind,
                    inner: inner.clone(),
                    width: w,
                    stretch: *stretch,
                    shrink: *shrink,
                    stretch_order: *stretch_order,
                    shrink_order: *shrink_order,
                });
            }
            other => out.push(other.clone()),
        }
    }
    BoxNode {
        kind: BoxKind::HBox,
        width,
        height: natural.height,
        depth: natural.depth,
        shift: 0,
        children: std::rc::Rc::new(out),
    }
}

/// 子树是否含引导符（`Node::Leaders`）——`materialize_leaders` 的只读快查。
///
/// 与 `materialize_leaders` 的递归范围一致：只下降 `Node::Box`；遇 `Node::Leaders`
/// 即返回 true（无需进入引导单元内部——物化慢路径会处理其 inner）。
fn has_leaders(b: &BoxNode) -> bool {
    b.children.iter().any(|n| match n {
        Node::Leaders { .. } => true,
        Node::Box(inner) => has_leaders(inner),
        _ => false,
    })
}

/// shipout 物化引导符（tex.web §623-629 `hlist_out`/`vlist_out` leader 分支）：
/// 把 [`Node::Leaders`] 替换为引导单元的逐份拷贝（配 `\kern` 站位），递归子树。
/// DVI 写出器把 Leaders 当 no-op 跳过，故引导内容必须在 ship 边界落成实体节点。
/// 引导节点 width 已由 `hpack` 结算（NTex 盒子不存 glue_set），直接当区域宽；
/// 不做 tex.web 的 `rule_wd+10`/`edge-10` 补偿（定点算术的浮点容差手段）。
pub fn materialize_leaders(b: &mut BoxNode) {
    // 快速路径：无引导符的子树无需重写——未物化内容与现有内容逐节点等价，
    // 而重建会经 `Rc::make_mut` 在共享子树（增量复用注入的行盒）上触发
    // CoW 整份拷贝（第三十刀实测每页 2x 开销）。
    if !has_leaders(b) {
        return;
    }
    let horiz = b.kind == BoxKind::HBox;
    let mut out: Vec<Node> = Vec::with_capacity(b.children.len());
    let mut cur = 0i64; // 盒内相对光标（tex.web cur_h−left_edge / cur_v−top_edge）
    for c in std::rc::Rc::make_mut(&mut b.children).drain(..) {
        match c {
            Node::Leaders {
                kind, inner, width, ..
            } => {
                let unit = match *inner {
                    Node::Box(mut ib) => {
                        materialize_leaders(&mut ib); // 引导单元内部可再含引导符
                        Node::Box(ib)
                    }
                    other => other,
                };
                let d = unit.dimensions();
                // 水平引导量单元 width；垂直引导量单元 h+d（tex.web L12637）。
                let unit_ext = if horiz { d.width } else { d.total() };
                if unit_ext <= 0 || width <= 0 {
                    continue; // tex.web：装不下一个完整单元 → 整段不输出
                }
                let edge = cur + width;
                let (mut nxt, lx) = match kind {
                    LeadersKind::Leaders => {
                        // 对齐网格：left_edge(=0) 起 unit_ext 的最小整数倍 ≥ cur
                        let first = (cur / unit_ext) * unit_ext;
                        (if first < cur { first + unit_ext } else { first }, 0)
                    }
                    LeadersKind::Cleaders => {
                        let lr = width % unit_ext;
                        (cur + lr / 2, 0)
                    }
                    LeadersKind::Xleaders => {
                        let lq = width / unit_ext;
                        let lr = width % unit_ext;
                        let lx = lr / (lq + 1);
                        (cur + (lr - (lq - 1) * lx) / 2, lx)
                    }
                };
                while nxt + unit_ext <= edge {
                    let gap = nxt - cur;
                    if gap != 0 {
                        out.push(Node::Kern { width: gap });
                    }
                    out.push(unit.clone());
                    cur = nxt + unit_ext;
                    nxt += unit_ext + lx;
                }
                // 尾部字距补齐区域余量：替换的是宽为 width 的节点，后续内容
                // （同一列表里引导符之后的节点）必须从 edge 起排。
                let rest = edge - cur;
                if rest != 0 {
                    out.push(Node::Kern { width: rest });
                }
                cur = edge;
            }
            Node::Box(mut ib) => {
                materialize_leaders(&mut ib);
                cur += if horiz {
                    ib.width
                } else {
                    ib.height + ib.depth
                };
                out.push(Node::Box(ib));
            }
            other => {
                cur += other.dimensions().width;
                out.push(other);
            }
        }
    }
    b.children = std::rc::Rc::new(out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ntex_core::register::SP_PER_PT;

    #[test]
    fn box_children_clone_shares_then_detaches_on_write() {
        let a = Node::Box(BoxNode::new_hbox(vec![
            char_of(10, 7, 2),
            char_of(20, 8, 3),
        ]));
        let mut b = a.clone();
        let (Node::Box(a), Node::Box(b)) = (&a, &mut b) else {
            panic!("应为行盒");
        };
        assert!(std::rc::Rc::ptr_eq(&a.children, &b.children));
        assert_eq!(a, b);
        std::rc::Rc::make_mut(&mut b.children)[0] = char_of(30, 9, 4);
        assert!(!std::rc::Rc::ptr_eq(&a.children, &b.children));
        assert_eq!(a.children[0], char_of(10, 7, 2));
        assert_eq!(b.children[0], char_of(30, 9, 4));
        assert_eq!(a.children[1], b.children[1]);
    }

    #[test]
    fn materialize_leaders_keeps_shared_children_when_absent() {
        let mut a = BoxNode::new_hbox(vec![char_of(10, 7, 2), char_of(20, 8, 3)]);
        let before = a.children.clone();
        let snapshot = a.clone();
        materialize_leaders(&mut a);
        // 无引导符的子树不重写：共享句柄不得被 CoW 分离（第三十刀每页 2x 开销锁）。
        assert!(std::rc::Rc::ptr_eq(&before, &a.children));
        assert_eq!(a, snapshot);
    }

    #[test]
    fn materialize_leaders_cow_detaches_shared_tree() {
        let unit = Node::Box(BoxNode::new_hbox(vec![char_of(10, 5, 0)]));
        let mut a = BoxNode::new_hbox(vec![Node::Leaders {
            kind: LeadersKind::Leaders,
            inner: Box::new(unit),
            width: 30,
            stretch: 0,
            shrink: 0,
            stretch_order: 0,
            shrink_order: 0,
        }]);
        let orig = a.clone(); // 共享 children Rc
        materialize_leaders(&mut a);
        // 有引导符时必须经 make_mut 分离并展开为 3 份单元，共享方原样保留。
        assert!(!std::rc::Rc::ptr_eq(&orig.children, &a.children));
        assert_eq!(a.children.len(), 3);
        assert!(a.children.iter().all(|n| matches!(n, Node::Box(_))));
        assert_eq!(orig.children.len(), 1);
        assert!(matches!(orig.children[0], Node::Leaders { .. }));
    }

    #[test]
    fn materialize_leaders_reaches_nested_box_and_preserves_shared_branch() {
        let leader = Node::Leaders {
            kind: LeadersKind::Leaders,
            inner: Box::new(Node::Box(BoxNode::new_hbox(vec![char_of(10, 5, 0)]))),
            width: 25,
            stretch: 0,
            shrink: 0,
            stretch_order: 0,
            shrink_order: 0,
        };
        let nested = BoxNode::new_hbox(vec![leader]);
        let mut root = BoxNode::new_hbox(vec![Node::Box(nested.clone()), Node::Box(nested)]);
        let shared = root.clone();
        materialize_leaders(&mut root);
        // 普通子盒内的 leaders 也要物化；外层共享句柄分离，原快照保持未物化。
        assert!(!std::rc::Rc::ptr_eq(&shared.children, &root.children));
        let nodes: Vec<&BoxNode> = root
            .children
            .iter()
            .map(|n| match n {
                Node::Box(b) => b,
                _ => panic!("应全为盒子"),
            })
            .collect();
        for b in &nodes {
            assert_eq!(b.children.len(), 3); // 2 份单元 + 剩余 5sp kern
            assert!(!b.children.iter().any(|c| matches!(c, Node::Leaders { .. })));
        }
        let Node::Box(orig_first) = &shared.children[0] else {
            panic!("共享方应为盒子");
        };
        assert!(matches!(orig_first.children[0], Node::Leaders { .. }));
        assert!(
            matches!(shared.children[1], Node::Box(ref b) if matches!(b.children[0], Node::Leaders { .. }))
        );
    }

    fn char_of(w: i64, h: i64, d: i64) -> Node {
        Node::Char {
            font: FontId(0),
            charcode: 65,
            width: w,
            height: h,
            depth: d,
        }
    }

    fn glue(w: i64) -> Node {
        Node::Glue {
            name: None,
            width: w,
            stretch: 0,
            shrink: 0,
            stretch_order: 0,
            shrink_order: 0,
        }
    }

    fn kern(w: i64) -> Node {
        Node::Kern { width: w }
    }

    /// 单位一致性：1pt = 65536sp，与 `ntex_core::register` 常量一致。
    #[test]
    fn sp_units_match_register() {
        let d = hbox_dimensions(&[char_of(SP_PER_PT, 0, 0)]);
        assert_eq!(d.width, SP_PER_PT);
        assert_eq!(d.width, 65_536);
    }

    #[test]
    fn hbox_width_is_sum() {
        let d = hbox_dimensions(&[
            char_of(100, 10, 2),
            glue(30),
            kern(7),
            Node::Penalty { penalty: -50 },
            char_of(3, 5, 1),
        ]);
        assert_eq!(d.width, 140);
    }

    #[test]
    fn hbox_height_depth_are_max() {
        let d = hbox_dimensions(&[
            char_of(10, 12, 3),
            char_of(10, 7, 9),
            Node::Rule {
                width: 4,
                height: 20,
                depth: 1,
            },
            glue(5),
        ]);
        assert_eq!(d.height, 20);
        assert_eq!(d.depth, 9);
        // 胶水不参与 height/depth。
        let only_glue = hbox_dimensions(&[glue(50), kern(50), Node::Penalty { penalty: 0 }]);
        assert_eq!(only_glue.height, 0);
        assert_eq!(only_glue.depth, 0);
    }

    #[test]
    fn hbox_empty_is_zero() {
        assert_eq!(hbox_dimensions(&[]), BoxDimensions::ZERO);
    }

    #[test]
    fn vbox_width_is_max_of_box_rule_leader() {
        // tex.web vpackage L13201-13206：宽度只由 box/rule/leaders 贡献。
        let b1 = BoxNode::new_hbox(vec![char_of(10, 5, 0)]);
        let b2 = BoxNode::new_hbox(vec![char_of(40, 5, 0)]);
        let d = vbox_dimensions(&[Node::Box(b1), glue(90), Node::Box(b2)]);
        assert_eq!(d.width, 40, "竖直 glue 的 width 不是横向占用");
        // 子盒 shift 计入 vlist 宽度（\moveleft 为负、\moveright 为正）。
        let mut shifted = BoxNode::new_hbox(vec![char_of(40, 5, 0)]);
        shifted.shift = 10;
        let d = vbox_dimensions(&[glue(90), Node::Box(shifted)]);
        assert_eq!(d.width, 50);
    }

    #[test]
    fn vlist_width_ignores_glue_kern_and_counts_shift_and_leaders() {
        // 规则无 shift（tex.web `if type(p)>=rule_node then s:=0`）。
        assert_eq!(
            vlist_width(&[glue(500), kern(400), Node::Penalty { penalty: 0 }]),
            0
        );
        assert_eq!(
            vlist_width(&[
                Node::Rule {
                    width: 30,
                    height: 1,
                    depth: 0,
                },
                glue(500),
            ]),
            30
        );
        // leaders 取被重复盒的宽度（leader_ptr），不是承载胶水 width。
        let inner = BoxNode::new_hbox(vec![char_of(12, 3, 4)]);
        let leaders = Node::Leaders {
            kind: LeadersKind::Leaders,
            inner: Box::new(Node::Box(inner)),
            width: 120,
            stretch: 0,
            shrink: 0,
            stretch_order: 0,
            shrink_order: 0,
        };
        assert_eq!(vlist_width(&[leaders, glue(500)]), 12);
    }

    #[test]
    fn vbox_total_is_sum_height_first_depth_remainder() {
        // 首件 h=10 d=2，次件 h=3 d=1：x = 0+10 + (2+3) = 15，d = 1。
        // （tex.web 结转算法：height=自然高 x=15，depth=末件挂起 d=1；total=16 不变。）
        let d = vbox_dimensions(&[char_of(5, 10, 2), char_of(5, 3, 1)]);
        assert_eq!(d.height, 15);
        assert_eq!(d.depth, 1);
        assert_eq!(d.total(), 16);
    }

    #[test]
    fn vbox_glue_kern_advance_natural_height() {
        // tex.web L13196/L13209：glue/kern 结转挂起深度并按 width 推进自然高。
        // glue(10) + kern(5) → height=15，depth=0（无盒则无挂起深度）。
        // 回归背景：旧实现胶水不占高，\vtop 内多行中文的行间 glue 归零、
        // 行盒贴死（resume-plain.tex 现场报告）。
        let d = vbox_dimensions(&[glue(10), kern(5), Node::Penalty { penalty: 0 }]);
        assert_eq!(d.width, 0, "glue/kern 只推进自然高，不计 vlist 宽度");
        assert_eq!(d.height, 15);
        assert_eq!(d.depth, 0);
    }

    #[test]
    fn vbox_glue_between_boxes_flushes_pending_depth() {
        // 盒(h=8,d=2) + glue(5) + 盒(h=3,d=1)：
        // x = 8 + (2+5) + 3 = 18，d = 1（末盒深度保持挂起）→ (18+1)。
        let b1 = BoxNode::new_hbox(vec![char_of(10, 8, 2)]);
        let b2 = BoxNode::new_hbox(vec![char_of(10, 3, 1)]);
        let d = vbox_dimensions(&[Node::Box(b1), glue(5), Node::Box(b2)]);
        assert_eq!(d.height, 18);
        assert_eq!(d.depth, 1);
        assert_eq!(d.total(), 19);
    }

    #[test]
    fn vbox_empty_is_zero() {
        assert_eq!(vbox_dimensions(&[]), BoxDimensions::ZERO);
    }

    #[test]
    fn box_node_constructors_fix_dimensions() {
        let hb = BoxNode::new_hbox(vec![char_of(10, 4, 1), char_of(20, 6, 3)]);
        assert_eq!(hb.width, 30);
        assert_eq!(hb.height, 6);
        assert_eq!(hb.depth, 3);
        assert_eq!(hb.shift, 0);
        assert_eq!(hb.kind, BoxKind::HBox);

        let v1 = BoxNode::new_hbox(vec![char_of(8, 9, 1)]);
        let v2 = BoxNode::new_hbox(vec![char_of(8, 2, 2)]);
        let vb = BoxNode::new_vbox(vec![Node::Box(v1), Node::Box(v2)]);
        assert_eq!(vb.width, 8);
        // 结转算法：x = 9 + (1+2) = 12，d = 2。
        assert_eq!(vb.height, 12);
        assert_eq!(vb.depth, 2);
        assert_eq!(vb.kind, BoxKind::VBox);
    }

    #[test]
    fn leaders_dimensions_come_from_inner_box() {
        let inner = BoxNode::new_hbox(vec![char_of(12, 3, 4)]);
        let ld = Node::Leaders {
            kind: LeadersKind::Leaders,
            inner: Box::new(Node::Box(inner.clone())),
            width: 120,
            stretch: 0,
            shrink: 0,
            stretch_order: 0,
            shrink_order: 0,
        };
        let d = ld.dimensions();
        assert_eq!(d.width, 120);
        assert_eq!(d.height, 3);
        assert_eq!(d.depth, 4);
        assert!(ld.has_vertical_extent());
    }

    #[test]
    fn discardable_classification() {
        assert!(Node::Glue {
            name: None,
            width: 0,
            stretch: 0,
            shrink: 0,
            stretch_order: 0,
            shrink_order: 0,
        }
        .is_discardable());
        assert!(Node::Kern { width: 0 }.is_discardable());
        assert!(Node::Penalty { penalty: 0 }.is_discardable());
        assert!(!char_of(1, 1, 1).is_discardable());
        assert!(!Node::Box(BoxNode::new_hbox(vec![])).is_discardable());
    }

    #[test]
    fn vsplit_uses_vert_break_and_prunes_break_material() {
        // A breakpoint is q itself, rather than the first item after a
        // size-threshold crossing.  The -101/-100/-1000 group models the
        // TRIP page-2 shape; its values are deliberately not inspected by the
        // pruning step.
        let first = Node::Box(BoxNode::new_hbox(vec![char_of(10, 20, 0)]));
        let second = Node::Box(BoxNode::new_hbox(vec![char_of(10, 20, 0)]));
        let input = BoxNode::new_vbox(vec![
            first.clone(),
            Node::Penalty { penalty: -101 },
            Node::Penalty { penalty: -100 },
            Node::Penalty { penalty: -1000 },
            Node::Glue {
                name: None,
                width: 7,
                stretch: 0,
                shrink: 0,
                stretch_order: 0,
                shrink_order: 0,
            },
            second.clone(),
        ]);
        let (top, rest) = split_vbox(input, 20, Glue::new(25, 0, 0));
        // GT 铁证（Knuth tex, vk3 探针 2026-11-04）：断点 q **之前**的 penalty
        // 链保留在顶盒（\vsplit 打包循环 `while link(p)≠q` 只收 q 前材料）；
        // q 本身不入顶盒——本例最低成本断点恰是 penalty -1000（pi 最负），
        // 故顶盒 = hbox A + (-101) + (-100)，-1000 是 q 被排除。
        // 旧期望「顶盒 pop 掉 penalties」是余量侧 prune 的误提前，被 GT 反证。
        assert_eq!(
            *top.children,
            vec![
                first,
                Node::Penalty { penalty: -101 },
                Node::Penalty { penalty: -100 },
            ]
        );
        assert_eq!(rest.children.len(), 2);
        assert!(matches!(
            rest.children[0],
            Node::Glue {
                name: Some("splittopskip"),
                width: 5,
                ..
            }
        ));
        assert_eq!(rest.children[1], second);
    }

    #[test]
    fn vsplit_prune_passes_marks_and_inserts_before_first_rule() {
        let mark = Node::Mark {
            class: Some(2),
            text: "kept".into(),
            tokens: Vec::new(),
        };
        let rule = Node::Rule {
            width: 0,
            height: 2,
            depth: 0,
        };
        let mut nodes = vec![
            Node::Penalty { penalty: -50 },
            mark.clone(),
            Node::Kern { width: 3 },
            rule.clone(),
        ];
        prune_vsplit_top(&mut nodes, Glue::new(10, 4, 1));
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[0], mark);
        assert!(matches!(
            nodes[1],
            Node::Glue {
                name: Some("splittopskip"),
                width: 8,
                stretch: 4,
                shrink: 1,
                ..
            }
        ));
        assert_eq!(nodes[2], rule);
    }

    #[test]
    fn vsplit_to_maxdimen_voids_remainder_despite_interior_penalty() {
        // GT（Knuth tex, mk1/mk3 探针 2026-11-03）：`\vsplit\tb to \maxdimen`
        // 对 `mark{kern hbox mark kern hbox penalty100 hbox}` 形状的列表，
        // 末尾的隐式 eject 断点（pi=-10000）成本必然 ≤ 中部 penalty 候选
        // （b(underfull)=10000 + 100 = 10100 或 deplorable），故 q=null ——
        // 全部材料进顶盒、余量**置空**（tex.web L19060-19064 box(n):=null）。
        // 回归：曾用非 tex.web 的 eject_at_end=false 丢弃末尾候选 + 按尺寸
        // 累计硬切兜底，余量残留 hbox C（mk3 探针 STEP2 tb ht=10pt≠GT 0pt）。
        let a = BoxNode::new_hbox(vec![char_of(10, 20, 0)]);
        let b = BoxNode::new_hbox(vec![char_of(10, 20, 0)]);
        let c = BoxNode::new_hbox(vec![char_of(10, 20, 0)]);
        let input = BoxNode::new_vbox(vec![
            Node::Mark {
                class: None,
                text: "M1".into(),
                tokens: Vec::new(),
            },
            Node::Box(a),
            Node::Mark {
                class: None,
                text: "M2".into(),
                tokens: Vec::new(),
            },
            Node::Box(b),
            Node::Penalty { penalty: 100 },
            Node::Box(c),
        ]);
        let maxdimen = 1_073_741_823i64; // tex.web \maxdimen（sp）
        let (top, rest) = split_vbox(input, maxdimen, Glue::new(10, 0, 0));
        // 顶盒含全部三盒（mark 不计尺寸）
        let boxes_in_top = top
            .children
            .iter()
            .filter(|n| matches!(n, Node::Box(_)))
            .count();
        assert_eq!(boxes_in_top, 3, "all boxes go to the split-off top");
        // 余量置空（q=null ⇒ box(n):=null）
        assert!(
            rest.children.is_empty(),
            "remainder must be void when the end-of-list eject wins, got {:?}",
            rest.children
        );
    }

    #[test]
    fn vsplit_top_keeps_discardables_adjacent_to_breakpoint() {
        // GT（Knuth tex, vk2 探针 2026-11-04）：tex.web vsplit 的顶盒是 marks
        // 采集循环截断到 q 的链（L19084-19101），紧邻断点前的 kern **保留在
        // 顶盒**——`\vbox{hbox{A}\kern3pt\penalty-10000 hbox{B}}` 切 5pt，
        // 真 TeX showbox 顶盒含 `.\kern 3.0`；prune_page_top 只作用余量侧。
        // 回归：曾在顶盒尾部 pop 掉 glue/kern/penalty（把余量侧的 prune 误提前
        // 到顶盒），顶盒丢 kern。
        let a = BoxNode::new_hbox(vec![char_of(10, 20, 0)]);
        let b = BoxNode::new_hbox(vec![char_of(10, 20, 0)]);
        let input = BoxNode::new_vbox(vec![
            Node::Box(a),
            Node::Kern { width: 3 * 65_536 },
            Node::Penalty { penalty: -10_000 },
            Node::Box(b),
        ]);
        let (top, rest) = split_vbox(input, 5 * 65_536, Glue::new(10, 0, 0));
        // 顶盒 = [hbox A, kern 3pt]：kern 紧邻断点 penalty 之前，必须保留
        assert_eq!(top.children.len(), 2, "top keeps kern adjacent to break");
        assert!(matches!(top.children[1], Node::Kern { .. }));
        // 余量 = [hbox B]（断点 penalty 本身不进任何一侧，prune 已插 splittopskip）
        assert_eq!(rest.children.len(), 2);
        assert!(matches!(rest.children[1], Node::Box(_)));
    }

    #[test]
    fn insertion_vert_break_keeps_taken_unscaled_after_vfil() {
        // TRIP L122--128: count100=2000 scales page-goal debit only.  The
        // break machine still traverses this original vlist at w=803pt, and
        // the first 267.7pt box wins at its -101 penalty because the leading
        // vfil makes the underfull badness zero.
        let pt = 65_536;
        let box_267_7 = || BoxNode {
            kind: BoxKind::VBox,
            width: 0,
            height: 2677 * pt / 10,
            depth: 0,
            shift: 0,
            children: std::rc::Rc::new(vec![]),
        };
        let body = BoxNode::new_vbox(vec![
            Node::Glue {
                name: None,
                width: 0,
                stretch: pt,
                shrink: 0,
                stretch_order: GLUE_ORDER_FIL,
                shrink_order: 0,
            },
            Node::Box(box_267_7()),
            Node::Penalty { penalty: -101 },
            Node::Box(box_267_7()),
            Node::Penalty { penalty: -100 },
            Node::Box(box_267_7()),
            Node::Penalty { penalty: -1000 },
        ]);

        let split = vert_break(&body, 803 * pt, -2 * pt);
        assert_eq!(split.penalty, Some(-101));
        assert_eq!(split.taken, 2677 * pt / 10);
        assert_eq!(split.cut, 2, "q is the -101 penalty itself");
    }
}
