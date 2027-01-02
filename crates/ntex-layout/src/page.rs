//! 断页 DP（M3-5-2）：TeX page builder（tex.web §598-§611 子集）。
//!
//! 实现 `build_page` / `fire_up` / `vpackage`：
//!
//! - 贡献列表（顶层垂直列表）逐节点搬入当前页，跟踪 `page_total`（自然高度）、
//!   各阶拉伸、收缩、最后盒子深度与 `\maxdepth` 钳制；
//! - 胶水/kern（后继为胶水）/penalty 是合法断点，按 TeX §602 计算 badness 与
//!   成本 `c`，维护最佳断点（`<=` 平局取后者）；`c=awful` 或 `\penalty≤-10000`
//!   立即 `fire_up`；
//! - `fire_up` 按最佳断点把页面切为 vbox（`vpackage` 以 `best_size`=页目标高打包，
//!   子节点宽度保持自然值——tex.web 把 glue_set 存在盒上而 NTex 无此字段，烘焙会
//!   经 `\unvbox\@cclv` 残留进输出例程的重打包），余下节点退回贡献列表前端；
//!   触发节点（eject 的 penalty 等）留待对（新）空页重处理并被丢弃——
//!   这正是 `\end` 不产生多余空页的机制。
//!
//! Insert 已做最小脚注计账（按 `\count/\dimen/\skip` 三联寄存器扣 page_goal），
//! 但长插入物 split/holdover 仍是已登记简化。mark/whatsit 不参与断页测量。
//! 用户 output routine（M3-5-3）由 [crate::typeset::NodeBuilder] 在页面产出后
//! 路由到 box255 + 引擎 token 注入。

use std::collections::{HashMap, HashSet};

use ntex_core::param::Params;
use ntex_core::register::{Glue, REGISTER_COUNT};

use crate::node::{prune_vsplit_top, vert_break, vlist_width, BoxKind, BoxNode, Node};

/// tex.web's `last_glue`, `last_kern`, and `last_penalty` for the most
/// recently processed contribution. Only one node kind is active at a time.
#[derive(Debug, Clone, Copy)]
enum LastContribution {
    Glue(Glue),
    Kern(i64),
    Penalty(i64),
}

/// tex.web `page_contents` 三态（L19144-19146）。
///
/// 顺序敏感：tex.web 用 `page_contents<box_there` 比较判定「空页/仅 insert」，
/// 两个区间语义不同——empty 上首盒走 `freeze_page_specs(box_there)`；inserts_only
/// 上首盒**只置 box_there 不重冻页**（页目标已被 insert 扣减、拉伸/收缩账已记），
/// 但仍照常插入 `\topskip` 胶水（tex.web L19509-19516）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum PageContents {
    /// 空页：尚无贡献冻定页规格。
    Empty = 0,
    /// 只有 insert/free 贡献（`freeze_page_specs(inserts_only)`）。
    InsertsOnly = 1,
    /// 页上已有盒或规则（`freeze_page_specs(box_there)`）。
    BoxThere = 2,
}

/// 无穷惩罚 / badness 常量（tex.web §3258、§18903）。
const INF_PENALTY: i64 = 10_000;
const EJECT_PENALTY: i64 = -INF_PENALTY;
const INF_BAD: i64 = 10_000;
const AWFUL_BAD: i64 = (1 << 30) - 1; // tex.web `@'7777777777`
const DEPLORABLE: i64 = 100_000;

/// `ignore_depth`（tex.web §321）：无前驱盒子时 interline glue 被抑制。
pub const IGNORE_DEPTH: i64 = -65_536_000;

/// Insert 三联寄存器镜像（`\count` factor / `\dimen` max height /
/// `\skip` first-insert skip）。TeX 的插入类号与盒寄存器号共用下标。
///
/// **M5 阶段六（检查点捕获成本）**：三根向量各 32768 槽（≈1.5MB/份），而
/// 段边界检查点（`LayoutBoundary`，增量排版器私有）每次捕获都整体克隆
/// NodeBuilder——深拷贝三根向量曾占单次捕获 ~1ms（RollbackPoint 密度 1/8 时
/// 一次编辑仍要 ~20 次捕获）。改 `Rc` 写时复制：克隆退化为引用计数，写侧
/// `Rc::make_mut` 仅在检查点快照仍持有旧副本时才深拷贝一次（随后唯一持有，
/// 连续写零拷贝）。写频不高于捕获频（`\count<n>` 赋值偶发，`\count0` 页号
/// 每页一次也仅单向量、按捕获间隔摊薄），净收益为正。
/// 模式先例：M5 阶段五的 `BoxFile`（盒子寄存器文件 `Rc` 共享）。
#[derive(Debug, Clone)]
pub struct InsertRegs {
    counts: std::rc::Rc<Vec<i64>>,
    dimens: std::rc::Rc<Vec<i64>>,
    skips: std::rc::Rc<Vec<Glue>>,
}

impl PartialEq for InsertRegs {
    fn eq(&self, other: &Self) -> bool {
        (std::rc::Rc::ptr_eq(&self.counts, &other.counts)
            || self.counts.as_slice() == other.counts.as_slice())
            && (std::rc::Rc::ptr_eq(&self.dimens, &other.dimens)
                || self.dimens.as_slice() == other.dimens.as_slice())
            && (std::rc::Rc::ptr_eq(&self.skips, &other.skips)
                || self.skips.as_slice() == other.skips.as_slice())
    }
}

impl Default for InsertRegs {
    fn default() -> Self {
        Self {
            counts: std::rc::Rc::new(vec![0; REGISTER_COUNT]),
            dimens: std::rc::Rc::new(vec![0; REGISTER_COUNT]),
            skips: std::rc::Rc::new(vec![Glue::ZERO; REGISTER_COUNT]),
        }
    }
}

impl InsertRegs {
    /// 只读视图（断页成本核算每贡献查询）。
    pub fn counts(&self) -> &[i64] {
        &self.counts
    }

    /// 指定 insert 类集合上的三联寄存器值相等（M5 阶段六第二十五刀）。
    ///
    /// 页构建器只在处理某类的 `Ins` 节点时读该类下标的三联向量；未出现类的
    /// 值变化不改变布局输出，故复用判定只比较「已用类 ∪ 待注入节点的类」。
    /// 越界下标两侧都不存在（`set_*` 对越界是 no-op）视为相等。
    pub fn equals_on(&self, other: &Self, classes: &std::collections::HashSet<usize>) -> bool {
        if classes.is_empty() {
            return true;
        }
        if std::rc::Rc::ptr_eq(&self.counts, &other.counts)
            && std::rc::Rc::ptr_eq(&self.dimens, &other.dimens)
            && std::rc::Rc::ptr_eq(&self.skips, &other.skips)
        {
            return true;
        }
        classes.iter().all(|&i| {
            self.counts.get(i) == other.counts.get(i)
                && self.dimens.get(i) == other.dimens.get(i)
                && self.skips.get(i) == other.skips.get(i)
        })
    }
    pub fn dimens(&self) -> &[i64] {
        &self.dimens
    }
    pub fn skips(&self) -> &[Glue] {
        &self.skips
    }
    /// `\count<n>` 赋值（写时复制：仅当检查点快照仍持旧副本时深拷贝）。
    pub fn set_count(&mut self, idx: usize, value: i64) {
        if let Some(slot) = self.counts.get(idx) {
            if *slot == value {
                return;
            }
            std::rc::Rc::make_mut(&mut self.counts)[idx] = value;
        }
    }
    pub fn set_dimen(&mut self, idx: usize, value: i64) {
        if let Some(slot) = self.dimens.get(idx) {
            if *slot == value {
                return;
            }
            std::rc::Rc::make_mut(&mut self.dimens)[idx] = value;
        }
    }
    pub fn set_skip(&mut self, idx: usize, value: Glue) {
        if let Some(slot) = self.skips.get(idx) {
            if *slot == value {
                return;
            }
            std::rc::Rc::make_mut(&mut self.skips)[idx] = value;
        }
    }
    /// 从（fmt 快照恢复的）裸向量构造。
    pub fn from_parts(counts: Vec<i64>, dimens: Vec<i64>, skips: Vec<Glue>) -> Self {
        debug_assert_eq!(
            counts.len(),
            REGISTER_COUNT,
            "fmt 快照 counts 槽数须为 REGISTER_COUNT"
        );
        debug_assert_eq!(
            dimens.len(),
            REGISTER_COUNT,
            "fmt 快照 dimens 槽数须为 REGISTER_COUNT"
        );
        debug_assert_eq!(
            skips.len(),
            REGISTER_COUNT,
            "fmt 快照 skips 槽数须为 REGISTER_COUNT"
        );
        Self {
            counts: std::rc::Rc::new(counts),
            dimens: std::rc::Rc::new(dimens),
            skips: std::rc::Rc::new(skips),
        }
    }
}

/// 页面构建器状态（tex.web `page_so_far` 的 Rust 表达）。
/// `Clone`（M5 阶段三）：排版层段边界检查点克隆页面构建器
/// （当前页内容 + page_so_far 测量 + 最佳断点），回滚/复用推进共用。
#[derive(Debug, Clone)]
pub struct PageBuilder {
    /// 当前页节点（已接收的贡献；`fire_up` 时按最佳断点切片）。
    page: Vec<Node>,
    last_contribution: Option<LastContribution>,
    /// page_so_far[1]：自然高度。
    total: i64,
    /// page_so_far[2..6]：各阶拉伸 [normal, fil, fill, filll]。
    stretch: [i64; 4],
    /// page_so_far[6]：收缩。
    shrink: i64,
    /// page_so_far[7]：最后盒子深度（`\maxdepth` 钳制后）。
    depth: i64,
    /// page_so_far[0]：页目标高度（freeze 时 `\vsize`）。
    goal: i64,
    /// 页最大深度（freeze 时 `\maxdepth`）。
    max_depth: i64,
    /// tex.web `page_contents`（empty / inserts_only / box_there）。
    contents: PageContents,
    /// 最佳断点（`page` 下标；= page.len() 表示"触发节点处"即页末端）。
    best: Option<usize>,
    /// 最佳断点是否惩罚节点及其惩罚值（tex.web `fire_up` 的
    /// `@<Set the value of |output_penalty|@>`：`type(best_page_break)=penalty_node`
    /// → `\outputpenalty := penalty(best_page_break)`；否则（胶水/kern 断点）
    /// → `\outputpenalty := inf_penalty`(10000)。输出例程点火前由引擎经
    /// TokenSink 查询写入 [`Primitive::OutputPenalty`](ntex_core::eqtb)。
    best_penalty: Option<i64>,
    /// held-over insert 前移重试用的非 eject 最佳断点。TRIP 的段内强制断行
    /// penalty 会以巨大负值进入页材料，但 insert 重试要回到后续 vadjust
    /// penalty 这类普通断点。
    best_non_eject: Option<usize>,
    best_non_eject_penalty: Option<i64>,
    best_non_eject_cost: i64,
    best_non_eject_size: i64,
    /// 每次 fire_up 为该页写定的 `\outputpenalty` 值队列（tex.web
    /// `@<Set the value of |output_penalty|@>` 在 fire_up 入口执行，先于
    /// `start_new_page` 重置）。**队列**而非单槽：例程运行期间页构建器照常断页
    /// （NTex 与 tex.web 的偏差），`\@doclearpage` 尾的 `\vbox{}\clearpage` 会在
    /// 一帧内产出多页排队——若注入时统一取「最后一次点火」的惩罚，队首页拿到的
    /// 是队尾页的 -\@Mi，`\outputpenalty<-\@M` 恒真 → 永远走 `\@specialoutput`
    /// 自持冲页（双栏短文档 0 页/100 dead cycles 的根因）。FIFO 与
    /// pending_pages 队列一一对应：fire_up 恒入队，弹出由例程的**消费事实**
    /// 驱动（消费几页弹几个，见 [`Self::pop_fired_penalty`]）。
    fired_penalties: std::collections::VecDeque<i64>,
    /// `\insertpenalties` snapshot paired with each pending page.
    fired_insert_penalties: std::collections::VecDeque<i64>,
    /// Snapshot exposed while the corresponding output routine runs.
    output_insert_penalties: Option<i64>,
    /// 最近一次 fire_up 写定的值（tex.web：`\outputpenalty` 是全局整数，只在
    /// fire_up 写、从不清零）。例程注入的"页"可能不是断页产出——TRIP
    /// `\setbox255\vbox{}` 直接种页（无 fire_up）——此时读最近一次点火值。
    last_fired_penalty: Option<i64>,
    /// 最佳断点成本（`least_page_cost`）。
    best_cost: i64,
    /// 最佳断点时的目标高度（`best_size`，fire_up 打包用）。
    best_size: i64,
    /// 最后压入节点是否为盒子/规则（断点合法性 `precedes_break`）。
    last_is_box: bool,
    /// 页面最后**盒子**的深度（tex.web `prev_depth`；胶水不重置，
    /// 规则/断页重置为 [`IGNORE_DEPTH`]——interline glue 的依据）。
    prev_depth: i64,
    /// `\tracingpages>0`：本次 feed 的断页追踪（tex.web `Display the page break cost`）。
    tracing: bool,
    /// 空页零尺寸空盒持有槽（裁决未定）：真 TeX 会把 `\vbox{}` 入页使页非空，
    /// 其后的强制惩罚照常点火；NTex 为压 `\clearpage` 空白页而暂扣该盒，
    /// 待下一贡献裁决去向。见 [`Self::process`] Box 臂注释。
    held_zero_empty: Option<Node>,
    /// 持有盒放行旗标：浮体二击标记时置位，Box 臂消费后清除。
    keep_zero_empty: bool,
    /// 放行的页首零盒只用于让后继顶部胶水保留，不作为首基线插入 topskip。
    release_zero_without_topskip: bool,
    /// 追踪输出缓冲（feed_one 后由调用方取走写转录）。
    trace_buf: String,
    /// `\vsize` 的**事件面**最新值（[`Primitive::VSize`] 赋值经 `param_changed`
    /// 送达；与 `params.vsize` 镜像并行的第二通道）。输出例程在组内执行，组尾
    /// 的参数回滚会不经 `param_changed` 直接改写镜像，LaTeX 输出例程尾
    /// `\global\vsize\@colroom` 的目标收紧因此到不了 freeze——浮体页按整页
    /// 目标断出后再叠上浮体高度，正文冲出版心（transformer p6/p9 实测）。
    /// 事件面值只在显式赋值时更新，恰好承载 LaTeX「每次例程尾都重设 \vsize」
    /// 的契约；None 时退回镜像。
    vsize_live: Option<i64>,
    /// 当前页各 insert 类已接纳的自然高度（tex.web page_insert 中 `height(p)`）。
    insert_heights: HashMap<usize, i64>,
    /// 当前页已经为哪些 insert 类扣过 `\skip<class>`。
    insert_skips_seen: HashSet<usize>,
    /// `\insertpenalties` 的页面侧累计值。完整 TeX 在 page_ins 链上统计 split
    /// 和 held-over insert；这里至少覆盖 held-over 前移重试路径。
    insert_penalties: i64,
    /// 当前页已触发过 vert_break 拆分的 insert 类（tex.web `type(r)=split_up`）：
    /// 同类再遇溢出走 float_cost 计账照常入页，不重复拆分。
    split_up_classes: HashSet<usize>,
    /// `fire_up` 前暂存的 split insert remainder。tex.web 将它挂在 hold_head，
    /// 仅在当前页打包以后才成为新页材料；若立刻塞回 contribution，同一类的
    /// `split_up` 快路径会把 remainder 又吸回当前页。
    held_over_inserts: Vec<Node>,
    /// `fire_up` 后、新页尚未开始消费前的前缀材料（tex.web：fire_up 把
    /// hold_head 上的 held-over insertions 接到新一轮 `page_head` 前端）。
    /// 输出例程闭组时由 sink 取走排到例程回投材料**之前**（tex.web
    /// `resume_after_output` L19944-19953：heldover → 例程列表 → 贡献余料）；
    /// 无输出例程（默认直通）时由 `feed_one` FireUp 分支立即回投贡献列表
    /// 前端；dead-cycle 门限触发的默认输出（`default_output_routine`）同样
    /// 取走回投（两条不经 Output 闭组的路径都不得把前缀留到收尾）。
    new_page_prefix: Vec<Node>,
    insert_seen: bool,
    /// 累计页重置次数（`start_new_page` 不清零）。
    ///
    /// 段级复用闸用：段内若断页，`fire_up` 按**既有最佳断点**（`best` 下标与
    /// `best_size`）切页并把余量回投贡献列表——最佳断点取决于页内更早材料与
    /// 成本历史，不在段入口指纹内。段内随后对 `\lastskip` 等的读取会看到切页
    /// 后的页态/回投余量，缓存值可能过期。计数让闸把「段内断过页」的尾部读取
    /// 段保守执行；页目标收紧的整表重建也会重置页态。
    ///
    /// 回滚点快照（`LayoutBoundary`）会连此计数一起克隆/恢复——差值语义不受
    /// 影响：`resets_before` 总在段执行前、回滚之后捕获。
    page_resets: u64,
}

/// `process` 单节点处理结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// 节点已入页/丢弃，继续处理下一个贡献。
    Continue,
    /// 发生断页：触发节点仍在贡献列表前端，需 `fire_up`。
    FireUp,
}

impl Default for PageBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl PageBuilder {
    pub fn new() -> Self {
        Self {
            page: Vec::new(),
            last_contribution: None,
            total: 0,
            stretch: [0; 4],
            shrink: 0,
            depth: 0,
            goal: 0,
            max_depth: 0,
            contents: PageContents::Empty,
            best: None,
            best_penalty: None,
            best_non_eject: None,
            best_non_eject_penalty: None,
            best_non_eject_cost: AWFUL_BAD,
            best_non_eject_size: 0,
            fired_penalties: std::collections::VecDeque::new(),
            fired_insert_penalties: std::collections::VecDeque::new(),
            output_insert_penalties: None,
            last_fired_penalty: None,
            best_cost: AWFUL_BAD,
            best_size: 0,
            last_is_box: false,
            prev_depth: IGNORE_DEPTH,
            tracing: false,
            held_zero_empty: None,
            keep_zero_empty: false,
            release_zero_without_topskip: false,
            trace_buf: String::new(),
            vsize_live: None,
            insert_heights: HashMap::new(),
            insert_skips_seen: HashSet::new(),
            insert_penalties: 0,
            split_up_classes: HashSet::new(),
            held_over_inserts: Vec::new(),
            new_page_prefix: Vec::new(),
            insert_seen: false,
            page_resets: 0,
        }
    }

    /// `\vsize` 事件面更新（[NodeBuilder::param_changed] 调用）。
    pub fn note_vsize(&mut self, v: i64) {
        self.vsize_live = Some(v);
    }

    /// 恢复 `\vsize` 事件面通道（M5 阶段六第二十刀）：增量段复用时缓存节点流
    /// 重新注入，事件面是页构建器读 `\vsize` 的优先通道，必须与参数镜像一起
    /// 对齐到段后快照；`None` 表示尚未发生过显式赋值（退回镜像兜底）。
    pub fn set_vsize_live(&mut self, v: Option<i64>) {
        self.vsize_live = v;
    }

    pub fn last_penalty(&self) -> i64 {
        match self.last_contribution {
            Some(LastContribution::Penalty(v)) => v,
            _ => 0,
        }
    }

    pub fn last_kern(&self) -> i64 {
        match self.last_contribution {
            Some(LastContribution::Kern(v)) => v,
            _ => 0,
        }
    }

    pub fn last_glue(&self) -> Option<Glue> {
        match self.last_contribution {
            Some(LastContribution::Glue(g)) => Some(g),
            _ => None,
        }
    }

    /// 本轮 feed 生效的断页目标（事件面优先，镜像兜底）。
    fn live_vsize(&self, params: &Params) -> i64 {
        self.vsize_live.unwrap_or(params.vsize)
    }

    /// 当前页是否为空（tex.web `page_contents=empty`；供收尾 eject 判断与
    /// `\pagegoal` 等内部量的读回口径）。
    pub fn is_empty(&self) -> bool {
        self.contents == PageContents::Empty
    }

    /// tex.web `page_contents` 三态标签（段入口尾部读取指纹用）：0=empty、
    /// 1=inserts_only、2=box_there。
    pub fn page_contents_tag(&self) -> u8 {
        self.contents as u8
    }

    pub fn insert_fingerprint(&self) -> (Vec<(usize, i64)>, Vec<usize>, Vec<usize>) {
        let mut heights: Vec<_> = self.insert_heights.iter().map(|(&k, &v)| (k, v)).collect();
        heights.sort_unstable();
        let mut skips: Vec<_> = self.insert_skips_seen.iter().copied().collect();
        skips.sort_unstable();
        let mut split: Vec<_> = self.split_up_classes.iter().copied().collect();
        split.sort_unstable();
        (heights, skips, split)
    }

    pub fn zero_empty_state(&self) -> (bool, bool, bool) {
        (
            self.held_zero_empty.is_some(),
            self.keep_zero_empty,
            self.release_zero_without_topskip,
        )
    }

    pub fn vsize_live(&self) -> Option<i64> {
        self.vsize_live
    }

    pub fn page_dimen(&self, index: u8, output_active: bool) -> i64 {
        if self.is_empty() && !output_active {
            return if index == 0 { (1 << 30) - 1 } else { 0 };
        }
        // tex.web `page_so_far[0..7]`：goal / total / stretch[4] / shrink / depth。
        match index {
            0 => self.goal,
            1 => self.total,
            2..=5 => self.stretch[(index - 2) as usize],
            6 => self.shrink,
            7 => self.depth,
            _ => 0,
        }
    }

    /// tex.web `alter_page_so_far`（L23249）：`\pagegoal` / `\pagetotal` /
    /// `\pageshrink` 等内部量赋值直写 `page_so_far[c]`（下标同
    /// [`Self::page_dimen`]）。读回仍受 `page_contents=empty` 口径约束——
    /// tex.web `@<Fetch something on the page_so_far@>` 空页非 output_active
    /// 时除 index 0 读 `max_dimen` 外一律 0。
    pub fn set_page_dimen(&mut self, index: u8, value: i64) {
        match index {
            0 => self.goal = value,
            1 => self.total = value,
            2..=5 => self.stretch[(index - 2) as usize] = value,
            6 => self.shrink = value,
            7 => self.depth = value,
            _ => {}
        }
    }

    /// 页面是否含**可冲页内容**（tex.web `page_head<>null` 判据）。
    ///
    /// tex.web 的 `page_head` 只在 `append_to_vlist` 加入**盒子/规则**时建立；
    /// 纯胶水（`\vskip`/`\vfill`）、kern、惩罚**不建立** `page_head`。故
    /// `fire_up` 在 `page_head=null` 时**丢弃该页**——这正是 pdfTeX 对
    /// `\vfill\supereject\end`（plain `\bye` 的形态）输出 `No pages of output.`
    /// 的原因，而 NTex 曾冲出一个**纯胶水假页**（corpus `plain/*` 三个 EMPTY）。
    ///
    /// ⚠ 注意本判据**只在「冲页触发点」使用**：`\end` 的 `its_all_over` 路径
    /// 对纯胶水**仍然冲页**（pdfTeX 实测 `\vfill\end` → 1 页）。两条路径的
    /// 差别见 `docs/archive/latex-feasibility.md` 与 `scripts/page-eject-matrix.py`。
    ///
    /// 判据（对齐 tex.web `append_to_vlist` 会建 `page_head` 的节点类型）：
    /// `Box` / `Rule` 算；`Glue` / `Kern`(垂直) / `Penalty` / `Mark` / `Insert` 不算。
    pub fn has_shippable_content(&self) -> bool {
        self.page
            .iter()
            .any(|n| matches!(n, Node::Box(_) | Node::Rule { .. }))
            || self.contents != PageContents::Empty
    }

    /// 页面最后盒子的深度（push_box 的 interline glue 用；tex.web `prev_depth`）。
    pub fn prev_depth(&self) -> i64 {
        self.prev_depth
    }

    /// 页面最后节点是否为盒子/规则（push_box 的 interline glue 用）。
    pub fn last_is_box(&self) -> bool {
        self.last_is_box
    }

    /// 把贡献列表逐节点搬入当前页（tex.web `build_page` 主循环）。
    ///
    /// 增量版：每产出**一页**即返回（M3-5-3 输出例程需要页面产出后暂停，
    /// 让引擎在 token 边界执行例程，再继续处理剩余贡献）。
    /// 返回 `None` 表示贡献耗尽且无页面产出。
    pub fn feed_one(
        &mut self,
        contrib: &mut Vec<Node>,
        params: &Params,
        inserts: &InsertRegs,
        output_defined: bool,
    ) -> Option<BoxNode> {
        // \tracingpages：misc 59（与 ntex-core int_param_index 对齐）
        self.tracing = params.misc[59] > 0;
        if self.tracing && std::env::var("NTEX_DEBUG_TRACINGPAGES").is_ok() {
            eprintln!("[tracingpages] feed_one: tracing={}", self.tracing);
        }
        // 没有输出例程消费时（默认直通路径 / 例程未点火边界），held-over
        // 前缀材料在此回投贡献列表前端，等价于旧实现 fire_up 末尾的 splice。
        if !self.new_page_prefix.is_empty() {
            contrib.splice(0..0, std::mem::take(&mut self.new_page_prefix));
        }
        loop {
            // LaTeX 浮体契约的页构建器侧落点：`\@addtocurcol` 把浮体放上**当前**
            // 页时经 `\@flupdates` 缩小 `\@colroom`，输出例程尾的 `\global\vsize
            // \@colroom` 随之收紧断页目标。真 TeX 靠 `\end@float` 的 -\@Miii(-10003)
            // 强制惩罚触发 `\@specialoutput` 把半成品页 `\unvbox\@holdpg` 退回贡献
            // 列表重建，新目标因此生效；NTex 的 -10003 走既有强制断页臂（页已
            // 成形再退回会在例程里丢材料），故这里在页构建器入口补同一效果：
            // **目标在页中途被收紧 → 半成品页整表退回贡献、按新目标重冻**。
            // 只认收紧（`\vsize\maxdimen` 的「本页不再断」臂与 `\enlargethispage`
            // 的放宽不触发），且只认已冻页（page_contents != empty）——页空时下一次 freeze 自然
            // 取到新值。每轮收紧至多触发一次（退回后 page_contents 回 empty）。
            let vsize = self.live_vsize(params);
            if self.contents != PageContents::Empty && self.goal > vsize {
                contrib.splice(0..0, self.page.drain(..));
                self.start_new_page();
            }
            // 持有盒裁决：NTex 的贡献列表在每次入页后即被抽干，tex.web 的
            // 「空盒入页 → 惩罚照常点火」次序在此不可见，只能扣住空盒等下一个
            // 贡献揭晓身份。`\end@float` 的 -\@Mii(-10002，hmode) 或
            // -\@Miii(-10003，vmode) 是「页已断、
            // `\@holdpg` 待回流」二击标记 → 放回空盒让惩罚在非空页点火；
            // 其余（`\clearpage` 尾 -\@Mi、`\@emptycol` -\@M）→ 按第二十二刀
            // 语义丢弃持有盒，防空空白页不变量不变。
            if !contrib.is_empty() {
                if let Some(held) = self.held_zero_empty.take() {
                    let keep = match contrib.first() {
                        Some(Node::Penalty {
                            penalty: -10002 | -10003,
                        }) => {
                            self.keep_zero_empty = true;
                            true
                        }
                        Some(Node::Penalty { penalty: -10001 }) if output_defined => {
                            self.keep_zero_empty = true;
                            true
                        }
                        // tex.web 空盒入页使页非空：后续**非惩罚**材料（如
                        // `\@maketitle` 的 `\null\vskip 2em` 顶部留空）在真 TeX
                        // 里胶水照常保留——盒不空则页顶胶水不丢。此处放行入页，
                        // 让顶部 `\vskip` 落在盒后（GT：标题基线低 22pt+topskip）。
                        // 其余惩罚（`\clearpage` 尾 -\@Mi、`\@emptycol` -\@M）
                        // 仍按第二十二刀语义丢弃持有盒，防空空白页不变量不变。
                        Some(n) if !matches!(n, Node::Penalty { .. }) => {
                            self.keep_zero_empty = true;
                            self.release_zero_without_topskip = true;
                            true
                        }
                        _ => false,
                    };
                    if keep {
                        contrib.insert(0, held);
                    }
                }
            }
            if contrib.is_empty() {
                return None;
            }
            match self.process(contrib, params, inserts) {
                Outcome::Continue => {}
                Outcome::FireUp => {
                    // fire_up 已把页内剩余节点拼回贡献前端，由调用方继续处理
                    let page = self.fire_up(contrib);
                    if !output_defined && !self.new_page_prefix.is_empty() {
                        // 默认直通路径（无输出例程消费）：held-over insert 前缀
                        // 立即回投贡献前端（排在 fire_up 余料之前，即 tex.web
                        // resume_after_output 的 heldover 先于贡献余料）。否则
                        // 收尾判据（页空 + 贡献无可冲材料）看不见它，末次出页
                        // 后的余量会随提前结束静默丢失。
                        contrib.splice(0..0, std::mem::take(&mut self.new_page_prefix));
                    }
                    return Some(page);
                }
            }
        }
    }

    /// tex.web `@<Initialize the current page, insert the \topskip glue ahead
    /// of p, and goto continue@>`（L19509-19516）：页以 empty/inserts_only 接收
    /// 首个盒或规则时调用。
    ///
    /// - empty → `freeze_page_specs(box_there)`；
    /// - inserts_only → **只置 box_there，不重冻页**（页目标已被 insert 扣减、
    ///   修正胶水的拉伸/收缩账已记）。旧实现把两者都当空页 freeze，insert 页上
    ///   的目标/账目因此被清零、首个盒跳过 topskip 与断点尝试。
    ///
    /// 随后 \topskip 胶水插在盒前，走普通 glue 节点通路：页尾可断
    /// （`precedes_break`，如仅 insert 页尾的 ins 节点）时以**加 topskip 前**
    /// 的页高做一次 pi=0 的断点尝试，再 update_heights 记入胶水。
    ///
    /// 返回 `true` 表示该断点触发 fire_up（触发节点是尚未入页的胶水，调用方
    /// 须让当前盒/规则留在贡献列表前端）。
    fn initialize_page_with_topskip(
        &mut self,
        params: &Params,
        height: i64,
        suppress_topskip: bool,
    ) -> bool {
        if self.contents == PageContents::Empty {
            self.freeze(params, PageContents::BoxThere);
        } else {
            self.contents = PageContents::BoxThere;
        }
        if suppress_topskip {
            return false;
        }
        if self.precedes_break() && self.try_break(0, false) == Some(Outcome::FireUp) {
            return true;
        }
        let w = (params.topskip.width - height).max(0);
        if w > 0 {
            // update_heights（tex.web L19531-19550）+ contribute
            self.total += self.depth + w;
            self.depth = 0;
            self.stretch[params.topskip.stretch_order as usize] += params.topskip.stretch;
            self.shrink += params.topskip.shrink;
            self.page.push(Node::Glue {
                name: None,
                width: w,
                stretch: params.topskip.stretch,
                shrink: params.topskip.shrink,
                stretch_order: params.topskip.stretch_order,
                shrink_order: params.topskip.shrink_order,
            });
            self.last_is_box = false;
        }
        false
    }

    /// 处理贡献列表头节点（tex.web "Move node p to the current page"）。
    ///
    /// 入页/丢弃时从贡献移除；fire_up 时保留在贡献前端。
    fn process(
        &mut self,
        contrib: &mut Vec<Node>,
        params: &Params,
        inserts: &InsertRegs,
    ) -> Outcome {
        // 头节点所有权：**盒子走摘出、不走克隆**。盒臂总是先摘头（入页 / 持有后
        // 丢弃），需要 fire_up 时（`\topskip` 处 p=0 断点触发）再把盒按值放回
        // 贡献前端（tex.web 此时触发节点仍在贡献列表），因此无需克隆；`BoxNode`
        // 的 `children` 是整棵行盒子树，深拷贝是页面装配的热点（段节点流重注入
        // 时每行盒必付一次，M5 阶段六第三刀）。其余节点保留 clone：insert/glue
        // 等臂在 fire_up 时需要头节点仍在贡献列表前端（`try_break` 失败即返回），
        // 且它们无堆负载或本就按值回投，克隆代价可忽略。
        let node = if matches!(contrib.first(), Some(Node::Box(_))) {
            contrib.remove(0)
        } else {
            contrib[0].clone()
        };
        // tex.web build_page updates these *before* deciding whether the
        // contribution enters the page, is discarded, or fires a break.
        self.last_contribution = match &node {
            Node::Glue {
                width,
                stretch,
                shrink,
                stretch_order,
                shrink_order,
                ..
            } => Some(LastContribution::Glue(Glue {
                width: *width,
                stretch: *stretch,
                shrink: *shrink,
                stretch_order: *stretch_order,
                shrink_order: *shrink_order,
            })),
            Node::Kern { width } => Some(LastContribution::Kern(*width)),
            Node::Penalty { penalty } => Some(LastContribution::Penalty(*penalty)),
            _ => None,
        };
        match node {
            Node::Box(b) => {
                // LaTeX `\clearpage` 尾部在强制惩罚前放一个 `\vbox{}`；`\end@float`
                // 尾部放 `\vbox{}\penalty\@floatpenalty`（水平模式 -10002，
                // 垂直模式 -10003）。真 TeX 不区分两者：空盒
                // 入页使页非空（tex.web 盒分支无条件 `page_contents:=box_there`），
                // 其后的强制惩罚照常点火——`\clearpage` 由 `\@doclearpage` 例程吞页
                // 防空白，`\end@float` 靠这记二次点火做 `\unvbox\@holdpg` 回流。
                //
                // NTex 无例程语境下第二十二刀（675b50a）把空页零盒丢弃以压
                // `\clearpage` 空白页。但若空盒被丢，浮体二击惩罚落在空页被 tex.web
                // L19502 丢惩罚规则吞掉 → 二击永不发生 → `\@specialoutput` 存入
                // `\@holdpg` 的整页内容永久滞留 = 浮体之前的已排版段落整段蒸发
                // （transformer-standalone Figure 1 起丢半篇、少 ~8000 字形）。
                // 故这里**持有待裁决**：扣住空盒，feed_one 下一贡献揭晓身份——
                // -10002/-10003 → 放行入页（二击成立）；其余 → 丢弃（原语义）。
                // `eject_one_page` 自造的 `\hbox to \hsize{}` 有宽度，不走此臂，
                // M5 防空页死循环不变量不变。
                if self.contents == PageContents::Empty
                    && b.is_zero_empty()
                    && !std::mem::take(&mut self.keep_zero_empty)
                {
                    self.held_zero_empty = Some(Node::Box(b));
                    return Outcome::Continue;
                }
                let suppress_topskip =
                    b.is_zero_empty() && std::mem::take(&mut self.release_zero_without_topskip);
                if self.contents < PageContents::BoxThere
                    && self.initialize_page_with_topskip(params, b.height, suppress_topskip)
                {
                    // topskip 胶水处的 p=0 断点触发 fire_up：盒尚未入页，放回
                    // 贡献前端由 fire_up 切分（tex.web 此时胶水亦留在贡献列表
                    // 前端，新页上是空页→被回收，故不回投胶水）。
                    contrib.insert(0, Node::Box(b));
                    return Outcome::FireUp;
                }
                self.page.push(Node::Box(b));
                self.add_box_dims();
                self.last_is_box = true;
                Outcome::Continue
            }
            Node::Rule {
                width,
                height,
                depth,
            } => {
                self.insert_seen = true;
                if self.contents < PageContents::BoxThere
                    && self.initialize_page_with_topskip(params, height, false)
                {
                    return Outcome::FireUp;
                }
                contrib.remove(0);
                self.page.push(Node::Rule {
                    width,
                    height,
                    depth,
                });
                self.add_box_dims();
                self.last_is_box = true;
                Outcome::Continue
            }
            Node::Glue {
                name,
                width,
                stretch,
                shrink,
                stretch_order,
                shrink_order,
            } => {
                // 空页/仅 insert 页上的胶水直接丢弃（tex.web L19495 `page_contents<box_there`）
                if self.contents < PageContents::BoxThere {
                    contrib.remove(0);
                    return Outcome::Continue;
                }
                // 胶水是断点 iff 前驱节点 precedes_break（tex.web：type < math_node，
                // 含盒子/规则/胶水/kern——非 penalty/mark/insert 即可断）
                if self.precedes_break() && self.try_break(0, false) == Some(Outcome::FireUp) {
                    return Outcome::FireUp;
                }
                contrib.remove(0);
                self.page.push(Node::Glue {
                    name,
                    width,
                    stretch,
                    shrink,
                    stretch_order,
                    shrink_order,
                });
                // INITEX 的零页高构造期沿用旧行为：TRIP 在设置 \vsize 前
                // 就产生带名行间胶水；将它计入 0pt 目标会提前多次 shipout。
                // 有正页高时，所有胶水都必须参与 page_total。
                if name.is_some() && self.goal == 0 {
                    return Outcome::Continue;
                }
                // update_heights（tex.web §550）
                self.total += self.depth + width;
                self.depth = 0;
                self.stretch[stretch_order as usize] += stretch;
                self.shrink += shrink;
                self.last_is_box = false;
                Outcome::Continue
            }
            Node::Kern { width } => {
                if self.contents < PageContents::BoxThere {
                    contrib.remove(0);
                    return Outcome::Continue;
                }
                // kern 仅在后继为胶水时才是断点（tex.web §498，需前瞻贡献）
                let followed_by_glue = matches!(contrib.get(1), Some(Node::Glue { .. }));
                if followed_by_glue && self.try_break(0, false) == Some(Outcome::FireUp) {
                    return Outcome::FireUp;
                }
                contrib.remove(0);
                self.page.push(Node::Kern { width });
                self.total += self.depth + width;
                self.depth = 0;
                self.last_is_box = false;
                Outcome::Continue
            }
            Node::Penalty { penalty } => {
                if self.contents < PageContents::BoxThere {
                    contrib.remove(0);
                    return Outcome::Continue;
                }
                // p=0 惩罚按**非惩罚断点**记账（at_penalty=false →
                // \outputpenalty 记 inf_penalty）：tex.web 只在惩罚和 <>0 时插
                // 行间惩罚节点（@<Append a penalty node, if a nonzero penalty is
                // appropriate@> 的 `if pen<>0`），真 TeX 行间自然断点落在
                // interline 胶水上、\outputpenalty:=inf_penalty(10000)。
                // NTex 段落器无条件插 p=0 节点（节点形态被列表测试钉住），断点
                // 成本与位置不受 at_penalty 影响（b+0 与胶水断点同值），只此
                // 一处对齐 TinyTeX 对拍的可观测值。
                let at_penalty = penalty != 0;
                if penalty < INF_PENALTY
                    && self.try_break(penalty, at_penalty) == Some(Outcome::FireUp)
                {
                    return Outcome::FireUp;
                }
                contrib.remove(0);
                self.page.push(Node::Penalty { penalty });
                Outcome::Continue
            }
            Node::Ins {
                class,
                ref body,
                split_top_skip,
                float_cost,
                split_max_depth,
                ..
            } => {
                if self.contents == PageContents::Empty {
                    self.freeze(params, PageContents::InsertsOnly);
                }
                // tex.web: the first insertion of each class contributes its
                // correction glue before the fit/split decision, including
                // when the insertion must be split.
                if self.insert_skips_seen.insert(class) {
                    let correction = inserts.skips().get(class).copied().unwrap_or(Glue::ZERO);
                    self.goal = self.goal.saturating_sub(correction.width);
                    self.stretch[correction.stretch_order as usize] += correction.stretch;
                    self.shrink += correction.shrink;
                }
                let body_height = body.height + body.depth;
                let already = *self.insert_heights.get(&class).unwrap_or(&0);
                let max_for_class = inserts.dimens().get(class).copied().unwrap_or(0);
                let accepted_height = if max_for_class > 0 {
                    body_height.min((max_for_class - already).max(0))
                } else {
                    body_height
                };
                let mut debit = accepted_height;
                let factor = inserts.counts().get(class).copied().unwrap_or(1000);
                if factor > 0 {
                    debit = debit.saturating_mul(factor) / 1000;
                }
                // tex.web L19605-19621（build_page 的 ins_node 臂）：
                // h = count 加权的 insert 体高（L19615 x_over_n(height,1000)*count，
                // count≤0 → h≤0 → 必 fits）。装得下（h<=delta 且 dimen(n) 不超）
                // → page_goal−=h 照常吸收；装不下 → split 臂（L19621-19679）。
                // 注意 split 臂**不依赖既有最佳断点**（此前 best.is_some() 门控是
                // 私设语义：fire_up 后 best 清 None，新页上的 insert 永远走不进
                // split → 退化钳制接受 → GT 的 g=-99 负目标页与立断链全部消失）。
                let delta = self
                    .goal
                    .saturating_sub(self.total + self.depth)
                    .saturating_add(self.shrink);
                // count≤0（\count n 非正）：h=x_over_n*count≤0 → fits 恒真，
                // page_goal 不减（h≤0 臂）；w:=max_dimen（split 臂不会走到）。
                let h = if factor <= 0 {
                    0
                } else if factor != 1000 {
                    body_height.saturating_mul(factor) / 1000
                } else {
                    body_height
                };
                let dimen_ok = max_for_class == 0 || already + body_height <= max_for_class;
                let fits = (h <= 0 || h <= delta) && dimen_ok;
                if !fits {
                    if self.split_up_classes.contains(&class) {
                        // L19606：split_up 后同类再溢出 → float_cost 计账，照常 contribute。
                        self.insert_penalties = self.insert_penalties.saturating_add(float_cost);
                        contrib.remove(0);
                        self.page.push(node);
                        self.last_is_box = false;
                        return Outcome::Continue;
                    }
                    // L19658-19679：vert_break 在 insert 体 vlist 内找最优断点
                    // （目标 h=可用高，d=splitmaxdepth）。q=penalty → 记账；q=null
                    //（无可断点）→ eject_penalty。best_height_plus_depth 换算回
                    // 页目标扣除（count≠1000 时 x_over_n 反加权）。
                    let avail = self.goal.saturating_sub(self.total + self.depth);
                    let mut w = if factor > 0 && factor != 1000 {
                        avail.saturating_mul(1000) / factor
                    } else {
                        avail
                    };
                    let w_cap = max_for_class.saturating_sub(already);
                    if w > w_cap {
                        w = w_cap;
                    }
                    let split = vert_break(body, w, split_max_depth);
                    let split_pen = split.penalty;
                    let taken = split.taken;
                    if self.tracing {
                        let p_str = match split_pen {
                            Some(pen) => format!("{}", pen),
                            None => format!("{}", EJECT_PENALTY),
                        };
                        self.trace_buf.push_str(&format!(
                            "% split{} to {},{} p={}\n",
                            class,
                            ntex_core::register::format_dimen(w),
                            ntex_core::register::format_dimen(taken),
                            p_str
                        ));
                    }
                    let taken_debit = if factor > 0 && factor != 1000 {
                        taken.saturating_mul(factor) / 1000
                    } else {
                        taken
                    };
                    // page_goal 扣除本次 split 吸收的量（L19673）。sub 把后续断点
                    // 的 badness 算到负目标上（b=awful → c=awful → 立断链）。
                    self.goal = self.goal.saturating_sub(taken_debit);
                    match split_pen {
                        Some(pen) => {
                            self.insert_penalties = self.insert_penalties.saturating_add(pen);
                        }
                        None => {
                            self.insert_penalties =
                                self.insert_penalties.saturating_add(EJECT_PENALTY);
                        }
                    }
                    self.split_up_classes.insert(class);
                    self.insert_heights.insert(class, already + taken);
                    // `vert_break` 的返回点 q 是**余量的起点**：q 本身是断点
                    // 节点，不能进入本页的 box<class>（tex.web fire_up 会先把
                    // q 以前的链接入盒，再以 prune_page_top(q) 构造 holdover）。
                    // 旧代码只返回高度/罚分，整段 body 被 `insert_accumulate`
                    // 无条件搬入 box<class>，于是 split 后材料泄进 shipped tree。
                    let accepted = BoxNode::new_vbox(body.children[..split.cut].to_vec());
                    let accepted_node = Node::Ins {
                        class,
                        body: accepted,
                        split_top_skip,
                        split_max_depth,
                        float_cost,
                    };
                    let mut remainder = body.children[split.cut..].to_vec();
                    // tex.web `prune_page_top(q)`（L18869-18886）：余量侧删 glue/
                    // kern/penalty、跳过 whatsit/mark/ins，在首个 box/rule 前补
                    // split_top_skip——与 `\vsplit` 的 `prune_vsplit_top` 同一台
                    // 机器，两处必须同口径。
                    prune_vsplit_top(&mut remainder, split_top_skip);
                    contrib.remove(0);
                    if params.misc[50] > 0 {
                        // fire_up leaves the original insertion node in
                        // box255 while \holdinginserts is positive.
                        self.page.push(node);
                    } else {
                        self.page.push(accepted_node);
                    }
                    // tex.web 的 hold_head 生命周期跨越本次 fire_up：不可马上
                    // 塞回 contribution，否则 split_up 同类快路径会在**本页**把
                    // remainder 整段接纳。没有 remainder 时 q=null，不造空 insert。
                    if !remainder.is_empty() && params.misc[50] <= 0 {
                        self.held_over_inserts.push(Node::Ins {
                            class,
                            body: BoxNode::new_vbox(remainder),
                            split_top_skip,
                            split_max_depth,
                            float_cost,
                        });
                    }
                    self.last_is_box = false;
                    return Outcome::Continue;
                }
                if accepted_height > 0 {
                    self.goal = self.goal.saturating_sub(debit);
                    self.insert_heights.insert(class, already + accepted_height);
                }
                contrib.remove(0);
                self.page.push(node);
                self.last_is_box = false;
                Outcome::Continue
            }
            Node::Adjust { body } => {
                contrib.remove(0);
                contrib.splice(0..0, std::rc::Rc::unwrap_or_clone(body.children));
                Outcome::Continue
            }
            // mark/leaders 等：直接入页（不参与断点与测量）
            _ => {
                contrib.remove(0);
                self.page.push(node);
                Outcome::Continue
            }
        }
    }

    /// 盒子/规则入页后的测量（tex.web §518-519）：吸收前盒深度，更新本盒深度。
    /// `prev_depth`：盒子记录其深度、规则抑制（tex.web `append_to_vlist` §326）。
    fn add_box_dims(&mut self) {
        let (height, depth) = match self.page.last().expect("刚入页") {
            Node::Box(b) => (b.height, b.depth),
            Node::Rule { height, depth, .. } => (*height, *depth),
            _ => unreachable!("add_box_dims 只用于盒子/规则"),
        };
        self.total += self.depth + height;
        self.depth = depth;
        self.clamp_depth();
        match self.page.last().expect("刚入页") {
            Node::Box(b) => self.prev_depth = b.depth,
            Node::Rule { .. } => self.prev_depth = IGNORE_DEPTH,
            _ => unreachable!(),
        }
    }

    /// `\maxdepth` 钳制（tex.web §524-529）：超出的深度移到页高测量上。
    fn clamp_depth(&mut self) {
        if self.depth > self.max_depth {
            self.total += self.depth - self.max_depth;
            self.depth = self.max_depth;
        }
    }

    /// tex.web `precedes_break`（L3109）：`type(#)<math_node` —— 盒/规则/ins/
    /// mark/adjust/disc/whatsit（type 0-8）后可断；glue(10)/kern(11)/math(9)/
    /// penalty(12) 后不可断（连续 glue 只有贴着盒/ins 等的第一个是断点）。
    /// 注意：`\topskip` 胶水是唯一例外——页首盒/规则入页时由
    /// [`Self::initialize_page_with_topskip`] 以**加 topskip 前**的页高显式做
    /// 一次 pi=0 断点尝试（tex.web L19512-19516），其余 topskip 节点本身不参与
    /// `precedes_break`。
    fn precedes_break(&self) -> bool {
        matches!(
            self.page.last(),
            Some(
                Node::Box(_)
                    | Node::Rule { .. }
                    | Node::Ins { .. }
                    | Node::Mark { .. }
                    | Node::Adjust { .. }
                    | Node::Discretionary { .. }
                    | Node::Whatsit { .. }
            )
        )
    }

    /// 计算当前页 badness（tex.web §593-599，不含触发节点自身；C3：与折行共享实现）。
    fn badness_now(&self) -> i64 {
        if self.total < self.goal {
            if self.stretch[1] != 0 || self.stretch[2] != 0 || self.stretch[3] != 0 {
                0
            } else {
                crate::linebreak::badness(self.goal - self.total, self.stretch[0]) as i64
            }
        } else if self.total - self.goal > self.shrink {
            AWFUL_BAD
        } else {
            crate::linebreak::badness(self.total - self.goal, self.shrink) as i64
        }
    }

    /// 尝试在触发节点处断页（tex.web §552-577）：
    /// 计算 badness 与成本 `c`，更新最佳断点；`c=awful` 或强制断点 → fire_up。
    /// `at_penalty`：断点是否惩罚节点（`\outputpenalty` 的取值依据，见
    /// [`Self::output_break_penalty`]；胶水/kern 断点为 false）。
    fn try_break(&mut self, pi: i64, at_penalty: bool) -> Option<Outcome> {
        let b = self.badness_now();
        // tex.web L19561-19562：成本 = b+pi+insert_penalties 三项目和，且
        // insert_penalties>=10000 时强制 awful_bad（split 后的页立即可断）。
        let mut c = if b < AWFUL_BAD {
            if pi <= EJECT_PENALTY {
                pi
            } else if b < INF_BAD {
                b + pi + self.insert_penalties
            } else {
                DEPLORABLE
            }
        } else {
            b
        };
        if self.insert_penalties >= 10_000 {
            c = AWFUL_BAD;
        }
        // \tracingpages：每次断点尝试输出成本行（tex.web `Display the page break cost`）
        if self.tracing {
            self.trace_buf.push_str(&self.trace_break_line(pi, b, c));
        }
        if c <= self.best_cost {
            // 触发节点尚未入页：断点位置 = 页末端
            self.best = Some(self.page.len());
            self.best_penalty = if at_penalty { Some(pi) } else { None };
            self.best_size = self.goal;
            self.best_cost = c;
        }
        if pi > EJECT_PENALTY && c <= self.best_non_eject_cost {
            self.best_non_eject = Some(self.page.len());
            self.best_non_eject_penalty = if at_penalty { Some(pi) } else { None };
            self.best_non_eject_size = self.goal;
            self.best_non_eject_cost = c;
        }
        if c == AWFUL_BAD || pi <= EJECT_PENALTY {
            Some(Outcome::FireUp)
        } else {
            None
        }
    }

    /// 断点成本追踪行（tex.web §588）：`% t=<totals> g=<goal> b=<b> p=<pi> c=<c>#`。
    /// `b`/`c` 为 awful 显示 `*`；`#` 仅当该断点成为新最佳（c <= best_cost）。
    fn trace_break_line(&self, pi: i64, b: i64, c: i64) -> String {
        let b_str = if b == AWFUL_BAD {
            "*".to_string()
        } else {
            b.to_string()
        };
        let c_str = if c == AWFUL_BAD {
            "*".to_string()
        } else {
            c.to_string()
        };
        let mut s = format!(
            "% t={} g={} b={} p={} c={}",
            self.print_totals(),
            ntex_core::register::format_dimen(self.goal),
            b_str,
            pi,
            c_str,
        );
        if c <= self.best_cost {
            s.push('#');
        }
        s.push('\n');
        s
    }

    /// `print_totals`（tex.web §19273）：自然高度 + 各阶拉伸（plus）+ 收缩（minus）。
    fn print_totals(&self) -> String {
        let mut s = ntex_core::register::format_dimen(self.total);
        for (order, suffix) in [(0, ""), (1, "fil"), (2, "fill"), (3, "filll")] {
            let v = self.stretch[order];
            if v != 0 {
                s.push_str(&format!(
                    " plus {}{}",
                    ntex_core::register::format_dimen(v),
                    suffix
                ));
            }
        }
        if self.shrink != 0 {
            s.push_str(&format!(
                " minus {}",
                ntex_core::register::format_dimen(self.shrink)
            ));
        }
        s
    }

    /// 取走本次 feed 的追踪输出（调用方写转录）。
    pub fn take_trace(&mut self) -> Option<String> {
        if self.trace_buf.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.trace_buf))
        }
    }

    /// 取走 `fire_up` 为**队首页面**写定的 `\outputpenalty` 值（tex.web
    /// `@<Set the value of |output_penalty|@>`）：最佳断点是惩罚节点 → 其惩罚值
    /// （如 `\newpage` 的 -10000、`\clearpage` 的 -10001、`\supereject` 的
    /// -20000）；胶水/kern 断点（页满自然断）与无记录 → `inf_penalty`(10000)。
    pub fn take_front_output_penalty(&mut self) -> Option<i64> {
        let out = self.fired_penalties.pop_front().or(self.last_fired_penalty);
        self.output_insert_penalties = self.fired_insert_penalties.pop_front();
        out
    }

    pub fn insert_seen(&self) -> bool {
        self.insert_seen
    }

    /// 弹出队首页的断点惩罚——**只在例程真消费了该页之后**（[`Self::front_output_penalty`]
    /// 是窥视语义）。真 TeX 中例程不 ship box255 时 `\outputpenalty` 保持、同页重试；
    /// 「注入即弹」会让不消费的例程（TRIP L107 例程）把队列错位一格。
    pub fn pop_fired_penalty(&mut self) {
        self.fired_penalties.pop_front();
    }

    /// 断点惩罚队列是否已空（消费弹出循环的边界保护）。
    pub fn fired_penalties_empty(&self) -> bool {
        self.fired_penalties.is_empty()
    }

    /// 清空未消费的断点惩罚队列（页队列被丢弃/直通 shipout 时同步，防陈旧值
    /// 错位到后续页面）。
    pub fn clear_fired_penalties(&mut self) {
        self.fired_penalties.clear();
        self.fired_insert_penalties.clear();
        self.output_insert_penalties = None;
    }

    /// 页面构建器当前的 `\insertpenalties` 只读值。
    pub fn insert_penalties(&self) -> i64 {
        self.output_insert_penalties
            .or_else(|| self.fired_insert_penalties.front().copied())
            .unwrap_or(self.insert_penalties)
    }

    /// 断页判定输入指纹（复用闸用，只读）：`(goal, stretch[4], shrink, depth)`。
    ///
    /// 段内断页点取决于这些量：页目标在页首按 `\vsize` 冻结，随后改 `\vsize`
    /// 并恢复成旧值时目标仍可能不同；拉伸/收缩/深度参与 badness 与是否冲页。
    /// 断页会重置 `last_contribution`/`prev_depth`，段内随后的 `\lastskip` 等
    /// 读取值随之变化——入口只记 `page_total` 不足以判等。
    pub fn break_metrics(&self) -> (i64, [i64; 4], i64, i64) {
        (self.goal, self.stretch, self.shrink, self.depth)
    }

    /// insert 处理状态指纹（复用闸用，只读）：`(insert_seen, hold-over 数)`。
    /// hold-over 的 insert 会在后续贡献到达时重试拆分，影响页断点落位。
    pub fn insert_state(&self) -> (bool, usize) {
        (
            self.insert_seen,
            self.held_over_inserts.len() + self.new_page_prefix.len(),
        )
    }

    /// 取走 fire_up 留给新页的 held-over 前缀材料（tex.web resume_after_output
    /// 把 heldover insertions 置于例程回投列表之前）。输出例程闭组时调用。
    pub fn take_new_page_prefix(&mut self) -> Vec<Node> {
        std::mem::take(&mut self.new_page_prefix)
    }

    /// 累计页重置次数（复用闸用，只读）。
    pub fn page_resets(&self) -> u64 {
        self.page_resets
    }

    /// `fire_up`（tex.web §709+）：按最佳断点打包页面、余下退回贡献、重置页面。
    fn fire_up(&mut self, contrib: &mut Vec<Node>) -> BoxNode {
        // tex.web fire_up 入口：先写 \outputpenalty（最佳断点的惩罚值），再打包
        // 页面并 start_new_page（后者会重置断点记录，故必须在此捕获）。
        // 惩罚与 pending_pages 恒 1:1 入队；弹出由例程的消费事实驱动
        // （[`crate::typeset::sink`] 的 output_break_penalty：消费几页弹几个）。
        // 真 TeX 中「同步消费、每次 fire_up 覆写」，但 NTex 的贡献列表在入页后
        // 即被抽干，例程运行期间断页照常产出排队（\@doclearpage 尾的
        // \vbox{}\clearpage 递归）——覆写会让队首页拿到队尾页的惩罚。
        let fired = self.best_penalty.unwrap_or(INF_PENALTY);
        self.last_fired_penalty = Some(fired);
        self.fired_penalties.push_back(fired);
        // tex.web L19752：fire_up 打包时 insert_penalties:=0（「只数本次打包中
        // hold-over 的 insert」）——vert_break 的 split 罚在 build_page 期累积、
        // 打包前被清零，例程读到的 \insertpenalties 从 0 起算（GT gtc 实测
        // INS=[0] 全页）。快照 0 而非累积值，随后照 L19752 复位。
        self.fired_insert_penalties.push_back(0);
        self.insert_penalties = 0;
        let cut = self.best.unwrap_or(self.page.len());
        // tex.web L19737-19741（`@<Set the value of |output_penalty|@>`，在打包
        // 页面之前执行）：若最佳断点 `best_page_break` 是惩罚节点，则
        // `\outputpenalty` 记其原值，同时把**该节点自身**的 penalty 改为
        // `inf_penalty`（`penalty(best_page_break):=inf_penalty`）。
        // NTex 的 try_break 在当前触发节点入页之前执行，因此断点分两种形态：
        // ①此前已入页的节点（best 下标 < page.len()）——由下方 drain 从余量
        //   中剥离，不会回到贡献列表；
        // ②就是本次触发节点（尚未入页，best == page.len()）——仍停在
        //   `contrib[0]`，必须就地改写，否则原值（如强制断页的 -30000）会在
        //   新页上再次点火，输出例程反复输出同一页 →
        //   `Output loop---100 consecutive dead cycles`。
        // 归属判据必须是**下标恒等**（best == page.len()），不能按 penalty
        // 值匹配：值匹配会在「断点是页内最后一节点（余料为空）」时误改紧随
        // 其后的强制惩罚（footnote-multipage 回归实锤：-10001 被改成 10000
        // → `Output routine didn't use all of \box255`）。
        let pending_penalty_break =
            self.best_penalty.is_some() && self.best == Some(self.page.len());
        let resume = self.resume_after_break(cut);
        let page = self.package(cut);
        // 余下节点拼回贡献列表前端（触发节点之前）。若最佳断点来自此前
        // 已压入 page 的 glue/kern/penalty，该断点节点本身已经被 TeX 的
        // page builder 消费，不能在 insert 重试时再次作为下一页贡献处理。
        // `package` 已把 `page[0..cut]` 的所有权搬进 box255（无深拷贝），故
        // 此处页内下标整体左移 `cut`：`resume - cut` ∈ {0,1}。
        let remainder: Vec<Node> = self.page.drain((resume - cut)..).collect();
        if pending_penalty_break {
            if let Some(Node::Penalty { penalty }) = contrib.first_mut() {
                *penalty = INF_PENALTY;
            }
        }
        contrib.splice(0..0, remainder);
        self.start_new_page();
        // tex.web 在 start_new_page 后把 hold_head 接回 page_head；这里等价为
        // 新页的前缀材料（[`Self::new_page_prefix`]），顺序在触发断点及原有
        // 剩余材料之前。不直接回投贡献列表：输出例程闭组时要把它排在例程
        // 回投材料之前（tex.web resume_after_output 的三段序）。
        if !self.held_over_inserts.is_empty() {
            self.new_page_prefix
                .splice(0..0, std::mem::take(&mut self.held_over_inserts));
        }
        page
    }

    fn resume_after_break(&self, cut: usize) -> usize {
        let Some(node) = self.page.get(cut) else {
            return cut;
        };
        let is_break_node = match (self.best_penalty, node) {
            (Some(pi), Node::Penalty { penalty }) => *penalty == pi,
            (None, Node::Glue { .. } | Node::Kern { .. } | Node::Penalty { penalty: 0 }) => true,
            _ => false,
        };
        cut + usize::from(is_break_node)
    }

    /// `vpackage(link(page_head), best_size, exactly, max_depth)`（tex.web §161-184）：
    /// tex.web 把 glue_set（sign/order/ratio）**存在盒上**、节点宽度一律保持自然值
    /// ——烘焙会使比值经 `\unvbox\@cclv` 残留：LaTeX `\@makecol` 把 box255 拆进
    /// `\vbox to\@colht` 重打包时，parskip 等有限拉伸胶已被页构建器预胀（段间距
    /// 按页放大的真根因），而真 TeX 的重打包从自然宽度重新结算（`\@textbottom`
    /// 的 .0001fil 吃掉全部余量）。NTex 盒上无 glue_set 字段，竖直列表渲染从顶
    /// 累加自然宽度、`(height−自然高)` 落在页尾——正是真 TeX 例程重打包后尾 fil
    /// 吸收余量的几何（\raggedbottom），故这里只定高度/深度/宽度，不动子节点。
    fn package(&mut self, cut: usize) -> BoxNode {
        // 维度统计须在 drain 前完成（drain 后页内节点已归盒）。
        let mut d = 0i64;
        for c in &self.page[0..cut] {
            match c {
                Node::Box(b) => {
                    d = b.depth;
                }
                Node::Rule { depth, .. } => {
                    d = *depth;
                }
                Node::Glue { .. } | Node::Kern { .. } => {
                    d = 0;
                }
                Node::Leaders { inner, .. } => {
                    d = inner.dimensions().depth;
                }
                Node::Char { .. }
                | Node::Ligature { .. }
                | Node::Penalty { .. }
                | Node::Discretionary { .. }
                | Node::Direction { .. }
                | Node::Mark { .. }
                | Node::Ins { .. }
                | Node::Adjust { .. }
                | Node::Whatsit { .. }
                | Node::MathOn { .. }
                | Node::MathOff { .. } => {}
            }
        }
        // tex.web fire_up：box(255):=vpackage(page_head,...)——页盒宽度与
        // vpack 同一口径（box/rule/leaders 计宽；竖直 glue/kern 只推进高度）。
        let width = vlist_width(&self.page[0..cut]);
        let d = if d > self.max_depth {
            self.max_depth
        } else {
            d
        };
        BoxNode {
            kind: BoxKind::VBox,
            width,
            height: self.best_size,
            depth: d,
            shift: 0,
            // 页前 `cut` 个贡献的所有权直接移入 box255（`drain`），不再 `to_vec()`
            // 深拷贝——每页一次全量深拷贝曾是页面装配的主要开销（M5 阶段六第三刀）；
            // `children` 现在是 `Rc<Vec<Node>>`，行盒内容可跨页共享（第三十刀）。
            children: std::rc::Rc::new(self.page.drain(..cut).collect()),
        }
    }

    /// `freeze_page_specs(s)`（tex.web §519）：从 empty 冻结页规格。
    /// `contents` 写明冻结到哪个状态（`box_there` 或 `inserts_only`）。
    fn freeze(&mut self, params: &Params, contents: PageContents) {
        self.contents = contents;
        self.goal = self.live_vsize(params);
        self.max_depth = params.maxdepth;
        self.depth = 0;
        self.total = 0;
        self.stretch = [0; 4];
        self.shrink = 0;
        self.best = None;
        self.best_penalty = None;
        self.best_non_eject = None;
        self.best_non_eject_penalty = None;
        self.best_non_eject_cost = AWFUL_BAD;
        self.best_non_eject_size = 0;
        self.best_cost = AWFUL_BAD;
        self.best_size = self.goal;
        self.last_is_box = false;
        self.prev_depth = IGNORE_DEPTH;
        self.insert_heights.clear();
        self.insert_skips_seen.clear();
        self.insert_penalties = 0;
        self.split_up_classes.clear();
        // \tracingpages：freeze 时输出目标行（tex.web freeze_page_specs）
        if self.tracing {
            self.trace_buf.push_str(&format!(
                "%% goal height={}, max depth={}\n",
                ntex_core::register::format_dimen(self.goal),
                ntex_core::register::format_dimen(self.max_depth)
            ));
        }
    }

    /// `@<Start a new current page@>`（tex.web §373-376）。
    fn start_new_page(&mut self) {
        self.page_resets = self.page_resets.saturating_add(1);
        self.page.clear();
        self.last_contribution = None;
        self.contents = PageContents::Empty;
        self.depth = 0;
        self.max_depth = 0;
        self.total = 0;
        self.stretch = [0; 4];
        self.shrink = 0;
        self.best = None;
        self.best_penalty = None;
        self.best_non_eject = None;
        self.best_non_eject_penalty = None;
        self.best_non_eject_cost = AWFUL_BAD;
        self.best_non_eject_size = 0;
        self.best_cost = AWFUL_BAD;
        self.best_size = 0;
        self.last_is_box = false;
        self.prev_depth = IGNORE_DEPTH;
        self.insert_heights.clear();
        self.insert_skips_seen.clear();
        self.insert_penalties = 0;
        self.split_up_classes.clear();
    }
}

#[cfg(test)]
mod named_glue_tests {
    use super::*;

    #[test]
    fn named_interline_glue_counts_toward_page_goal() {
        let params = Params {
            vsize: 35,
            topskip: Glue::ZERO,
            ..Params::default()
        };
        let line = || {
            Node::Box(BoxNode {
                kind: BoxKind::HBox,
                width: 10,
                height: 10,
                depth: 0,
                shift: 0,
                children: std::rc::Rc::new(vec![]),
            })
        };
        let baseline = || Node::Glue {
            name: Some("baselineskip"),
            width: 5,
            stretch: 0,
            shrink: 0,
            stretch_order: 0,
            shrink_order: 0,
        };
        let mut contrib = vec![
            line(),
            baseline(),
            line(),
            baseline(),
            line(),
            baseline(),
            line(),
        ];
        let mut builder = PageBuilder::new();
        let page = builder
            .feed_one(&mut contrib, &params, &InsertRegs::default(), false)
            .expect("the third line must force a page break");
        assert_eq!(page.height, 35);
        assert_eq!(
            page.children
                .iter()
                .filter(|n| matches!(n, Node::Box(_)))
                .count(),
            2
        );
    }
}

/// M5 阶段六（检查点捕获成本）：InsertRegs 三根 32768 槽向量改 `Rc` 写时
/// 复制的语义锁（独立 mod——与 `named_glue_tests` 无语义关联）。
#[cfg(test)]
mod insert_regs_tests {
    use super::*;

    /// 检查点快照（`LayoutBoundary` 捕获 = NodeBuilder 整份克隆）不再随边界
    /// 深拷贝三根向量；写侧 `Rc::make_mut` 仅在快照仍持旧副本时才深拷贝一次，
    /// 随后唯一持有、连续写零拷贝。
    ///
    /// 回归锁四点：
    /// ① 同值写是 no-op（不触发深拷贝——`strong_count` 保持共享，三根全锁）；
    /// ② 快照共享期间写 = 深拷贝一次，快照读旧值、活体读新值（CoW 语义）；
    /// ③ 分离后唯一持有写不复制（此后同段连续写零拷贝的净收益前提）；
    /// ④ 越界写静默忽略 + `from_parts` 恢复路径可写可读。
    #[test]
    fn insert_regs_cow_semantics() {
        let mut regs = InsertRegs::default();
        let snap = regs.clone(); // 模拟检查点捕获（共享同一副本）
        assert_eq!(std::rc::Rc::strong_count(&regs.counts), 2);

        // ① 同值写 no-op：仍共享（三根全锁）。
        regs.set_count(5, 0);
        regs.set_dimen(7, 0);
        regs.set_skip(9, Glue::ZERO);
        assert_eq!(std::rc::Rc::strong_count(&regs.counts), 2);
        assert_eq!(std::rc::Rc::strong_count(&regs.dimens), 2);
        assert_eq!(std::rc::Rc::strong_count(&regs.skips), 2);

        // ② 快照共享期间异值写：CoW——快照持旧值，活体持新值，各独一份。
        regs.set_count(5, 2026);
        regs.set_dimen(7, 4096);
        regs.set_skip(
            9,
            Glue {
                width: 100,
                ..Glue::ZERO
            },
        );
        assert_eq!(regs.counts()[5], 2026);
        assert_eq!(snap.counts()[5], 0, "检查点快照必须持旧值");
        assert_eq!(regs.dimens()[7], 4096);
        assert_eq!(snap.dimens()[7], 0);
        assert_eq!(regs.skips()[9].width, 100);
        assert_eq!(snap.skips()[9].width, 0);
        // 活体此后唯一持有（后续写零深拷贝）。
        assert_eq!(std::rc::Rc::strong_count(&regs.counts), 1);
        assert_eq!(std::rc::Rc::strong_count(&regs.dimens), 1);
        assert_eq!(std::rc::Rc::strong_count(&regs.skips), 1);

        // ③ 唯一持有后异值写：直接改写，不影响已分离的快照。
        regs.set_count(5, 2027);
        assert_eq!(regs.counts()[5], 2027);
        assert_eq!(snap.counts()[5], 0);

        // ④ 越界写静默忽略（与旧 `get_mut` 守卫语义一致）。
        regs.set_count(REGISTER_COUNT, 1);
        regs.set_dimen(REGISTER_COUNT + 1, 1);
        regs.set_skip(REGISTER_COUNT + 2, Glue::ZERO);
        // 在界值不受越界写影响（仍是 ②③ 写入的值）。
        assert_eq!(regs.counts()[5], 2027);
        assert_eq!(regs.dimens()[7], 4096);
        assert_eq!(regs.skips()[9].width, 100);

        // ⑤ from_parts（fmt 快照恢复路径）仍全量可写可读。
        let mut r2 = InsertRegs::from_parts(
            vec![1; REGISTER_COUNT],
            vec![2; REGISTER_COUNT],
            vec![
                Glue {
                    width: 3,
                    ..Glue::ZERO
                };
                REGISTER_COUNT
            ],
        );
        assert_eq!(r2.counts()[REGISTER_COUNT - 1], 1);
        r2.set_count(0, 9);
        assert_eq!(r2.counts()[0], 9);

        // ⑥ 归因比较（第二十五刀）：类集合外差异忽略；集合内三类任一不同即不等。
        let mut a = InsertRegs::default();
        let b = a.clone();
        let mut classes = std::collections::HashSet::new();
        assert!(a.equals_on(&b, &classes), "空集合恒等");
        a.set_count(10, 3);
        assert!(a.equals_on(&b, &classes), "空集合忽略差异");
        classes.insert(11);
        assert!(a.equals_on(&b, &classes), "无关类 11 相等");
        classes.insert(10);
        assert!(!a.equals_on(&b, &classes), "相关类 10 Count 差异必须不等");
        let mut c = b.clone();
        c.set_count(10, 3);
        assert!(a.equals_on(&c, &classes), "同值相等");
        c.set_dimen(10, 1);
        assert!(!a.equals_on(&c, &classes), "相关类 Dimen 差异");
        let mut d = b.clone();
        d.set_count(10, 3);
        d.set_skip(
            10,
            Glue {
                width: 1,
                ..Glue::ZERO
            },
        );
        assert!(!a.equals_on(&d, &classes), "相关类 Skip 差异");
        classes.insert(REGISTER_COUNT + 5);
        assert!(a.equals_on(&a, &classes), "越界类两侧都不存在视为相等");
    }
}
