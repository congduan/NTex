// ---------- 方法分片：incremental.rs（M5 阶段三/四：端到端增量排版 + 依赖判定） ----------
//
// # 段落排版缓存 —— 编辑 1 段 → 增量 DVI（plan.md §7）
//
// 阶段一/二的增量停在 expand 层（段输出是 token 流，未接排版）；本阶段把段级
// 机制延伸到排版层，打通 source → 段执行 → 行盒 → 页面 → DVI 全链：
//
// - **段边界 ≈ TeX 段落边界**：[`segmentize`] 把空行 / 行首 `\par` 行归**前段**
//   （`\par` 触发的 close_paragraph 已完成），段边界处排版器处于垂直模式、
//   无进行中段落——正是可检查点的干净状态。
// - **段贡献缓存**：段边界记录排版检查点（[`LayoutBoundary`] = NodeBuilder
//   整体克隆 + 已 shipout 页数）与 expand 检查点（[`StateSnapshot`]）；段执行
//   期间把进入主列表的节点流录下来（[`NodeBuilder::record_main`]，`append`/
//   `push_node` 两个入列路径挂钩）——行盒（Knuth-Plass 折行产物）、段间胶水/
//   惩罚、显示公式盒都在这条流里。
// - **编辑重放**：`edit(k)` 回滚到段 k 前（expand 检查点整体还原 + 排版状态
//   整体还原 + shipped 截断），随后从 k 起重放：
//   * **缓存段可复用判定（同步态）**：`boundary_is_clean` + 活 expand 状态与
//     段前快照精确一致（值状态 + eqtb 逐槽）。成立 = 该段 token 流必然复现，
//     缓存节点流**重新注入主列表**（行盒免重排），页面装配（断页）照常重跑
//     ——编辑造成的页面后移由此自然传播到其后各页；
//   * 复用后把 expand 状态还原到该段**执行后**检查点、排版副作用字段（盒子
//     寄存器/marks/参数镜像/当前字体/断字表…）对齐到边界快照——主列表、页面
//     构建器、已 shipout 页面保留注入重算的结果；并刷新边界快照的排版半边
//     （断页点已变，后续编辑的回滚点必须是新文档的状态）；
//   * 判定不成立（编辑改了宏体/寄存器、段边界脏）→ 该段起照常执行。
// - **铁律**：增量 DVI 与全量 DVI 逐位一致（`incremental_tests` 锁死：多页
//   真实排版文档编辑首段宏定义段/中段/末段/公式列表段 + 连续多次 edit）。
//   全量 `Typesetter::typeset_dvi` 路径零改动，逐位一致由同一测试双口径验证。
//
// ## 阶段四：排版层依赖判定（宏体编辑省重排）
//
// 阶段三的复用判定是逐段全状态**同步比较**——编辑造成状态偏差（改宏体）即
// 其后各段整体重排，收益归零。本阶段把 expand 层的词法依赖机制接入排版层
// （`ntex-core::incremental::snapshot` 公开导出：[`lex_deps`] / [`ChainDelta`] /
// `reads_touch_slots` / `writes_touch_slots` / `snapshot_states_equal`，选导出
// 而非复制——词法超近似的保守延伸规则只有一份实现）：
//
// - **录制**：段执行时录下词法读/写依赖（[`SegmentDeps`]，含 `\csname` 标记）
//   与**状态中性**标记（执行前后 expand 快照语义一致）；
// - **判定**（[`IncrementalTypesetter::reuse_verdict`]）：活状态相对**该段录制时
//   段前快照**取偏差（[`ChainDelta::capture`]，一次全量扫描）——
//   1. 偏差为空 → **同步态**：执行必然复现同一输出，缓存复用且活状态推进到
//      旧 post（阶段三口径不变）；
//   2. 偏差非空 → 闸（同 expand 层 `cache_reject_reason_inner`）：非寄存器值状态偏差
//      （参数/catcode/编码表/流，未槽级归因）全局失效；寄存器按 dirty 影子表键并集
//      槽级归因（读依赖闭包/写集触及变化寄存器即重排，第二十五刀）；`\csname`
//      保守失效；读依赖闭包触及变化槽（该段引用的宏被改）重排；写集触及变化槽重排
//      （跳过会让本应重写的值停留在被改值）；段非状态中性重排（偏差下不能还原旧
//      post——会把偏差槽新值冲掉，只有"执行本不改状态"才可跳过）；
//   3. **排版半边闸**：活 `NodeBuilder` 副作用字段 ≠ 段前边界（当前字体/参数/
//      marks/盒子寄存器/断字表…）→ 重排——缓存节点流按旧排版上下文烘焙，上下文
//      漂移则注入结果不可信。全过 → 缓存节点流复用，expand 状态**原地不动**
//      （状态中性 = 执行本不改状态），排版副作用字段对齐旧 post（与执行等价）。
// - **边界刷新**：偏差路径复用后把段后边界刷成**活状态**（expand 半边一并）——
//   旧链快照在偏差下不再是当前文档的状态，后续 `edit` 回滚到它会丢掉偏差槽的
//   新值（宏体编辑 + 连续编辑的逐位一致测试锁定此点）。
// - 判定留痕 [`IncrementalTypesetter::last_rejects`]（expand 层 `last_rejects` 惯例）。
//
// ## 阶段五：复用判定开销削减（增量墙钟翻正）
//
// 阶段四正确性完备但墙钟为负（release、120 段文档：改正文 0.3x / 改宏体 0.2x
// ——增量比全量慢）。逐项剖析（`Instant` 插桩，各环节占总耗时）定位出与直觉
// 相反的分布：逐段 `ChainDelta::capture` 只占 ~2%（30µs/段），大头是**每段
// 整份状态拷贝**——32768 槽盒子寄存器文件随边界克隆/副作用对齐/闸比较每段
// 复制三份（~1.5ms/段）。本阶段三件事：
//
// 1. **盒子寄存器文件 `Rc` 共享 + 写时复制**（[`NodeBuilder::boxes_mut`]）：
//    克隆/对齐退化为引用计数，闸比较走指针相等（[`BoxFile`]）。语义不变——
//    共享期间无人可写，写入前 `Rc::make_mut` 拆出独享副本。
// 2. **链偏差跨段携带**（expand 层 `SegmentEngine::replay` 同款）：偏差只在
//    **执行段之后**重算一次（参照 = 该段**旧** `record_post`，与下一段旧
//    `record_exp` 同源），复用段不执行故偏差不变（同步态归零 / 偏差态段状态
//    中性）；逐段判定的全量状态扫描免掉，各缓存段只查"偏差集 ∩ 依赖"。
//    同步态复用非中性段才还原旧 `post`（中性段短路——整份检查点克隆 +
//    还原是纯开销，expand 层同款）。
// 3. **段边界两档化**（[`DocBoundary`]）：每段维护的只剩排版副作用字段
//    快照（[`SideEffects`]，复用判定的对齐源 + 闸比较面，~1µs）；expand 检查点
//    + builder 整份克隆（回滚点，~65µs）按 [`ROLLBACK_EVERY`] 间隔稀疏化，
//    后续 `edit` 回滚到最近回滚点、中间段随重放补齐（有界代价）。
//
// 实测（同一基准，release / 2GB VM / 2026-09-03）：改正文 **4.3x**（13.6ms vs
// 58.4ms，复用 111/169）、改宏体 **1.1x**（30.3ms vs 34.8ms，复用 60/121）。
//
// ## 仍存边界（离 M5 目标还差什么）
//
// - **执行段成本 ≈ 全量段成本**：被编辑段及其引用段照常执行。阶段六第五刀已
//   共享相邻段的 pre 检查点；第六刀插桩测得 post 捕获 ~33µs/执行段，链偏差
//   重扫 ~28µs/执行段，layout 回滚点 ~10µs/执行段（16/61 个）。旧文档的
//   「两次捕获 + 词法依赖 ~55µs/段」已不适用。第六刀在旧、新段均状态中性
//   时沿用前一段链偏差，61 次重扫降为 1 次；post 仍须精确捕获以供回滚。
// - **副作用边界**：`\output` 例程（页面改道 box255+例程产出，注入路径不执行
//   例程——观测到即禁用复用，保守全量重排）、`\write` 流内容由 VFS 写日志回滚；
//   `\input`/`\include` 仅在注入 VFS 且读指纹非空、逐路径判等时复用。
//   外部直接改 VFS 文件不在 compile/edit 源文本编辑契约内（不支持任意文件热更新）；
//   未进入重放窗口的段不会主动重新探测文件。字体表随管线单调增长（编辑删除
//   `\font` 定义可能改变字体编号，与全新全量编译不逐位一致——本阶段测试
//   不做此类编辑）。marks 族（`\topmark` 等）在断页轮转、随副作用字段整体
//   对齐旧值——读 marks 的段不在本阶段逐位一致口径内（与阶段三同口径）。
// - **内存**：每段边界存副作用字段快照（回滚点再带 expand 检查点 + builder
//   克隆，按 1/8 密度）+ 主列表节点流，O(文档) 量级（页面构建器 ≤1 页/段、
//   节点流 ≈ 文档节点总数）。

// 说明：本文件由 typeset/mod.rs `include!` 进 `typeset` 模块，与其共享 `use`
// 导入（Error/Result/Expander/FontMetrics/Node/BoxNode 等）与私有项
// （[`NodeBuilder`] / [`Fonts`] / [`Mode`] / [`TfmLoader`]）。
use ntex_core::incremental::segmentize;
use ntex_core::incremental::snapshot::{
    lex_deps, reads_touch_param_changes, reads_touch_register_changes, reads_touch_slots,
    snapshot_states_equal, writes_touch_register_changes, writes_touch_slots, ChainDelta,
    SegmentDeps, StateSnapshot,
};

// ---------- VFS 写流日志：让 `\immediate\write` 的落盘副作用参与检查点 ----------
//
// `\immediate\write` 在 expand 层直写 `Vfs::append`（io.rs），不产生节点、不在
// `ValueState`/`SideEffects` 面内——增量回滚只还原 expander 状态与排版状态，
// VFS 内容在回滚后仍是上一轮的。重放从回滚点起重新执行含 `\immediate\write`
// 的段时，写流再次 append → 文件出现重复行（第十九刀形状 D 抓到：编辑段 26
// 后增量文件比全量多 `D-line-23..29` 一轮）。
//
// 修法：`set_vfs` 把宿主 VFS 裹进 [`WriteJournal`]（共享句柄留在本层），在回滚点
// 随 expander 检查点一起记录"所有被写过路径的当前字节"，`edit` 回滚时先按快照
// 还原 VFS，再重放——前段写保留、被重放段的写只落一次。**不改 ntex-core 的原语
// 语义**：`\immediate\write` 仍是直写，只是经由一层可快照/还原的 VFS 装饰器。
/// 记录所有被写路径，支持按路径快照/还原（路径由 `write`/`append` 自动登记）。
#[derive(Debug)]
struct WriteJournal {
    inner: Box<dyn ntex_io::Vfs>,
    touched: std::collections::BTreeSet<String>,
    reads: std::collections::BTreeMap<String, (u64, Option<Vec<u8>>)>,
    read_seq: u64,
}

impl WriteJournal {
    fn new(inner: Box<dyn ntex_io::Vfs>) -> Self {
        Self {
            inner,
            touched: std::collections::BTreeSet::new(),
            reads: std::collections::BTreeMap::new(),
            read_seq: 0,
        }
    }

    fn read_mark(&self) -> u64 {
        self.read_seq
    }

    fn reads_since(&self, mark: u64) -> VfsReads {
        self.reads
            .iter()
            .filter(|(_, (seq, _))| *seq > mark)
            .map(|(path, (_, bytes))| (path.clone(), bytes.clone()))
            .collect()
    }

    // 直接查询内层，不污染执行期日志；缺失与读取错误不能混同。
    fn read_matches(&mut self, want: &VfsReads) -> bool {
        want.iter()
            .all(|(path, bytes)| matches!(self.inner.read(path), Ok(got) if &got == bytes))
    }

    fn snapshot(&mut self) -> Vec<(String, Option<Vec<u8>>)> {
        self.touched
            .iter()
            .map(|p| {
                let bytes = self.inner.read(p).ok().flatten();
                (p.clone(), bytes)
            })
            .collect()
    }

    fn restore(&mut self, snap: &[(String, Option<Vec<u8>>)]) -> Result<()> {
        for (path, bytes) in snap {
            self.inner
                .write(path, bytes.as_deref().unwrap_or(b""))
                .map_err(|e| Error::io("VFS 回滚", path.clone(), e))?;
            self.touched.insert(path.clone());
        }
        Ok(())
    }
}

/// `Vfs` 装饰器：写侧登记路径；读侧按路径保留最近结果（含缺失），不按读取次数增长。
#[derive(Debug, Clone)]
struct JournalVfs(std::rc::Rc<std::cell::RefCell<WriteJournal>>);

impl ntex_io::Vfs for JournalVfs {
    fn read(&mut self, path: &str) -> std::io::Result<Option<Vec<u8>>> {
        let mut j = self.0.borrow_mut();
        let bytes = j.inner.read(path)?;
        // 序号耗尽时拒绝本次读取，不能回绕后错误遗漏指纹。
        j.read_seq = j.read_seq.checked_add(1)
            .ok_or_else(|| std::io::Error::other("VFS 读取序号耗尽"))?;
        let seq = j.read_seq;
        j.reads.insert(path.to_owned(), (seq, bytes.clone()));
        Ok(bytes)
    }
    fn write(&mut self, path: &str, bytes: &[u8]) -> std::io::Result<()> {
        let mut j = self.0.borrow_mut();
        j.touched.insert(path.to_owned());
        j.inner.write(path, bytes)
    }
    fn append(&mut self, path: &str, bytes: &[u8]) -> std::io::Result<()> {
        let mut j = self.0.borrow_mut();
        j.touched.insert(path.to_owned());
        j.inner.append(path, bytes)
    }
    fn create_dir_all(&mut self, path: &str) -> std::io::Result<()> {
        self.0.borrow_mut().inner.create_dir_all(path)
    }
    fn file_mtime(&mut self, path: &str) -> std::io::Result<Option<u64>> {
        self.0.borrow_mut().inner.file_mtime(path)
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

type VfsReads = std::collections::BTreeMap<String, Option<Vec<u8>>>;

type VfsSnapshot = Vec<(String, Option<Vec<u8>>)>;

// Test-only phase clock. The release library has no clock reads or counter writes.
#[cfg(test)]
thread_local! {
    static INCR_PROFILE_ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static INCR_PHASES: std::cell::RefCell<[(u128, u32); 27]> =
        const { std::cell::RefCell::new([(0, 0); 27]) };
}

#[cfg(test)]
fn incr_phase_reset() {
    INCR_PHASES.with(|p| *p.borrow_mut() = [(0, 0); 27]);
    APPEND_PROBE.with(|p| *p.borrow_mut() = [(0, 0); 4]);
    INCR_PROFILE_ENABLED.with(|enabled| enabled.set(true));
}

// 仅测试：逐段全量复核链偏差的锚定关系（M5 阶段六第十五刀 review P0 的
// 可执行证明）。开启后每个复用/执行判定前，对段 `record_exp` 重算一份
// `ChainDelta` 并与携带的 `delta` 逐维度比较——捕获参照一旦漂到别的代际，
// 这里立即红。代价是每段一次全量扫描，生产与常规测试恒关。
#[cfg(test)]
thread_local! {
    static INCR_STRICT_LINK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn incr_strict_link(on: bool) {
    INCR_STRICT_LINK.with(|c| c.set(on));
}

#[cfg(test)]
fn incr_phase_report() {
    INCR_PROFILE_ENABLED.with(|enabled| enabled.set(false));
    const NAMES: [&str; 27] = [
        "pre snapshot", "lex deps", "expand run", "post snapshot", "neutral compare",
        "side boundary", "layout rollback", "reuse verdict", "chain delta",
        "contrib clone", "inject block", "capture boundary", "append node",
        "seed params", "append loop", "restore side", "marks capture+restore", "vfs snapshot", "finish doc", "rollback restore",
        "boundary refresh",
        "verdict flags", "verdict matches_live", "verdict delta checks", "verdict assembly read", "verdict entry ctx", "inject side block",
    ];
    INCR_PHASES.with(|p| {
        for (name, (ns, count)) in NAMES.iter().zip(p.borrow().iter()) {
            println!("phase {name}: {ns} ns / {count} calls");
        }
    });
    APPEND_PROBE.with(|p| {
        for (name, (ns, count)) in ["append prologue", "append feed", "record main", "bounds assign"]
            .iter()
            .zip(p.borrow().iter())
        {
            println!("probe {name}: {ns} ns / {count} calls");
        }
    });
}

#[cfg(test)]
thread_local! {
    static APPEND_PROBE: std::cell::RefCell<[(u128, u32); 4]> =
        const { std::cell::RefCell::new([(0, 0); 4]) };
}

#[cfg(test)]
fn append_probe_record(slot: usize, ns: u128) {
    APPEND_PROBE.with(|p| {
        let mut p = p.borrow_mut();
        p[slot].0 += ns;
        p[slot].1 += 1;
    });
}

#[cfg(test)]
macro_rules! incr_timed {
    ($id:expr, $expr:expr) => {{
        if INCR_PROFILE_ENABLED.with(|enabled| enabled.get()) {
            let start = std::time::Instant::now();
            let value = $expr;
            let ns = start.elapsed().as_nanos();
            INCR_PHASES.with(|p| {
                let mut phases = p.borrow_mut();
                phases[$id].0 += ns;
                phases[$id].1 += 1;
            });
            value
        } else {
            $expr
        }
    }};
}

#[cfg(not(test))]
macro_rules! incr_timed {
    ($id:expr, $expr:expr) => {{ $expr }};
}

// DVI 写出由调用方完成（`ntex-dvi` 依赖本 crate，不能反向依赖）：
// `write_dvi(&output.pages, &output.fonts)`。

/// 从已安装 sink 取 NodeBuilder（自由函数而非方法：调用点常同时持有
/// `self.bounds` 的不可变借用，须按字段精度借用 `expander`）。
fn sink_builder(e: &mut Expander) -> &mut NodeBuilder {
    e.sink_mut()
        .as_any_mut()
        .downcast_mut::<NodeBuilder>()
        .expect("增量排版器安装了 NodeBuilder")
}

/// 主列表"首盒上方盒子深度"上下文：`push_box` 决定行间胶水宽度所依据的
/// 垂直上下文。语义镜像 `push_box` 的取法：向后只穿过 penalty/迁移类节点，
/// 显式 glue/kern 会重置关系；若主列表没有阻断材料，再回退页面构建器的
/// `prev_depth`。页空则为 None。
/// `Some(d)`：该段首行会插一条按深度 d 烘焙的行间胶水；`None`：首行在空页/
/// 新页（走 topskip，缓存里的前导胶水会被页面构建器丢弃）。见
/// [`IncrementalTypesetter::main_context_matches`] 与 [`SegmentCache::entry_ctx`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct InterlineContext {
    depth: Option<i64>,
    blocked: bool,
}

fn main_above_depth(b: &NodeBuilder) -> InterlineContext {
    let mut saw_blocking = false;
    for n in b.lists[0].iter().rev() {
        match n {
            Node::Box(x) => {
                return InterlineContext {
                    depth: Some(x.depth),
                    blocked: false,
                }
            }
            Node::Rule { depth, .. } => {
                return InterlineContext {
                    depth: Some(*depth),
                    blocked: false,
                }
            }
            Node::Penalty { .. }
            | Node::Mark { .. }
            | Node::Ins { .. }
            | Node::Adjust { .. }
            | Node::Whatsit { .. } => {}
            _ => {
                saw_blocking = true;
                break;
            }
        }
    }
    let pd = b.page_state.page.prev_depth();
    if !saw_blocking && pd > crate::page::IGNORE_DEPTH {
        InterlineContext {
            depth: Some(pd),
            blocked: false,
        }
    } else {
        InterlineContext {
            depth: None,
            blocked: saw_blocking,
        }
    }
}

/// 排版副作用字段快照（M5 阶段五）：复用判定的排版半边——既是"段前上下文"闸的
/// 比较面，也是"缓存段复用后副作用字段推进"的对齐源。
///
/// 字段清单 = [`NodeBuilder`] 上随执行演化、但不进节点流/页面产出的状态。不进
/// 快照：`lists`/`list_modes`（主列表）、`page`（页面构建器）、`shipped`（页面
/// 产出）、`transcript`（转录不参与逐位一致口径）、`nodes_appended`/`last_char`/
/// `last_tag`（惰性诊断标量）、`pagination`/`fonts`/`record_main`（配置与共享设施）；
/// `used_insert_classes` 随主列表贡献推进，随整份 builder 回滚，不从段后快照覆盖。
/// `leaders_seen` 刻意不进快照：它是「血缘是否产出过引导符」的单调标志，
/// 只增不减（回滚/投机采纳均 OR），由其单调性而非副作用判等保证缓存材料安全。
/// **新增 builder 字段时同步 [`NodeBuilder::side_effects`] /
/// [`NodeBuilder::restore_side_effects`] 两处。**
///
/// 独立成结构（阶段五）：整份 [`NodeBuilder`] 克隆（含页面构建器的当前页节点）
/// 每段一次是增量热路径大头；本快照只拷贝这批小字段（盒子寄存器文件已 `Rc`
/// 共享），每段 ~1µs，使"回滚点整份克隆"得以按间隔稀疏化（见 [`DocBoundary`]）。
#[derive(Debug, Clone, PartialEq)]
struct SideEffects {
    pending_box: Option<PendingBox>,
    pending_kind: Option<GroupKind>,
    pending_shift: Option<i64>,
    pending_hshift: Option<i64>,
    pending_leaders: Option<LeadersKind>,
    leaders_box: Option<(LeadersKind, Node)>,
    params: Params,
    /// `\vsize` 事件面通道（`PageBuilder::vsize_live`，与 `params.vsize` 并行）。
    ///
    /// 输出例程的 `\global\vsize` 在组尾恢复后只留在事件面（见 `page.rs`）；
    /// 段复用时页构建器优先读事件面，若只还原/播种 `params` 就会沿用旧目标
    /// （第二十刀 review P1：前段已设 `\vsize` 后，本段段首改 `\vsize` 的缓存
    /// 注入仍按旧值断页）。`None` = 尚无显式赋值。
    vsize_live: Option<i64>,
    /// 页构建器实时读取的 insert 三联寄存器，Rc 共享快照。
    insert_regs: InsertRegs,
    penalty_arrays: [Vec<i64>; 4],
    param_stack: Vec<Params>,
    sfcodes: [u32; 256],
    font_stack: Vec<FontId>,
    space_factor: i64,
    noindent_next: bool,
    align_stack: Vec<(AlignDir, AlignCtx)>,
    /// `\parshape` 镜像（`set_parshape` 推送）——行盒按它烘焙，必须参与复用闸与还原。
    /// 第十九刀形状 E：编辑改 `\parshape` 后，不比较它就会复用旧宽度烘焙的行盒。
    parshape: Vec<(i64, i64)>,
    parshape_stack: Vec<Vec<(i64, i64)>>,
    last_par_line: i64,
    font_cs_names: Vec<Option<String>>,
    current_font: FontId,
    shipout_next: bool,
    ship_seq: u32,
    /// `\count0..9` 镜像（输出例程刀 5 页号链：页标签/bop 计数取值源）。
    page_counts: [i64; 10],
    boxes: BoxFile,
    box_saves: Vec<(usize, usize, Option<BoxNode>)>,
    output_defined: bool,
    in_output_group: bool,
    pending_pages: std::collections::VecDeque<BoxNode>,
    write_flush_pending: bool,
    /// 页面 shipout 过（`dead_cycles` 清零依据；输出例程刀 1）。
    page_shipped: bool,
    /// box255 自上次查询以来被显式消费过（[`PageSink::output_consumed`]）。
    output_consumed_count: u32,
    math_style: MathStyle,
    pending_script: Option<bool>,
    sqrt_pending: bool,
    radical_pending: Option<u32>,
    class_pending: Option<MathClass>,
    accent_pending: bool,
    underline_pending: bool,
    overline_pending: bool,
    nonscript_pending: bool,
    math_fonts: Vec<[Option<FontId>; 3]>,
    patterns: PatternTrie,
    hyphenchars: std::collections::HashMap<u32, i64>,
    skewchars: std::collections::HashMap<u32, i64>,
    hyph_exceptions: Vec<(Vec<u8>, Vec<usize>)>,
    setbox_target: Option<usize>,
    setbox_global: bool,
    pending_box_spec: Option<(Option<i64>, Option<i64>)>,
    predisplay_size: i64,
    after_display: bool,
    muskip_params: [ntex_core::Glue; 3],
    muskip_is_mu: [bool; 3],
    marks_top: std::collections::HashMap<i64, String>,
    marks_top_tokens: std::collections::HashMap<i64, Vec<ntex_core::Token>>,
    marks_first: std::collections::HashMap<i64, String>,
    marks_first_tokens: std::collections::HashMap<i64, Vec<ntex_core::Token>>,
    marks_bot: std::collections::HashMap<i64, String>,
    marks_bot_tokens: std::collections::HashMap<i64, Vec<ntex_core::Token>>,
    marks_split_top: std::collections::HashMap<i64, String>,
    marks_split_top_tokens: std::collections::HashMap<i64, Vec<ntex_core::Token>>,
    marks_split_first: std::collections::HashMap<i64, String>,
    marks_split_first_tokens: std::collections::HashMap<i64, Vec<ntex_core::Token>>,
    marks_split_bot: std::collections::HashMap<i64, String>,
    marks_split_bot_tokens: std::collections::HashMap<i64, Vec<ntex_core::Token>>,
    lastbox_hold: Option<BoxNode>,
}

/// 段入口装配读取指纹；只用于判等，不恢复页面或主列表。
#[derive(Debug, Clone, PartialEq, Eq)]
struct TailReads {
    marks: MarksSnapshot,
    mode_v: bool,
    list_depth: usize,
    tail: TailNode,
    page_last_glue: Option<Glue>,
    page_last_kern: i64,
    page_last_penalty: i64,
    /// 页构建器的最后盒子深度（页侧 interline 依据，保守取指纹面）。
    ///
    /// 注意 `\prevdepth` **原语**读的是 `Expander.params.prevdepth`（save.rs），
    /// 不在页构建器里——参数变化由 `ChainDelta` 的参数维（`param_changes`/
    /// `param_global`，第二十七刀）另行覆盖，故这里的页侧字段只作保守加严
    /// （可能多拒、不会误收，Codex review19 P2）。
    prev_depth: i64,
    page_total: i64,
    /// 页目标与累计拉伸/收缩/深度：段内断页点取决于它们，断页会重置页最近贡献
    /// （`\lastpenalty` 等随后读出 0）——只记 `page_total` 不足以判等。
    page_goal: i64,
    page_stretch: [i64; 4],
    page_shrink: i64,
    page_depth: i64,
    /// tex.web `page_contents` 三态标签：0=empty、1=inserts_only、2=box_there。
    page_contents: u8,
    last_is_box: bool,
    insert_heights: Vec<(usize, i64)>,
    insert_skips_seen: Vec<usize>,
    split_up_classes: Vec<usize>,
    zero_empty_state: (bool, bool, bool),
    vsize_live: i64,
    insert_state: (bool, usize),
    insert_penalties: i64,
}

/// 段入口的 marks 读值状态；字符串与 token 两侧都保留，避免同文异 token 误收。
#[derive(Debug, Clone, PartialEq, Eq)]
struct MarksSnapshot {
    top: std::collections::HashMap<i64, String>,
    top_tokens: std::collections::HashMap<i64, Vec<ntex_core::Token>>,
    first: std::collections::HashMap<i64, String>,
    first_tokens: std::collections::HashMap<i64, Vec<ntex_core::Token>>,
    bot: std::collections::HashMap<i64, String>,
    bot_tokens: std::collections::HashMap<i64, Vec<ntex_core::Token>>,
    split_top: std::collections::HashMap<i64, String>,
    split_top_tokens: std::collections::HashMap<i64, Vec<ntex_core::Token>>,
    split_first: std::collections::HashMap<i64, String>,
    split_first_tokens: std::collections::HashMap<i64, Vec<ntex_core::Token>>,
    split_bot: std::collections::HashMap<i64, String>,
    split_bot_tokens: std::collections::HashMap<i64, Vec<ntex_core::Token>>,
}

impl MarksSnapshot {
    fn capture(b: &NodeBuilder) -> Self {
        let p = &b.page_state;
        Self {
            top: p.marks_top.clone(),
            top_tokens: p.marks_top_tokens.clone(),
            first: p.marks_first.clone(),
            first_tokens: p.marks_first_tokens.clone(),
            bot: p.marks_bot.clone(),
            bot_tokens: p.marks_bot_tokens.clone(),
            split_top: p.marks_split_top.clone(),
            split_top_tokens: p.marks_split_top_tokens.clone(),
            split_first: p.marks_split_first.clone(),
            split_first_tokens: p.marks_split_first_tokens.clone(),
            split_bot: p.marks_split_bot.clone(),
            split_bot_tokens: p.marks_split_bot_tokens.clone(),
        }
    }

    fn restore_into(self, b: &mut NodeBuilder) {
        let p = &mut b.page_state;
        p.marks_top = self.top;
        p.marks_top_tokens = self.top_tokens;
        p.marks_first = self.first;
        p.marks_first_tokens = self.first_tokens;
        p.marks_bot = self.bot;
        p.marks_bot_tokens = self.bot_tokens;
        p.marks_split_top = self.split_top;
        p.marks_split_top_tokens = self.split_top_tokens;
        p.marks_split_first = self.split_first;
        p.marks_split_first_tokens = self.split_first_tokens;
        p.marks_split_bot = self.split_bot;
        p.marks_split_bot_tokens = self.split_bot_tokens;
    }

    /// 把 marks 字段写进段后副作用快照（[`SideEffects`] 的 marks 面）。
    fn write_into_side(self, s: &mut SideEffects) {
        s.marks_top = self.top;
        s.marks_top_tokens = self.top_tokens;
        s.marks_first = self.first;
        s.marks_first_tokens = self.first_tokens;
        s.marks_bot = self.bot;
        s.marks_bot_tokens = self.bot_tokens;
        s.marks_split_top = self.split_top;
        s.marks_split_top_tokens = self.split_top_tokens;
        s.marks_split_first = self.split_first;
        s.marks_split_first_tokens = self.split_first_tokens;
        s.marks_split_bot = self.split_bot;
        s.marks_split_bot_tokens = self.split_bot_tokens;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TailNode {
    None,
    Glue(Glue),
    Kern(i64),
    Penalty(i64),
    DiscretionaryKern(i64),
    Other(i64),
}

impl TailReads {
    fn capture(b: &NodeBuilder) -> Self {
        let tail = match b.lists.last().and_then(|l| l.last()) {
            None => TailNode::None,
            Some(Node::Glue { width, stretch, shrink, stretch_order, shrink_order, .. }) =>
                TailNode::Glue(Glue {
                    width: *width,
                    stretch: *stretch,
                    shrink: *shrink,
                    stretch_order: *stretch_order,
                    shrink_order: *shrink_order,
                }),
            Some(Node::Kern { width }) => TailNode::Kern(*width),
            Some(Node::Penalty { penalty }) => TailNode::Penalty(*penalty),
            Some(Node::Discretionary { replace, .. }) => match replace.last() {
                Some(Node::Kern { width }) => TailNode::DiscretionaryKern(*width),
                _ => TailNode::Other(8),
            },
            Some(node) => TailNode::Other(node.node_type_code()),
        };
        let page = &b.page_state.page;
        let (page_goal, page_stretch, page_shrink, page_depth) = page.break_metrics();
        let (insert_heights, insert_skips_seen, split_up_classes) = page.insert_fingerprint();
        Self {
            marks: MarksSnapshot::capture(b),
            mode_v: b.mode() == Mode::Vertical,
            list_depth: b.lists.len(),
            tail,
            page_last_glue: page.last_glue(),
            page_last_kern: page.last_kern(),
            page_last_penalty: page.last_penalty(),
            prev_depth: page.prev_depth(),
            page_total: page.page_dimen(1, b.page_state.in_output_group),
            page_goal,
            page_stretch,
            page_shrink,
            page_depth,
            page_contents: page.page_contents_tag(),
            last_is_box: page.last_is_box(),
            insert_heights,
            insert_skips_seen,
            split_up_classes,
            zero_empty_state: page.zero_empty_state(),
            vsize_live: page.vsize_live().unwrap_or(b.params.vsize),
            insert_state: page.insert_state(),
            insert_penalties: page.insert_penalties(),
        }
    }

    fn tail_part_eq(&self, other: &Self) -> bool {
        // marks 单独判等；尾部读取不应因无关 marks 漂移而失效。
        // 用派生的 Eq 封闭比较，今后给 TailReads 加字段不会漏进判据。
        let mut aligned = self.clone();
        aligned.marks = other.marks.clone();
        aligned == *other
    }

    fn marks_eq(&self, other: &Self) -> bool {
        self.marks == other.marks
    }
}

/// 段复用诊断备注（`NTEX_INCR_READDIAG=1`）：装配读取闸与 marks 写入接缝
/// 共用输出面，排查复用率下降时可区分保守命中、指纹漂移和段内页重置。
fn readdiag_note(j: usize, dynamic_cs: bool, msg: &str) {
    if std::env::var_os("NTEX_INCR_READDIAG").is_some() {
        eprintln!("[readdiag] seg {j} dynamic_cs={dynamic_cs} {msg}");
    }
}

/// 盒子寄存器文件的共享句柄（M5 阶段五）。
///
/// 相等比较**先走指针相等**：复用路径里边界快照与活 builder 共享同一份寄存器
/// 文件（克隆 = 引用计数），派生 `PartialEq` 会退化成 32768 槽逐槽比较
/// （~100µs/段，复用判定的最大单项开销）；不共享时才退回逐槽语义比较。
#[derive(Debug, Clone)]
struct BoxFile(std::rc::Rc<Vec<Option<BoxNode>>>);

impl PartialEq for BoxFile {
    fn eq(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl SideEffects {
    /// 段内 shipout 可见页面状态是否相同：页号链镜像 `\count0..9`、
    /// `\output` 例程定义标志与输出组标志。
    ///
    /// 复用只重跑**页面装配**（注入缓存节点流），段内赋值不重放——这些字段在
    /// 段内变化且段内点火时，点火的页面会按入口旧值 ship（页标签取
    /// `page_counts`、例程分派看 `output_defined`）。反之 `page_shipped`/
    /// `ship_seq`/`shipout_next` 等簿记字段每次点火必变，但注入期页面装配本身
    /// 会重放它们，不构成不安全条件（用整份 `side_neutral` 当闸会把**所有**
    /// 点火段拒之门外）。
    ///
    /// marks **不进本判据**：点火时 `rotate_marks` 本身会改写六对 map，但那是
    /// 页面装配的产物、注入期同样重放；段内**显式** `\mark`/`\marks`/`\vsplit`
    /// 写入不重放，由调用处按词法依赖（[`SegmentCache::ship_writes`]）另行加闸。
    fn ship_visible_eq(&self, other: &Self) -> bool {
        self.page_counts == other.page_counts
            && self.output_defined == other.output_defined
            && self.in_output_group == other.in_output_group
    }

    /// 复用判定的排版半边闸：活 builder 的副作用字段是否与本快照一致。
    ///
    /// `groups`/`math` 不进快照（恒为空是干净段边界的不变式——带缓存的段其段前
    /// 边界必干净，有缓存 ⇒ 该段执行进入时 `builder_shaped` 成立）；活侧非空即
    /// 判不匹配（与阶段四行为一致）。
    fn matches(&self, b: &NodeBuilder) -> bool {
        b.groups.is_empty()
            && b.math_state.math.is_empty()
            && b.side_effects() == *self
    }

    /// [`Self::matches`] 的增量热路径版：比较成功后把活 builder 的大字段句柄
    /// （盒子寄存器文件、insert 三联寄存器）换成本快照持有的同一份 `Rc`。
    ///
    /// 内容相等 ⇒ 共享句柄语义恒等（只读共享，写侧一律 `Rc::make_mut` 写时复制）。
    /// 盒子寄存器文件在 fmt 装载后常驻非空大盒子（如 LaTeX 的 `\@tempboxa`）：
    /// 回滚/重放段重建出内容相同但 `Rc` 代际不同的寄存器文件时，`BoxFile`
    /// 退回逐槽深度比较整棵盒子树（实测 ~370µs/次，LaTeX 基准 21 段判定共
    /// 12.8ms）；采纳后后续段判定回到 `ptr_eq` 快路。
    fn matches_live(
        &self,
        b: &mut NodeBuilder,
        insert_classes: &std::collections::HashSet<usize>,
    ) -> bool {
        if !b.groups.is_empty() || !b.math_state.math.is_empty() {
            return false;
        }
        let mut live = b.side_effects();
        // 参数按已审计白名单归因（第二十七刀）：活 params 相对录制快照只在
        // 白名单参数上不同（如编辑段改的 escapechar/pdfrandomseed，排版器不读）
        // → 视为相等；任何白名单外差异必须拒绝（保持现状行为）。
        if !self.params.equal_except_attributed(&live.params) {
            return false;
        }
        // 已按白名单核验；比较其余字段时把 params 换成同一值跳过差异（不相关
        // 白名单参数的值可能不同，不能直接整体比较）。
        live.params = self.params;
        // insert 三联寄存器按「已用类 ∪ 待注入节点类」归因：页构建器只在处理
        // 该类的 Ins 节点时读对应下标；其余下标的值变化不影响本段布局输出。
        if !live.insert_regs.equals_on(&self.insert_regs, insert_classes) {
            return false;
        }
        // 已按相关类核验；比较其余字段时把 insert_regs 换成同一句柄跳过大向量
        // 逐槽比较（内容可能在不相关类上不同，故不能直接采纳快照句柄）。
        live.insert_regs = self.insert_regs.clone();
        if live != *self {
            return false;
        }
        adopt_matching_side_handles(b, self);
        true
    }
}

/// 复用判定的 insert 归因类集合：活 builder 已用类 ∪ 缓存段节点流（含
/// `\vadjust` 体展开后进页贡献的 Ins 节点）引用的类。
fn insert_classes_for_reuse(
    used: &std::collections::HashSet<usize>,
    contrib: &[Node],
) -> std::collections::HashSet<usize> {
    fn scan(nodes: &[Node], out: &mut std::collections::HashSet<usize>) {
        for node in nodes {
            match node {
                Node::Ins { class, .. } => {
                    out.insert(*class);
                }
                Node::Adjust { body } => scan(&body.children, out),
                _ => {}
            }
        }
    }
    let mut classes: std::collections::HashSet<usize> = used.iter().copied().collect();
    scan(contrib, &mut classes);
    classes
}

/// 已证实 `SideEffects` 内容相等后，采纳快照持有的共享句柄（见
/// [`SideEffects::matches_live`]）。
///
/// `insert_regs` 不采纳：归因比较只核验相关 insert 类，无关类上的值可能与
/// 快照不同，整份采纳会回写旧值（第二十五刀：活镜像必须保留当前寄存器真值）。
fn adopt_matching_side_handles(b: &mut NodeBuilder, s: &SideEffects) {
    if !std::rc::Rc::ptr_eq(&b.box_state.boxes, &s.boxes.0) {
        b.box_state.boxes = std::rc::Rc::clone(&s.boxes.0);
    }
}

/// 段边界排版检查点：NodeBuilder 整体克隆 + 已 shipout 页数（回滚点用）。
///
/// 克隆时先把 `shipped` 摘走（页面不随检查点复制，只记数量）——整体还原时
/// 按 [`Self::shipped_count`] 截断现有页面列表（编辑点之前的页面由前缀不变式
/// 保证逐位一致，之后的页面随重放重新装配）。
#[derive(Debug, Clone)]
struct LayoutBoundary {
    /// NodeBuilder 全字段克隆（`shipped` 恒为空）。
    builder: NodeBuilder,
    /// 捕获时刻的已 shipout 页数。
    shipped_count: usize,
}

impl LayoutBoundary {
    /// 捕获（须持有 builder 可变引用：摘/还 shipped）。
    fn capture(b: &mut NodeBuilder) -> Self {
        let shipped = std::mem::take(&mut b.page_state.shipped);
        let shipped_count = shipped.len();
        let builder = b.clone();
        b.page_state.shipped = shipped;
        Self {
            builder,
            shipped_count,
        }
    }

    /// 整体还原（编辑回滚点）：builder 全字段 + shipped 截断到边界。
    fn restore_full(&self, b: &mut NodeBuilder) {
        let mut pages = std::mem::take(&mut b.page_state.shipped);
        // 页号链快照与页面同长同截（输出例程刀 5：push_shipped 双表同步）。
        let mut page_counts = std::mem::take(&mut b.page_state.shipped_counts);
        let seen = b.leaders_seen;
        *b = self.builder.clone();
        b.leaders_seen |= seen;
        pages.truncate(self.shipped_count);
        page_counts.truncate(self.shipped_count);
        b.page_state.shipped = pages;
        b.page_state.shipped_counts = page_counts;
    }
}

/// 段边界：排版半边快照（每段都有）+ 回滚点（按间隔稀疏化）。
///
/// 阶段五把"每段边界"拆成两档：
/// - **排版半边 [`SideEffects`]**：每段维护——复用判定（段前上下文闸）与
///   复用后副作用字段推进都以它为准，是链数据，便宜（~1µs）；
/// - **回滚点**（expand 检查点 + builder 整份克隆，~65µs；其中 expand 半边自
///   阶段六第三刀起通常与段缓存共享 `Rc`，见 [`RollbackPoint`]）：只按
///   [`ROLLBACK_EVERY`] 间隔 + 末段刷新。后续 `edit` 回滚到**最近的回滚点**、
///   中间段随重放补齐（复用段重注入 / 执行段重算）——多回滚的段重放是
///   有界代价（≤ [`ROLLBACK_EVERY`] 段），换掉的是每段一次的整份克隆。
#[derive(Debug, Clone)]
struct DocBoundary {
    side: SideEffects,
    rollback: Option<RollbackPoint>,
}

/// 回滚点：expand 半边 + 排版半边整份克隆。
///
/// `exp` 走 `Rc` 共享（M5 阶段六第三刀起）：段边界处的活 expand 状态在
/// "执行段刚录完"时**恰好等于**该段 `record_post`；同步态复用 / 依赖判定
/// 复用的段不执行，活状态保持入口值。调用方统一用 `prev_post`（循环不变量：
/// `Some` ⇒ 该快照恒等于活状态，见 [`IncrementalTypesetter::edit`]）作
/// `exp_hint`，命中即共享（克隆 = 引用计数），省掉每 8 段一次的整份
/// checkpoint 捕获（32768 槽，实测 ~180µs/次，占 edit 的 ~11%）；`None` 才
/// 真捕获。
///
/// **不能**拿 `cache[j].record_post` 当活状态提示：空链偏差只证明活状态等于
/// 重放链上**更早的参照**，不证明等于本段录制时的 post——跨轮缓存刷新会让
/// "前段已更新、本段仍旧值"的代际接缝出现（M5 阶段六第十五刀，review P0）。
/// 旧快照进回滚点后，下一轮 `edit` 回滚即丢掉重放链上的宏改动。
#[derive(Debug, Clone)]
struct RollbackPoint {
    exp: std::rc::Rc<StateSnapshot>,
    layout: LayoutBoundary,
    /// `\immediate\write` 落盘字节快照（`set_vfs` 未注入 → `None`）。
    vfs: Option<VfsSnapshot>,
}

/// 回滚点稀疏化间隔：每这么多段刷新一个回滚点（末段必刷）。
const ROLLBACK_EVERY: usize = 8;

// 第二十九刀回归仪器：线程隔离、默认关闭；开启时逐字段校验完整捕获不变量。
#[cfg(test)]
#[derive(Default, Debug)]
struct BoundaryRefreshProbe {
    captures: usize,
    // (边界, DepsCleared, 活 marks 回写, 回滚点重建)
    refreshes: Vec<(usize, bool, bool, bool)>,
}
#[cfg(test)]
thread_local! {
    static BOUNDARY_REFRESH_PROBE: std::cell::RefCell<Option<BoundaryRefreshProbe>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
fn boundary_refresh_probe(f: impl FnOnce(&mut BoundaryRefreshProbe)) {
    BOUNDARY_REFRESH_PROBE.with(|p| {
        if let Some(p) = p.borrow_mut().as_mut() { f(p); }
    });
}


/// 缓存的段贡献：该段进入主列表的节点流（增量重放免执行）。
///
/// `entry_ctx`：录制该段时**段首**的垂直上下文（首个盒子上方盒子的深度，见
/// [`IncrementalTypesetter::main_context_matches`]）——缓存里段首行间胶水的
/// 宽度按它烘焙；复用要求活上下文与它一致，否则该段照常执行（自愈缓存）。
///
/// `record_exp`：录制该段时的 expand 段前状态（完整快照）。缓存只在该状态下
/// 复现——重放中**执行**过前一段后，段边界 `bounds[j]` 已被刷新成当前文档的
/// 新状态，不能再用它判定"活状态 == 录制状态"（改了 `\hsize` 之类参数的编辑
/// 会因边界刷新而漏检、错误复用旧宽度排版）；复用判定须对照录制时的段前状态。
///
/// `record_post`：录制该段时的 expand 段后状态。同步态复用用它把活状态推进到
/// "该段执行后"（与 `record_exp` 同源成对，才是该缓存成立的准绳）——**不能**用
/// `bounds[j+1].exp`：偏差路径复用会把段后边界刷成当轮活状态（回滚点必须是
/// 新文档状态），旧编辑轮次的状态留在边界里，同步态还原它会冲掉活状态。
///
/// `deps` / `state_neutral`（阶段四）：词法读/写依赖（超近似）与状态中性标记
/// ——同步态（活状态与 `record_exp` 精确一致）之外的第二条复用通道：偏差不触及
/// 该段依赖且跳过执行不动状态时，缓存节点流同样成立（见
/// [`IncrementalTypesetter::reuse_verdict`]）。中性口径含**对输出可见的控制态**
/// （`shown_trace_mode`/追踪抑制/诊断行号等，见 `snapshot_states_equal`）：
/// 只比值状态 + eqtb 会把"只改 `\tracingcommands` 模式记忆"的段误判中性，
/// 回滚点共享旧 post 后第二轮 edit 的转录与全量不一致（P1-1）。
#[derive(Debug, Clone)]
struct SegmentCache {
    /// 无注入日志时为 None；空表不能证明 input 可复用。
    vfs_reads: Option<VfsReads>,
    contrib: Vec<Node>,
    entry_ctx: InterlineContext,
    tail_pre: TailReads,
    /// 段执行期间触发的页重置数（[`PageBuilder::page_resets`] 差值）。
    ///
    /// 段内断页按**既有最佳断点**切页（该断点取决于段之前的页面材料与成本
    /// 历史，不在 [`TailReads`] 指纹内，且不宜整份记录）——断页会重置页最近
    /// 贡献并回投余量，段内随后的尾部读取因此依赖段外历史。> 0 时尾部读取段
    /// 保守执行（Codex review19 P1）。
    page_resets: u64,
    /// 段内发生页重置时，本段是否改动了 **shipout 可见**页面状态：页号链镜像
    /// `\count0..9` / `\output` 例程与输出组标志按快照实差判定，marks 的
    /// **显式写入**按词法依赖（`\mark`/`\marks`/`\vsplit`）判定（点火时的
    /// `rotate_marks` 不算——注入期页面装配会重放）。
    ///
    /// 复用只重跑页面装配、不重放段内赋值：段内点火的页面会按入口旧值 ship
    /// （fuzz seed 0x4E5458354D354631 round 20 现场：复用段内 `\count0` 自增后
    /// ship，页 4 标签 2 vs 全量 3）。只有这批字段在段内变化时才必须保守执行；
    /// `page_shipped`/`ship_seq` 等簿记字段每次点火都变，但注入期装配会重放，
    /// 用整份 `side_neutral` 当闸会把所有点火段错误拒掉。
    ship_writes: bool,
    /// 段内出现过「材料产出之后」的排版参数变更（[`NodeBuilder::param_after_material`]）。
    ///
    /// 该段的缓存节点流是在**段内不同参数**下产出的（先出材料、后改
    /// `\vsize`/`\topskip` 之类），注入通道只能整段用一套参数镜像——播种段后
    /// 参数会让先前材料用错页目标/页首胶水（第二十刀 review P1 探针：
    /// 恒等编辑页首 `\topskip` 胶水 30pt vs 10pt）。这类段一律保守执行。
    late_param: bool,
    /// 与活 builder 已用类求交，避免旧录制历史漏闸。
    late_insert_regs: std::collections::BTreeSet<usize>,
    record_exp: std::rc::Rc<StateSnapshot>,
    record_post: std::rc::Rc<StateSnapshot>,
    deps: SegmentDeps,
    /// 依赖闭包六类快照（见 [`DepFlags`]）：仅段状态中性时录制（`Some`），
    /// 判定期直接读布尔；非中性/未录制段 `None`，判定期回退现行闭包。
    deps_flags: Option<DepFlags>,
    /// 执行前后 `ValueState` + 输出可见控制态一致。
    state_neutral: bool,
    /// 执行前后排版副作用字段（[`SideEffects`]）一致。输出例程文档的复用
    /// 额外要求本项：跳过执行时不能靠回写旧副作用对齐（例程可能新点火）。
    side_neutral: bool,
    /// **录制时**的段前排版副作用快照（`\output` 文档才捕获）。复用判定
    /// 必须与它比较，而不是与 `bounds[j].side`：后者在重放中已被前段的
    /// `capture_boundary` 刷成本轮活状态，比较恒真（2026-12-11 Codex review
    /// B1）。缓存节点流按录制时的上下文（字体/参数/marks/盒子/页号链）烘焙，
    /// 上下文漂移即不能注入。
    side_pre: Option<SideEffects>,
}

/// 缓存段复用判定通过的通道。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReuseVerdict {
    /// 同步态：活状态与录制时段前状态精确一致 → 执行必然复现同一输出，
    /// 复用后活状态推进到旧 post（阶段三口径）。
    Synced,
    /// 依赖判定通过：状态有偏差，但该段读/写依赖不触及变化槽、段状态中性、
    /// 排版上下文未漂移 → 复用后 expand 状态原地不动（不还原旧 post）。
    DepsCleared,
    /// 定义了 `\output` 的文档：同步态 + 值状态中性 + 排版副作用中性。段内
    /// 录制时没有例程点火，注入若触发断页则按全量语义执行例程（活状态权威，
    /// 不回写旧 post）。
    OutputSynced,
}

/// 增量统计（基准与验证用）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IncrementalStats {
    /// 最近一次 `compile`/`edit` 实际执行（重算）的段数。
    pub executed: usize,
    /// 最近一次 `compile`/`edit` 复用缓存（免执行）的段数。
    pub reused: usize,
    /// M6：投机窗口里**被采纳**的段数（段贡献直接注入主列表——并行收益来源）。
    ///
    /// `adopted` / (`adopted` + `spec_rejected`) = 投机面的命中率；全量编译的
    /// neutral 段占比 ≈ 该比值的上界（RFC-5 §6 的 Amdahl 输入）。
    pub adopted: usize,
    /// M6：投机执行后**作废**（非双重 neutral / taint / 出错）的段数——这些段
    /// 由主线程顺序执行（窗口终止）。
    pub spec_rejected: usize,
    /// 段内 `\output` 点火导致回退执行路径的次数（输出例程路径，正常为 0；
    /// 非 0 说明有段的断点被编辑推进到复用段内部，该段改走全量执行）。
    pub restarts: usize,
    /// 最近一次 `compile`/`edit` 里 `ChainDelta::capture` 的全量状态扫描次数
    /// （诊断用：这是编辑成本的大头之一，任何"已知无写入"的路径不应付费）。
    pub delta_captures: usize,
    /// 其中因跨代接缝（参照快照与段 `record_exp` 非同一份 `Rc`）触发的
    /// 重算次数（M5 阶段六第十五刀）：同一轮录制的相邻段链内应为 0，非 0 只
    /// 出现在缓存代际交界——过高的值说明缓存刷新粒度退化，值得诊断。
    pub delta_realigns: usize,
}

/// 端到端增量编译结果：已 shipout 页面 + 字体表快照（DVI 输入）。
#[derive(Debug, Clone)]
pub struct CompileOutput {
    /// 已 shipout 页面（共享句柄：`finish_doc` 只克隆 `Rc`，不复制盒树——
    /// M5 阶段六第四刀）。`ntex_dvi::write_dvi` 已泛型化到 `Borrow<BoxNode>`，
    /// 可直接传入本列表；只接受 `&[BoxNode]` 的边缘入口在调用边界摊平。
    pub pages: Vec<Rc<BoxNode>>,
    /// 各页面 shipout 边界的 `\count0..9` 快照（与 `pages` 一一对应；输出例程刀 5）。
    pub page_counts: Vec<[i64; 10]>,
    pub fonts: Vec<FontMetrics>,
}

/// 端到端增量排版器（M5 阶段三）：段级 expand 增量 + 段贡献缓存 + 页面装配重跑。
///
/// 用法：`compile(source)` 首次全量（建缓存）；`edit(k, new_text)` 编辑第 k 段
/// 增量重生。两法都返回已 shipout 页面，DVI 字节由调用方 `ntex_dvi::write_dvi`
/// 写出；增量与全量的 DVI 必须逐位一致（测试锁死）。
#[derive(Debug)]
pub struct IncrementalTypesetter {
    expander: Expander,
    /// TFM 字体表（`Rc<RefCell>` 与 NodeBuilder/TfmLoader 共享，单调增长）。
    fonts: Fonts,
    segments: Vec<String>,
    /// 段 j 执行前边界（j ∈ 0..=n；bounds[n] = 末段执行后、收尾冲页前）。
    bounds: Vec<Option<DocBoundary>>,
    cache: Vec<Option<SegmentCache>>,
    /// 观测到 `\output` 例程：页面改道 box255 + 例程，注入路径不执行例程，
    /// 此后禁用缓存复用（保守全量重排，正确性优先）。
    output_routine: bool,
    /// 最近一次 `edit` 重放中各段的缓存拒绝原因（判定时刻记录；`None` = 复用了
    /// 缓存，或该段无可复用缓存——被编辑段/首次执行/合并段）。
    rejects: Vec<Option<&'static str>>,
    stats: IncrementalStats,
    /// CJK 字体回落名（与 [`Typesetter::fallback_font`] 同语义；增量路径的
    /// install_builder 也要同步到 NodeBuilder，否则增量段中文回落失效）。
    fallback_font: Option<String>,
    /// `.fmt` 恢复的 `\count0..9`（install_builder 播种页号链镜像用；与
    /// [`Typesetter::import_state`] 同口径——fmt 的寄存器不经 count_changed
    /// 事件，install 边界是唯一可取点）。
    fmt_page_counts: [i64; 10],
    /// `.fmt` 恢复的当前字体（install_builder 播种，防首段字符全 nullfont）。
    fmt_current_font: u32,
    /// UTF-8 输入默认开关（与 [`Typesetter::utf8_input_default`] 同语义）：
    /// `compile`/`edit` 入口把 `\utfinputmode` 置 1，源文件可直接写中文。
    /// 默认关——既有调用方（单测/bench）行为零变化。
    utf8_input: bool,
    /// plain 格式预载开关（与 [`Typesetter::preload_plain`] 同语义）：`compile`
    /// 在首段之前先跑内嵌 [`PLAIN_TEX`]。默认关。
    preload_plain: bool,
    /// plain 预载是否已跑过（幂等标记：长驻增量器只跑一次，见
    /// [`Self::run_preload_plain`]）。
    preload_done: bool,
    /// 断字模式预载开关（与 [`Typesetter::preload_hyphen`] 同语义）：LaTeX
    /// `.fmt` 只序列化 core 侧状态，断字表（`PatternTrie`）住排版器跨不进快照
    /// → 恢复 fmt 后 `\language=0` 无表、全文档不断词。`compile` 在首段之前先
    /// 跑内嵌 [`HYPHEN_TEX`]。默认关。
    preload_hyphen: bool,
    /// 断字预载是否已跑过（幂等标记，同 [`Self::preload_done`]：长驻增量器
    /// 只跑一次，格式切换走"重建增量器"）。
    preload_hyphen_done: bool,
    /// 内嵌格式 VFS 兜底层是否已包（[`Self::use_embedded_format`] 幂等标记）。
    embedded_vfs_installed: bool,
    /// 写流日志句柄（`set_vfs` 注入时创建；回滚点保存 VFS 快照的载体）。
    vfs_journal: Option<std::rc::Rc<std::cell::RefCell<WriteJournal>>>,
    /// M6 投机并行开关（见 [`Self::set_speculative`]）。
    ///
    /// 默认由环境变量 `NTEX_THREADS` 决定：未设或 `1` = 关闭（顺序路径，
    /// 逐位零行为差异）；`>1` = 开启投机窗口。宿主也可显式
    /// [`Self::set_speculative`] 覆盖（测试与工作台用）。
    spec_enabled: bool,
}

/// 段读依赖闭包：`deps.read_cs` 沿当前宏体/`\let` 别名逐层可达的 cs 槽与原语值。
///
/// 复用判定要查多组名单（装配读取 / 尾部 / marks / 外部 I/O / marks 写入）；
/// 闭包本身与名单无关，段级判定内建一次、各组只查集合。`dynamic` = 段含
/// `\csname` 或任一可达宏体含 `\csname`（运行期可构造任意 cs 名 → 一切名单命中）。
#[derive(Default)]
struct DepClosure {
    ids: std::collections::HashSet<u32>,
    prims: std::collections::HashSet<u16>,
    dynamic: bool,
}

impl DepClosure {
    /// 闭包是否触及 `names` 中任一控制序列（含按原语值匹配的 `\let` 复制别名）。
    fn touches(&self, expander: &Expander, names: &[&str]) -> bool {
        if self.dynamic {
            return true;
        }
        if self.ids.is_empty() && self.prims.is_empty() {
            return false;
        }
        let intern = expander.intern();
        let slots = expander.eqtb().slots();
        for n in names {
            if let Some(id) = intern.lookup(n) {
                if self.ids.contains(&id) {
                    return true;
                }
                if let Some(ntex_core::eqtb::EqSlot::Primitive(p)) = slots.get(id as usize) {
                    if self.prims.contains(&(*p as u16)) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// 同 [`Self::touches`]，但只查满足 `keep` 的名字（类别集合从主名单派生的
    /// 那一侧；保持与 `touches` 同一匹配口径）。
    fn touches_filtered(
        &self,
        expander: &Expander,
        names: &[&str],
        keep: impl Fn(&str) -> bool,
    ) -> bool {
        if self.dynamic {
            return true;
        }
        if self.ids.is_empty() && self.prims.is_empty() {
            return false;
        }
        let intern = expander.intern();
        let slots = expander.eqtb().slots();
        for n in names.iter().copied().filter(|n| keep(n)) {
            if let Some(id) = intern.lookup(n) {
                if self.ids.contains(&id) {
                    return true;
                }
                if let Some(ntex_core::eqtb::EqSlot::Primitive(p)) = slots.get(id as usize) {
                    if self.prims.contains(&(*p as u16)) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// marks 写入类控制序列（`\mark` 族 + `\vsplit`）。
const MARKS_WRITER_CS: &[&str] = &["mark", "marks", "vsplit"];
/// 可由 VFS 读指纹判等放行的输入原语（其余外部 I/O 一律拒绝复用）。
const SHAREABLE_INPUT_CS: &[&str] = &["input", "include"];

/// 依赖闭包六类快照：复用判定要问的「闭包是否触及某名单」的全部答案。
///
/// 类别与判定处名单一一对应，且从同名常量**派生**（不手抄名字）：
/// - `assembly_conservative` = `ASSEMBLY_READ_CS − TAIL_READ_CS − MARKS_READ_CS`
/// - `assembly_tail` / `assembly_marks` = 两个纯读子集
/// - `marks_writer` = [`MARKS_WRITER_CS`]
/// - `external_io_conservative` = `EXTERNAL_IO_CS − SHAREABLE_INPUT_CS`
/// - `external_input` = [`SHAREABLE_INPUT_CS`]
///
/// 录制期（[`SegmentCache::deps_flags`]）：只有**段状态中性**
/// （`snapshot_states_equal(record_exp, record_post)`）的段存 `Some(flags)` ——
/// 执行前后 `ValueState`+eqtb+输出可见控制态语义一致 ⇒ 段前/段后闭包相同
/// （同一宏体/别名），判定期同步态活状态 ≡ 段前态，flags 即精确答案；
/// 非中性段存 `None`，判定期回退现行闭包（保守）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct DepFlags {
    assembly_conservative: bool,
    assembly_tail: bool,
    assembly_marks: bool,
    marks_writer: bool,
    external_io_conservative: bool,
    external_input: bool,
}

impl DepFlags {
    fn all() -> Self {
        Self {
            assembly_conservative: true,
            assembly_tail: true,
            assembly_marks: true,
            marks_writer: true,
            external_io_conservative: true,
            external_input: true,
        }
    }

    fn assembly_any(&self) -> bool {
        self.assembly_conservative || self.assembly_tail || self.assembly_marks
    }

    fn external_io_any(&self) -> bool {
        self.external_io_conservative || self.external_input
    }

    /// 由活跃 eqtb 下的闭包一次性分类六类；空闭包/动态 `\csname` 早退。
    fn from_closure(c: &DepClosure, expander: &Expander) -> Self {
        if c.dynamic {
            return Self::all();
        }
        if c.ids.is_empty() && c.prims.is_empty() {
            return Self::default();
        }
        Self {
            assembly_conservative: c.touches_filtered(expander, ASSEMBLY_READ_CS, |n| {
                !TAIL_READ_CS.contains(&n) && !MARKS_READ_CS.contains(&n)
            }),
            assembly_tail: c.touches(expander, TAIL_READ_CS),
            assembly_marks: c.touches(expander, MARKS_READ_CS),
            marks_writer: c.touches(expander, MARKS_WRITER_CS),
            external_io_conservative: c.touches_filtered(expander, EXTERNAL_IO_CS, |n| {
                !SHAREABLE_INPUT_CS.contains(&n)
            }),
            external_input: c.touches(expander, SHAREABLE_INPUT_CS),
        }
    }
}

impl IncrementalTypesetter {
    /// TFM 字体模式 + 自动分页（与 [`Typesetter::with_tfm_paginated`] 同配置）。
    pub fn with_tfm_paginated() -> Self {
        Self {
            expander: Expander::new(),
            fonts: Fonts::Tfm(std::rc::Rc::new(std::cell::RefCell::new(Vec::new()))),
            segments: Vec::new(),
            bounds: Vec::new(),
            cache: Vec::new(),
            output_routine: false,
            rejects: Vec::new(),
            stats: IncrementalStats::default(),
            fallback_font: None,
            fmt_page_counts: [0; 10],
            fmt_current_font: 0,
            utf8_input: false,
            preload_plain: false,
            preload_done: false,
            preload_hyphen: false,
            preload_hyphen_done: false,
            embedded_vfs_installed: false,
            vfs_journal: None,
            spec_enabled: std::env::var("NTEX_THREADS")
                .ok()
                .and_then(|s| s.parse::<usize>().ok())
                .is_some_and(|n| n > 1),
        }
    }

    /// M6 投机并行开关（显式覆盖 `NTEX_THREADS` 推断的默认值）。
    ///
    /// 关闭时（默认）`compile`/`edit` 走既有顺序路径——**零行为差异、零开销**，
    /// 也是回退开关。开启后 `compile` 的段执行改走投机窗口（[`Self::run_segments_speculative`]），
    /// 三条输出（页面 / 页号链 / 转录）与顺序路径逐位一致由协议保证
    /// （RFC-5 §4 归纳论证 + `spec_tests` 回归锁）。
    pub fn set_speculative(&mut self, on: bool) {
        self.spec_enabled = on;
    }

    /// 投机并行是否已开（诊断/测试用）。
    pub fn speculative(&self) -> bool {
        self.spec_enabled
    }

    /// UTF-8 输入默认开关（M9 中文刀 3；与 [`Typesetter::set_utf8_input`] 同语义）。
    ///
    /// 与全量路径的差别：增量器的段边界检查点在 `compile` 里捕获，故这里只置
    /// 默认值 + 立即落到活引擎（`\\utfinputmode`），后续 `compile`/`edit` 入口
    /// 仍会重新 apply（用户源里显式的 `\\utfinputmode=0` 后写覆盖本默认）。
    pub fn set_utf8_input(&mut self, on: bool) {
        self.utf8_input = on;
        self.apply_utf8_input();
    }

    /// UTF-8 输入默认是否已开（诊断/测试用）。
    pub fn utf8_input_on(&self) -> bool {
        self.utf8_input
    }

    /// 内嵌 plain 格式文件接入（[`Typesetter::use_embedded_format`] 同语义）：
    /// `\input plain` 在宿主 VFS 落空时改读内嵌资源。幂等。
    pub fn use_embedded_format(&mut self) {
        if self.embedded_vfs_installed {
            return;
        }
        let inner = self.expander.take_vfs();
        self.expander
            .set_vfs(Box::new(EmbeddedFormatVfs::new(inner)));
        self.embedded_vfs_installed = true;
    }

    /// plain 格式预载开关（与 [`Typesetter::set_preload_plain`] 同语义）：
    /// 打开的 `compile` 会在首段之前先跑内嵌 [`PLAIN_TEX`]（等价源首行
    /// `\input plain`）。开时连同 [`Self::use_embedded_format`]。
    ///
    /// 只影响下一次 `compile`（全量重建）；`edit` 不重跑预载——它延续
    /// `compile` 建立的引擎状态。
    pub fn set_preload_plain(&mut self, on: bool) {
        if on {
            self.use_embedded_format();
        }
        self.preload_plain = on;
    }

    /// plain 格式预载是否已开（诊断/测试用）。
    pub fn preload_plain(&self) -> bool {
        self.preload_plain
    }

    /// 断字模式预载开关（与 [`Typesetter::set_preload_hyphen`] 同语义）：打开的
    /// `compile` 会在首段之前先跑内嵌 [`HYPHEN_TEX`]（US patterns + 例外词表，
    /// 落 `\language=0`）。给 **LaTeX fmt 路径**用——`.fmt` 跨不进排版器的断字
    /// 表，fmt 恢复后 `\language=0` 无表则全文档不断词。开时连同
    /// [`Self::use_embedded_format`]。
    ///
    /// 与 [`Self::set_preload_plain`] 互斥使用（plain.tex 自己 `\input hyphen`，
    /// 双开会把表登记两遍）。只影响下一次 `compile`（全量重建）；`edit` 不重跑
    /// 预载——它延续 `compile` 建立的引擎状态。
    pub fn set_preload_hyphen(&mut self, on: bool) {
        if on {
            self.use_embedded_format();
        }
        self.preload_hyphen = on;
    }

    /// 断字模式预载是否已开（诊断/测试用）。
    pub fn preload_hyphen(&self) -> bool {
        self.preload_hyphen
    }

    /// 加载展开引擎状态快照（`.fmt` v1；与 [`Typesetter::import_state`] 同语义）。
    ///
    /// 必须在首次 `compile` **之前**调用：`compile` 会在段 0 之前捕获边界
    /// 检查点，fmt 状态属于该检查点的一部分；先编译再 import 会让既有缓存
    /// 与活状态错位。切换格式（plain ↔ LaTeX）请重建增量器实例——两条格式的
    /// eqtb/字体表不可叠加（与 native `ntex-dvi --fmt` 互斥口径一致）。
    pub fn import_state(&mut self, state: ntex_core::expand::FmtState) {
        let font_loads = state.font_loads.clone();
        self.fmt_current_font = state.current_font;
        // 页号链初值（fmt 恢复的 \count0..9，install_builder 播种）
        let mut fmt_page_counts = [0i64; 10];
        for (i, c) in state.registers.counts.iter().take(10).enumerate() {
            fmt_page_counts[i] = *c;
        }
        self.fmt_page_counts = fmt_page_counts;
        self.expander.import_state(state);
        // .fmt 不含字体表：按 font_loads 重新加载（与 Typesetter 同款；否则
        // fmt 里已定义的 \font 在 pass2 悬空，字符全 nullfont）。
        if let Fonts::Tfm(table) = &self.fonts {
            let mut loader = TfmLoader {
                table: table.clone(),
            };
            for (name, at, scaled) in font_loads.iter().flatten() {
                let _ = loader.load(name, *at, *scaled);
            }
        }
    }

    /// 终端转录文本（`\message`/`\show`/`\write16` 累积；增量管线不摘 sink，
    /// 转录随 `compile`/`edit` 单调累积）。
    pub fn transcript(&self) -> &str {
        self.expander.transcript()
    }

    /// 把 [`Self::utf8_input`] 落到 `\utfinputmode`（每次编译入口调用）。
    fn apply_utf8_input(&mut self) {
        let on = i64::from(self.utf8_input);
        self.expander
            .set_misc_int(ntex_core::param::MISC_UTF_INPUT_MODE, on);
    }

    /// plain 格式预载（与 [`Typesetter::run_plain_preload`] 同语义，但**只跑
    /// 一次**：增量器是长驻引擎，eqtb/字体表/寄存器分配跨 `compile` 延续
    /// （`edit` 依赖这一点），重复执行 plain.tex 只会重复分配与重定义；格式
    /// 切换（plain ↔ LaTeX）走"重建增量器"而非复用实例）。
    fn run_preload_plain(&mut self) -> Result<()> {
        if !self.preload_plain || self.preload_done {
            return Ok(());
        }
        self.expander.run_source(PLAIN_TEX)?;
        self.preload_done = true;
        Ok(())
    }

    /// 断字模式预载（与 [`Typesetter::run_hyphen_preload`] 同语义，但**只跑
    /// 一次**——理由同 [`Self::run_preload_plain`]：长驻引擎重复执行只会重复
    /// 登记模式表）。
    fn run_preload_hyphen(&mut self) -> Result<()> {
        if !self.preload_hyphen || self.preload_hyphen_done {
            return Ok(());
        }
        self.expander.run_source(HYPHEN_TEX)?;
        self.preload_hyphen_done = true;
        Ok(())
    }

    /// CJK 字体回落（与 [`Typesetter::set_fallback_font`] 同语义；增量路径
    /// 的 install_builder 同步到 NodeBuilder）。
    pub fn set_fallback_font(&mut self, name: Option<String>) {
        self.fallback_font = name;
    }

    /// 注入 VFS 后端（`\input`/`\write` 等副作用原语的文件接口）。
    ///
    /// 裹一层 [`WriteJournal`]：回滚点能快照/还原 `\immediate\write` 的落盘
    /// 字节（见本文件顶部 VFS 日志注释与第十九刀形状 D）。
    pub fn set_vfs(&mut self, vfs: Box<dyn ntex_io::Vfs>) {
        let journal = std::rc::Rc::new(std::cell::RefCell::new(WriteJournal::new(vfs)));
        self.vfs_journal = Some(std::rc::Rc::clone(&journal));
        self.expander
            .set_vfs(Box::new(JournalVfs(std::rc::Rc::clone(&journal))));
    }

    /// 当前 VFS 写侧快照（无注入 VFS / 无写路径 → `None`/空）。
    fn vfs_snapshot(&self) -> Option<VfsSnapshot> {
        self.vfs_journal.as_ref().map(|j| j.borrow_mut().snapshot())
    }

    /// 把 VFS 写侧还原到快照（无注入 VFS → 空操作）。
    fn vfs_restore(&self, snap: Option<&VfsSnapshot>) -> Result<()> {
        match (self.vfs_journal.as_ref(), snap) {
            (Some(j), Some(s)) => j.borrow_mut().restore(s),
            _ => Ok(()),
        }
    }

    /// 当前段列表（切段结果）。
    pub fn segments(&self) -> &[String] {
        &self.segments
    }

    /// 最近一次 `compile`/`edit` 的增量统计。
    pub fn stats(&self) -> IncrementalStats {
        self.stats
    }

    /// 最近一次 `edit` 重放中各段的缓存拒绝原因（`None` = 复用了缓存，或该段
    /// 本就无可复用缓存）。
    ///
    /// **就地**判定：原因在重放到该段前一刻记录（活状态随重放推进），离线事后
    /// 推断会拿到过期状态下的原因。
    pub fn last_rejects(&self) -> &[Option<&'static str>] {
        &self.rejects
    }

    /// 全量编译（首次/重建缓存）：切段 → 逐段执行并记录边界检查点与贡献缓存
    /// → 收尾冲页 → 页面。
    pub fn compile(&mut self, source: &str) -> Result<CompileOutput> {
        // 上一轮作业以 `\end` 收尾 → `ended` 标志会让主循环立即停（tex.web
        // final_cleanup 的终结信号），本轮各段全部不执行 → **恒 0 页**。
        // 长驻实例（studio 每次编辑重编译、`compile` 重建段缓存）必须复位；
        // 收尾清理已由上一轮 `finish_doc` 完成，格式状态按 TeX 语义保留。
        if self.expander.is_ended() {
            self.expander.clear_ended();
        }
        self.segments = segmentize(source);
        let n = self.segments.len();
        self.bounds = (0..=n).map(|_| None).collect();
        self.cache = (0..n).map(|_| None).collect();
        self.output_routine = false;
        self.rejects = vec![None; n];
        self.stats = IncrementalStats::default();
        // 格式开关先落引擎（与 `Typesetter::typeset*` 同序）：UTF-8 输入要在
        // 任何源文本之前生效；plain 预载要在段 0 之前跑完——两者都属于段 0 的
        // 边界状态。**顺序不可换**：`install_builder` 同时挂字体加载器与 sink，
        // 预载（plain.tex 通篇 `\font` 定义）必须先有加载器，否则全部字体落
        // nullfont（页号打印报 "no 1 in font nullfont"，2026-09-19 踩过）。
        self.apply_utf8_input();
        self.install_builder();
        self.run_preload_plain()?;
        // LaTeX fmt 路径的断字表补种（与 `Typesetter` 同序：同属段 0 之前的
        // 边界状态，且必须在 install_builder 之后——`\patterns` 事件要有 sink）。
        self.run_preload_hyphen()?;
        self.capture_boundary(0, true, None);
        if self.spec_enabled {
            // M6 投机窗口路径（RFC-5 §3）：输出与下方顺序路径逐位一致。
            self.run_segments_speculative()?;
        } else {
            // 段 0 的 pre 与**刚捕获**的段 0 回滚点 expand 半边是同一状态，直接
            // 共享（M5 阶段六第五刀）；此后每段的 pre 共享上一执行段的 post——
            // 段背靠背执行，二者是同一条活状态线，免掉每段一次整份捕获。
            let mut prev_post = self.bounds[0]
                .as_ref()
                .and_then(|b| b.rollback.as_ref())
                .map(|rp| std::rc::Rc::clone(&rp.exp));
            for j in 0..n {
                match self.execute_segment_with(j, prev_post.take()) {
                    Ok(post) => prev_post = Some(post),
                    Err(e) => {
                        // 段执行出错：本轮止于此段，其后各段边界不再反映当前文档状态
                        // ——撤销它们的回滚点（后续 `edit` 退到更早的回滚点重放）。
                        self.invalidate_rollback_after(j);
                        return Err(e);
                    }
                }
            }
        }
        self.finish_doc()
    }

    /// 编辑第 `index` 段并增量重生（单路径：回滚到段前 → 重放）。
    ///
    /// 回滚点：编辑段之前**最近的回滚点**边界（复用段只按 [`ROLLBACK_EVERY`]
    /// 间隔留回滚点，见 [`DocBoundary`]）——回滚点之前的段缓存原样保留（页面
    /// 由前缀不变式保证逐位一致，不重排）；回滚点与编辑段之间的段随重放补齐
    /// （可复用的重注入，其余重算，代价 ≤ [`ROLLBACK_EVERY`] 段）。
    /// 被编辑段必算；其后各段按 [`Self::reuse_verdict`] 判定复用缓存节点流
    /// （页面装配重跑）或照常执行。
    pub fn edit(&mut self, index: usize, new_text: &str) -> Result<CompileOutput> {
        let n = self.segments.len();
        if index >= n {
            return Err(Error::invalid_input(format!(
                "段下标 {index} 越界：当前文档共 {n} 段"
            )));
        }
        let start = (0..=index)
            .rev()
            .find(|&i| {
                self.bounds[i]
                    .as_ref()
                    .is_some_and(|b| b.rollback.is_some())
            })
            .ok_or_else(|| {
                Error::invalid_input("无段边界检查点：请先 compile() 全文编译")
            })?;
        self.segments[index] = new_text.to_owned();
        let mut restarts = 0usize;
        self.stats = IncrementalStats::default();
        self.rejects = vec![None; n];
        // 1) 回滚到段 start 前（expand 检查点整体还原 + 排版状态整体还原 +
        //    shipped 截断——之后页面的逐位一致由重放重新装配保证）。
        incr_timed!(19, {
        {
            // 借而非克隆回滚点的 layout（原先把 `LayoutBoundary` 整份克隆一次，
            // `restore_full` 内部再克隆 `self.builder` —— 两次整份 builder 深拷贝，
            // 第二十八刀实测占改正文增量 ~5%）：`bounds` 与 `expander` 是互不
            // 相干的字段，直接分字段借用即可，回滚点本体留在 `bounds[start]` 供
            // 后续 edit 复用。
            let (exp, vfs) = {
                let rp = self.bounds[start]
                    .as_ref()
                    .and_then(|b| b.rollback.as_ref())
                    .expect("上方已筛选回滚点");
                (std::rc::Rc::clone(&rp.exp), rp.vfs.clone())
            };
            exp.restore_to(&mut self.expander);
            self.bounds[start]
                .as_ref()
                .and_then(|b| b.rollback.as_ref())
                .expect("上方已筛选回滚点")
                .layout
                .restore_full(sink_builder(&mut self.expander));
            // VFS 写侧先按回滚点还原，再重放——前段写保留，重放段只写一次。
            self.vfs_restore(vfs.as_ref())?;
        }
        });
        // UTF-8 输入默认与全量入口同口径（用户源里显式的 \utfinputmode=0 仍
        // 后写覆盖）。**放在回滚之后**：回滚把 expander 整体还原成检查点时刻的
        // 状态（含 \utfinputmode），入口的 apply 必须先于本次重放、后于还原。
        // plain 预载**不**在 edit 重跑：它属于 compile 建立的初始状态，重跑会
        // 把宏重复定义进已被检查点引用的状态。
        self.apply_utf8_input();
        // 2) 从 start 起重放。链偏差随重放推进（expand 层 SegmentEngine 同款，
        //    阶段五）：入口回滚后活状态即旧链上"段 start 前"的状态，先对
        //    `record_exp(start)` 捕获一次；此后**只在执行段之后**重算——
        //    复用段不执行（同步态归零 / 偏差态段状态中性不变），逐段判定的
        //    全量状态扫描由此免掉，各缓存段只查"偏差集 ∩ 依赖"。
        //    参照取该段**旧** post（覆盖缓存前取）：它与下一段旧 `record_exp`
        //    同源（段背靠背执行，两快照同状态），正是下一段缓存成立的准绳。
        //    偏差只在**参照快照与段 `record_exp` 同一份（`Rc` 身份）时**成立：
        //    跨轮缓存刷新会造出「前段已刷新、本段仍旧值」的代际接缝，参照状态
        //    与段录制段前状态分叉即偏差少报（该段被误判同步态 → 注入旧代节点流
        //    / 整体还原旧 post 冲掉活改动）。`delta_ref` 记录捕获参照，循环顶部
        //    按身份校验、不符即对段 `record_exp` 重算一次（M5 阶段六第十五刀，
        //    review P0）。同轮相邻段录制的 `record_exp` 与上一段 `record_post`
        //    共享 `Rc`，链内身份恒等 → 热路径零额外扫描。
        let mut delta_ref: Option<std::rc::Rc<StateSnapshot>> =
            self.cache[start].as_ref().map(|c| std::rc::Rc::clone(&c.record_exp));
        let mut delta = delta_ref
            .clone()
            .map(|re| incr_timed!(8, self.chain_delta(&re)));
        // 活状态的共享快照（"下一执行段的 pre"）：段背靠背执行 ⇒ 上一执行段的
        // `record_post` 就是本段的段前状态，直接 `Rc` 共享，免一次整份捕获
        // （M5 阶段六第五刀）。入口不给 hint——回滚后活状态虽等于回滚点快照，
        // 但那一步的"还原 ≡ 快照"不在本刀承诺面内，保守捕获一次（每轮至多
        // 一次，正确性优先）。
        let mut prev_post: Option<std::rc::Rc<StateSnapshot>> = None;
        for j in start..n {
            // 参照对齐（review P0）：偏差只在参照快照与该段**录制段前**快照为
            // 同一份（`Rc` 身份）时成立。跨轮缓存刷新会造出代际接缝——前段已刷
            // 新（新宏值）、本段仍旧代时，沿用入口偏差会把偏差集锚在错误参照上
            // （少报 → 本段被误判同步态 → 注入旧代节点流 / 整体还原旧 post 冲掉
            // 重放链上的改动）。身份不符即按段 `record_exp` 重算一次；同轮相邻段
            // 的 `record_exp` 与上一段 `record_post` 共享 `Rc`，链内零额外扫描。
            let stale_ref = match (delta_ref.as_ref(), self.cache[j].as_ref()) {
                (Some(r), Some(c)) => !std::rc::Rc::ptr_eq(r, &c.record_exp),
                _ => false,
            };
            if stale_ref {
                let reference = self.cache[j]
                    .as_ref()
                    .expect("上方已判 Some")
                    .record_exp
                    .clone();
                self.stats.delta_realigns += 1;
                delta = Some(incr_timed!(8, self.chain_delta(&reference)));
                delta_ref = Some(reference);
            }
            // 仅测试：复核「携带的 delta == 对本段录制段前快照的实差」（review
            // P0 前提）。上一步已按 `record_exp` 对齐或身份相符，这里逐维度全量
            // 对拍；参照漂移即红（见 `incr_strict_link`）。
            #[cfg(test)]
            if INCR_STRICT_LINK.with(|c| c.get()) {
                if let (Some(d), Some(c)) = (delta.as_ref(), self.cache[j].as_ref()) {
                    let recheck = ChainDelta::capture(&self.expander, &c.record_exp);
                    assert_eq!(
                        (
                            d.value_differs,
                            d.control_differs,
                            &d.slots,
                            &d.reg_changes,
                            &d.param_changes,
                            d.param_global,
                        ),
                        (
                            recheck.value_differs,
                            recheck.control_differs,
                            &recheck.slots,
                            &recheck.reg_changes,
                            &recheck.param_changes,
                            recheck.param_global,
                        ),
                        "链偏差参照漂移：段 {j} 携带偏差与 record_exp 实差不等"
                    );
                }
            }
            // 判定：被编辑段 / 无缓存 → 必算；定义了 `\output` 的文档只有
            // 值状态与排版副作用**双中性**的段可复用（注入后执行例程，见下）；
            // 其余按复用判定。
            let outcome: std::result::Result<ReuseVerdict, &'static str> = if j == index {
                Err("被编辑段（必算）")
            } else if self.cache[j].as_ref().is_some_and(|c| {
                c.late_param
                    || c.late_insert_regs.iter().any(|idx| {
                        sink_builder(&mut self.expander)
                            .page_state
                            .used_insert_classes
                            .contains(idx)
                    })
            }) {
                // 段内先出材料、后改排版参数（`\vsize`/`\topskip`…）：注入只能
                // 整段用一套参数镜像，先前材料会用错页目标/页首胶水（第二十刀
                // review P1 探针）。保守执行，参数变更全部在材料之前（头定义）
                // 的段仍走播种通道。
                Err("段内材料之后变更排版参数：注入无法按时点复现")
            } else if self.output_routine {
                match delta.as_ref() {
                    Some(d) => incr_timed!(7, self.output_reuse_verdict(j, d)),
                    None => Err("无链偏差基准（此前各段无旧缓存，保守重算）"),
                }
            } else if self.cache[j].is_none() {
                Err("无缓存（合并段 / 前轮执行止于此段之前）")
            } else {
                match delta.as_ref() {
                    Some(d) => incr_timed!(7, self.reuse_verdict(j, d)),
                    None => Err("无链偏差基准（此前各段无旧缓存，保守重算）"),
                }
            };
            let verdict = match outcome {
                Ok(v) => v,
                Err(reason) => {
                    self.rejects[j] = Some(reason);
                    let old_neutral = self.cache[j].as_ref().is_some_and(|c| c.state_neutral);
                    let reference = self.cache[j]
                        .as_ref()
                        .map(|c| c.record_post.clone())
                        .or_else(|| {
                            self.cache
                                .get(j + 1)
                                .and_then(|c| c.as_ref())
                                .map(|c| c.record_exp.clone())
                        });
                    match self.execute_segment_with(j, prev_post.take()) {
                        Ok(post) => prev_post = Some(post),
                        Err(e) => {
                            // 段执行出错：本轮重放止于此段，其后各段边界不再反映
                            // 当前文档状态——撤销它们的回滚点，后续 `edit` 退到更早
                            // 的回滚点重放（不会用到过期状态）。
                            self.invalidate_rollback_after(j);
                            return Err(e);
                        }
                    }
                    // Both old and newly executed segments are state neutral in the
                    // value/slot/output-visible control dimensions used by ChainDelta.
                    // The live-vs-old-chain difference therefore stays unchanged.
                    // Keep the old post reference fallback for missing caches.
                    if !(old_neutral
                        && self.cache[j].as_ref().is_some_and(|c| c.state_neutral)
                        && delta.is_some())
                    {
                        delta = reference
                            .as_ref()
                            .map(|r| incr_timed!(8, self.chain_delta(r)));
                        delta_ref = reference;
                    } else {
                        // 双中性：偏离量不变，但参照推进到该段**旧** `record_post`
                        // ——与旧 `record_exp` 状态一致（旧中性），旧链相邻段的
                        // `record_exp` 与它共享 `Rc`（参照身份链得以续上）。
                        delta_ref = reference;
                    }
                    continue;
                }
            };
            self.rejects[j] = None;
            // 复用 = 缓存节点流重新注入（行盒免重排）+ 页面装配重跑。
            let restore_cached_marks = {
                let cache = self.cache[j].as_ref().expect("已判可复用");
                cache.page_resets > 0
                    || cache.deps.dynamic_cs
                    || match cache.deps_flags {
                        Some(flags) => flags.marks_writer,
                        None => self.deps_touch_cs(&cache.deps, MARKS_WRITER_CS),
                    }
            };
            let contrib = incr_timed!(9, self.cache[j].as_ref().expect("已判可复用").contrib.clone());
            // `\output` 复用：注入前留 builder 守卫——页面可能在段**中途**填满
            // （录制时该段无点火，编辑改变页高后可能跨页），检出即回退到守卫并
            // 改走执行路径。注入只动 builder、不动 expander，守卫是一次 `Clone`
            // （深字段 Rc/Arc 共享，页面 ≤1 页）。
            let guard = (verdict == ReuseVerdict::OutputSynced)
                .then(|| sink_builder(&mut self.expander).clone());
            let mut mid_segment_fire = false;
            // 同步态复用后需要写回边界的 marks（见
            // [`Self::refresh_boundary_after_reuse`]）。
            let mut live_marks_boundary: Option<MarksSnapshot> = None;
            // 段后排版边界（注入前用它的参数镜像、注入后整体对齐）。
            let post_side = self
                .bounds
                .get(j + 1)
                .and_then(|b| b.as_ref())
                .map(|b| &b.side);
            incr_timed!(10, {
                let b = sink_builder(&mut self.expander);
                // 注入前先把页构建器可见的参数面与 insert 寄存器镜像推到该段**执行后**的值：缓存
                // 节点流是段内执行时产出的（`\vsize`/`\hsize`/罚分那时已生效），
                // 在段前参数下注入会让页构建器按旧目标断页——首段混头定义与
                // 正文时页目标还是 0，每个行盒各断出一张零高页（第二十刀 fuzz
                // 现场 `base=2 / edit=6`，前 5 页 height=0）。页面簿记仍等注入
                // 结束整体对齐（见下 `restore_side_effects`）。
                if let Some(side) = post_side {
                    if verdict != ReuseVerdict::OutputSynced {
                        // 依赖判定复用（DepsCleared）段状态中性 ⇒ 净状态不变（段内
                        // 可能临时写过并已恢复），insert 镜像保持活值（编辑过的
                        // 无关类不能回写旧快照）。
                        incr_timed!(13, b.seed_params_for_injection(side, verdict == ReuseVerdict::Synced));
                    }
                }
                let total = contrib.len();
                incr_timed!(14, {
                    for (i, node) in contrib.into_iter().enumerate() {
                        incr_timed!(12, b.append(node));
                        // `\output` 文档：该段录制时无页面点火（`side_neutral` 前提），
                        // 注入时编辑已改变页高——若页面在本段节点流**中途**填满，剩余
                        // 节点是在例程未执行的状态下产出的；全量语义会先执行例程再产出
                        // 后续 token。检出即回退（见下）。
                        if verdict == ReuseVerdict::OutputSynced
                            && i + 1 < total
                            && !b.page_state.pending_pages.is_empty()
                        {
                            mid_segment_fire = true;
                            break;
                        }
                    }
                });
                // 排版副作用字段对齐到该段执行后的样子（主列表/页面构建器/
                // shipped 保留注入重算的结果）。输出例程路径例外：段内本无例程
                // 点火（双中性前提），注入可能新点火例程，活副作用即权威。
                if verdict != ReuseVerdict::OutputSynced {
                    let live_marks =
                        (!restore_cached_marks).then(|| incr_timed!(16, MarksSnapshot::capture(b)));
                    let side = &self
                        .bounds
                        .get(j + 1)
                        .and_then(|b| b.as_ref())
                        .ok_or_else(|| Error::invalid_input("无段后排版边界检查点"))?
                        .side;
                    incr_timed!(15, b.restore_side_effects(side, verdict == ReuseVerdict::Synced));
                    if let Some(marks) = live_marks {
                        live_marks_boundary = Some(marks.clone());
                        incr_timed!(16, marks.restore_into(b));
                    }
                }
            });
            if mid_segment_fire {
                // 段内中途点火：回退到段前 builder，改走执行路径重新产出该段。
                // **不重放前段**——前段执行的 `\write`/`\message` 已落到 VFS/转录，
                // 重放会重复写出（Codex review P1-2）；expand 状态未被注入触碰，
                // `prev_post` 仍是本段合法的段前快照。
                let b = sink_builder(&mut self.expander);
                let seen = b.leaders_seen;
                *b = guard.expect("OutputSynced 已留守卫");
                b.leaders_seen |= seen;
                self.rejects[j] = Some("段内输出例程点火（回退执行路径）");
                restarts += 1;
                let old_neutral = self.cache[j].as_ref().is_some_and(|c| c.state_neutral);
                let reference = self.cache[j]
                    .as_ref()
                    .map(|c| c.record_post.clone())
                    .or_else(|| {
                        self.cache
                            .get(j + 1)
                            .and_then(|c| c.as_ref())
                            .map(|c| c.record_exp.clone())
                    });
                match self.execute_segment_with(j, prev_post.take()) {
                    Ok(post) => prev_post = Some(post),
                    Err(e) => {
                        self.invalidate_rollback_after(j);
                        return Err(e);
                    }
                }
                if !(old_neutral
                    && self.cache[j].as_ref().is_some_and(|c| c.state_neutral)
                    && delta.is_some())
                {
                    delta = reference
                        .as_ref()
                        .map(|r| incr_timed!(8, self.chain_delta(r)));
                }
                // 参照与 `delta` 同源：重算时即捕获参照；双中性沿用旧偏差时
                // 旧 `record_post` 与旧 `record_exp` 同状态（中性），参照身份
                // 链续上（`None` 则两者同置空）。
                delta_ref = reference;
                continue;
            }
            if verdict == ReuseVerdict::OutputSynced {
                // 注入完成：若页面填满（编辑把断点前移/后移都可能），按全量语义
                // 执行输出例程——`\output` 改动的页号链/寄存器是这一轮的**新**
                // 事实，不能回写录制时的旧 post。链偏差按与旧 post 的实差重建：
                // 例程未改状态则仍为空（后续段照常同步复用），改了就收紧后续闸。
                //
                // 但**例程没点火且 housekeeping 未改状态时不得重扫**：注入只动
                // builder、不动 expander；`run_pending_output()` 在无待执行页时
                // 只剩 tex.web 收尾 housekeeping（消费 ship_out 旗标、可能清
                // `\deadcycles`、复位 `output_prev_count`），这两项不在 eqtb 槽里，
                // 用一对廉价标量即可证明 expander 状态未变（~ns 级）。此前每段
                // 付一次全量扫描（41 段文档实测 ~0.9ms/次，占增量编辑 ~19%），
                // 是纯开销。
                //
                // 判「点火」不能只看 `pending_pages` 为空（review P1）：
                // housekeeping 也可能改 `\deadcycles`/`output_prev_count`，改了
                // 就照例程点火同路重扫。
                let pending_before = !sink_builder(&mut self.expander)
                    .page_state
                    .pending_pages
                    .is_empty();
                let house_before = self.expander.output_housekeeping_state();
                if let Err(e) = self.expander.run_pending_output() {
                    self.invalidate_rollback_after(j);
                    return Err(e);
                }
                let house_changed =
                    self.expander.output_housekeeping_state() != house_before;
                let post = self.cache[j]
                    .as_ref()
                    .expect("已判可复用")
                    .record_post
                    .clone();
                if pending_before || house_changed {
                    let d = incr_timed!(8, self.chain_delta(&post));
                    if d.is_empty() {
                        // 活状态 == 旧 post：下一执行段的 pre 直接共享该快照。
                        prev_post = Some(std::rc::Rc::clone(&post));
                    } else {
                        // 例程按本轮内容改过状态：活状态没有对应快照，下一执行段
                        // 只能自行捕获（陈旧 hint 会把错的 pre 写进缓存）。
                        prev_post = None;
                    }
                    delta = Some(d);
                }
                // else：例程与 housekeeping 都没动 expander——`delta` 与
                // `prev_post` 都保持入口值。**不能**把旧 `post` 顶给 `prev_post`
                // （review P0）：入口 `delta` 的参照是重放链上更早的录制快照，
                // 空偏差只证明活状态等于**该参照**，不证明等于本段的旧
                // `record_post`——跨轮缓存刷新的"前段已更新、本段仍旧值"代际
                // 接缝会让两者分叉（`state_neutral` 只覆盖段内 pre/post，不覆盖
                // 相邻段之间）。`prev_post` 若为 `Some`，其快照恒等于活状态
                // （只有执行段/整体还原会改它），继续沿用即可。
                //
                // 参照则可推进：本段判定已闸 `state_neutral` ⟹ `record_post` 与
                // `record_exp` 状态一致，而入口参照与 `record_exp` 身份相同
                // （循环顶部校验）⟹ 空/非空偏差在 `record_post` 上同样成立。
                delta_ref = Some(post);
            }
            if verdict == ReuseVerdict::Synced {
                // 同步态：活状态与录制时段前状态精确一致 → 执行必然复现，推进
                // 到**录制时**的段后状态。段状态中性（pre ≈ post，执行本不改
                // 状态——含对输出可见的控制态）时活状态已是对的状态，整体还原
                // 是纯开销——expand 层同款短路。链偏差随之归零（活状态 == 旧链
                // 下一段的段前状态）。
                //
                // 中性口径必须覆盖控制态（P1-1）：只比值状态 + eqtb 时，
                // `\tracingcommands` 改 `shown_trace_mode` 的段会被判中性 →
                // 不还原 → 活控制态停在旧值，而下方 `exp_hint` 仍把旧
                // `record_post` 塞进回滚点，下一轮 edit 回滚即恢复旧段的转录
                // 模式记忆。纳入控制态后，此类段非中性 → 这里把活状态整体
                // 还原成 post（控制态一并推进），回滚点共享才是精确的。
                let (neutral, post) = {
                    let c = self.cache[j].as_ref().expect("已判可复用");
                    (c.state_neutral, &c.record_post)
                };
                if !neutral {
                    post.clone().restore_to(&mut self.expander);
                    // 活状态此刻 == 该段旧 post：下一执行段的 pre 直接共享它
                    // （中性段不还原，活状态本就未变，`prev_post` 继续成立）。
                    prev_post = Some(std::rc::Rc::clone(post));
                }
                // `ChainDelta::empty` 是 ntex-core 的 crate 内构造器；这里按
                // 公开字段直接构造零偏差（值状态一致 + 无变化槽 + 输出可见
                // 控制态一致）。
                delta = Some(ChainDelta {
                    value_differs: false,
                    reg_changes: Default::default(),
                    param_changes: Default::default(),
                    param_global: false,
                    slots: std::collections::HashSet::new(),
                    control_differs: false,
                });
            }
            // 参照推进（Synced 与偏差复用共用）：Synced 非中性段已整体还原成
            // post，偏差复用则判定已闸 `state_neutral`——两种情形下本段旧
            // `record_post` 都与活状态/入口参照状态一致。推进过去让下一段顶部
            // 的身份校验命中（旧链相邻段的 `record_exp` 与它共享 `Rc`），
            // 跨代接缝则由身份不符触发重算。
            if delta.is_some() {
                if let Some(c) = self.cache[j].as_ref() {
                    delta_ref = Some(std::rc::Rc::clone(&c.record_post));
                }
            }
            // 偏差路径（依赖判定通过）：段状态中性（判定已闸）→ 执行本不改
            // expand 状态，活状态即该段执行后的正确状态，**链偏差不变**；
            // **不能**还原旧 post——会把偏差槽（被改宏体）的新值冲掉。
            // 段后边界刷新为活状态：排版半边断页点已变；偏差路径下 expand 半边
            // 也随活状态走——旧链快照不再是当前文档状态，后续 `edit` 回滚到它
            // 会丢掉偏差槽新值（回滚点按间隔稀疏化，见 [`DocBoundary`]）。
            //
            // 同步态：非中性段已在上面整体还原成 post、中性段与 post 输出等价
            // （控制态亦同，见 `state_neutral` 口径），边界 expand 半边直接共享
            // 该快照；偏差路径（依赖判定通过）执行本不改状态，活状态 == 上一执行
            // 段的 `record_post`（`prev_post`），同样直接共享。两者都免一次整份
            // 捕获（M5 阶段六第五刀）。
            // 回滚点的 expand 半边必须是**活状态**快照：`prev_post` 若为
            // `Some`，其快照恒等于活状态（只有执行段/整体还原会改它——非中性
            // 段已在上面整体还原并把它推进成 `record_post`，中性段活状态未变）；
            // 为 `None` 时宁可真捕获一次。**不能**无条件共享
            // `cache[j].record_post`（review P0 同款缺口的既有形态）：空偏差
            // 只证明活状态等于重放链上更早的参照，不证明等于本段录制时的 post
            // ——跨轮缓存刷新会让"前段已更新、本段仍旧值"的代际接缝出现，
            // 中性段不还原时两者分叉，回滚点带旧状态 = 后续 `edit` 回滚丢掉
            // 重放链上的宏改动。
            let exp_hint = prev_post.clone();
            if verdict == ReuseVerdict::OutputSynced {
                incr_timed!(11, self.capture_boundary(j + 1, false, exp_hint));
            } else {
                incr_timed!(
                    20,
                    self.refresh_boundary_after_reuse(
                        j + 1,
                        exp_hint,
                        live_marks_boundary,
                        verdict == ReuseVerdict::DepsCleared,
                    )
                );
            }
            self.stats.reused += 1;
        }
        let out = incr_timed!(18, self.finish_doc())?;
        self.stats.restarts = restarts;
        Ok(out)
    }

    /// 安装 NodeBuilder（自动分页）并同步参数镜像；挂 TFM 字体加载器。
    ///
    /// 与 [`Typesetter::install_builder`] 同款镜像：参数、muskip 寄存器
    /// （fresh 引擎为 0——NodeBuilder 的 3mu/4mu/5mu 默认值必须被覆盖，否则
    /// 数学间距与全量路径不一致）、FontId → cs 名表。
    fn install_builder(&mut self) {
        if let Fonts::Tfm(table) = &self.fonts {
            self.expander
                .set_font_loader(Box::new(TfmLoader { table: table.clone() }));
        }
        let mut builder = NodeBuilder::with_pagination(self.fonts.clone(), true);
        builder.font_cs_names = self.expander.font_cs_names_ref().clone();
        builder.math_state.muskip_params = self.expander.muskip_registers();
        builder.math_state.muskip_is_mu = [true; 3];
        builder.sync_params(self.expander.params_ref());
        // .fmt 恢复的镜像（与 [`Typesetter::install_builder`] 同款，缺一即错位）：
        // - 页号链 \count0..9：不经 count_changed 事件，只能从 fmt 初值播种；
        // - 当前字体：不播种则 pass2 首段字符落 nullfont；
        // - \output 是否已定义：LaTeX 的 \@outputpage 会被绕过。
        builder.page_state.page_counts = self.fmt_page_counts;
        builder.current_font = FontId(self.fmt_current_font);
        builder.page_state.output_defined = self.expander.output_defined();
        // \sfcode 默认（大写 999）与全量路径 install_builder 同源，否则增量
        // 段与全量段的大写-标点空格因子钳制不一致（见 init_sfcodes 文档）。
        init_sfcodes(&mut builder);
        builder.set_fallback_font_name(self.fallback_font.clone());
        self.expander.set_sink(Box::new(builder));
    }

    fn builder_mut(&mut self) -> &mut NodeBuilder {
        sink_builder(&mut self.expander)
    }

    /// 排版器是否处于"干净段边界"（垂直模式、无进行中段落/盒子/数学/组）。
    /// 复用判定的 shape 条件与 execute_segment 的缓存有效性共用；
    /// 判定体在 [`NodeBuilder::is_shaped`]（M6 投机段共用同一事实源）。
    fn builder_shaped(&mut self) -> bool {
        sink_builder(&mut self.expander).is_shaped()
    }

    /// 链偏差捕获（`ChainDelta::capture` 的唯一入口）：顺带累计诊断计数
    /// [`IncrementalStats::delta_captures`]——全量状态扫描是编辑成本的大头，
    /// 任何"已知无写入"的路径都不应经这里付费（见 `OutputSynced` 无点火分支）。
    fn chain_delta(&mut self, reference: &std::rc::Rc<StateSnapshot>) -> ChainDelta {
        self.stats.delta_captures += 1;
        ChainDelta::capture(&self.expander, reference)
    }

    /// 段 `j` 的缓存复用判定（`Err(原因)` = 不可复用，须照常执行）。
    ///
    /// 复用 = 缓存节点流重新注入（行盒免重排）+ 页面装配重跑。按序判定，任一
    /// 不成立即重算：
    ///
    /// 1. **段边界干净**（expand 无悬挂构造 + 排版器垂直模式、无进行中段落/盒/
    ///    数学/组）；
    /// 2. **活 expand 状态相对旧链的偏差**（重放循环携带的 `delta`，参照 =
    ///    该段**录制时**的段前状态）——不能对照 `bounds[j]`：重放执行前一段后
    ///    `bounds[j]` 已刷新成当前文档的新状态（改 `\hsize` 等参数的编辑会漏检），
    ///    录制状态才是该缓存成立的准绳。偏差为空 → 同步态
    ///    （[`ReuseVerdict::Synced`]，执行必然复现同一输出）；
    /// 3. 偏差非空 → **依赖闸**（expand 层 `cache_reject_reason_inner` 同款）：
    ///    非寄存器值状态偏差（参数/catcode/编码表/流）全局失效；寄存器槽级归因
    ///    （变化寄存器 ∩ 读闭包/写集即重排）；输出可见控制态偏差（转录模式/追踪抑制/诊断行号/`ended`）全局失效；
    ///    段含 `\csname`（动态 cs 名）保守失效；读依赖闭包触及变化槽（该段引用
    ///    的宏被改动）失效；写集触及变化槽失效（跳过会让本应重写的值停留在被改
    ///    值）；段非状态中性失效（偏差下跳过执行不还原旧 post，只有"执行也不改
    ///    状态"才健全）；
    /// 4. **排版半边闸**：活 `NodeBuilder` 副作用字段 ≠ 段前边界（[`main_above_depth`]
    ///    之外的排版上下文：当前字体、参数、marks、盒子寄存器、断字表…）失效
    ///    ——缓存节点流按旧上下文烘焙；
    /// 5. **主列表垂直上下文一致**（[`main_above_depth`]）：缓存里的段首行间胶水
    ///    （`push_box` 插在段落首行前的 baselineskip glue）按录制时上方盒子的深度
    ///    烘焙（宽度 = `\baselineskip − (上盒深度 + 本行高)`；深度看行内有无下行
    ///    字母：无下行字母行深度 0，有则 ~1.94pt）。编辑改动该段之前的内容后
    ///    （行高/深度、合并段、断页移动），上方盒深度漂移则缓存胶水宽度过期——
    ///    复用会把旧宽度注入（如上方盒深度 0 ↔ 127431 差一位即 `\baselineskip`
    ///    胶水宽差整行深度），与全量逐位不一致。
    ///
    /// 任一不成立 → 该段照常执行（重算行盒/胶水，缓存与边界快照随之刷新，后续段
    /// 仍可复用）。
    ///
    /// 阶段五：链偏差 `delta` 由重放循环携带（执行段后重算一次），此处只查表，
    /// 不再做"活状态 vs 录制段前快照"的全量扫描。
    fn reuse_verdict(
        &mut self,
        j: usize,
        delta: &ChainDelta,
    ) -> std::result::Result<ReuseVerdict, &'static str> {
        if !self.expander.boundary_is_clean() {
            return Err("expand 段边界不干净（跨段构造：未闭合组/条件/数学）");
        }
        if !self.builder_shaped() {
            return Err("排版器非干净段边界（进行中段落/盒子/数学/组）");
        }
        let flags = self.verdict_flags(j);
        self.assembly_read_verdict(j, flags)?;
        let cache = self.cache[j].as_ref().expect("调用方已判 Some");
        // 段内 shipout 消费的页面状态（页号链镜像 `\count0..9`、marks、例程
        // 定义）只在**执行**时更新：注入缓存节点流不重放段内赋值，段内写入即
        // 令镜像/例程状态失真——后续任何点击火的页面都会用旧值 ship（页标签
        // DVI bop 计数/`[n]` 转录、marks 轮转、例程分派），而页面盒树仍逐位
        // 一致（fuzz seed 0x4E5458354D354631 round 20 现场：复用含 `\count0`
        // 自增的段后，页 4 标签 2 vs 全量 3）。判据只看 **shipout 可见**状态
        // 是否在段内被改写（`ship_writes`，含宏体间接 marks 写入）：簿记字段
        // （`page_shipped`/`ship_seq`）每次点火必变但注入期装配会重放，拿整份
        // `side_neutral` 当闸会把所有点火段拒掉（复用率塌掉）。
        if cache.ship_writes {
            readdiag_note(
                j,
                cache.deps.dynamic_cs,
                "side effects changed in page-firing segment",
            );
            return Err(
                "段内改写 shipout 可见页面状态（页号链/例程标志/marks 写入，注入不重放）",
            );
        }
        // 旧段曾写 marks 或断页时，录制的段后副作用不能覆盖新入口状态。
        if (cache.page_resets > 0 || flags.marks_writer)
            && cache.tail_pre.marks != MarksSnapshot::capture(sink_builder(&mut self.expander))
        {
            readdiag_note(j, cache.deps.dynamic_cs, "marks writer entry drift");
            return Err("段入口 marks 漂移且本段写入或轮转 marks，须重算");
        }
        // 同步快路也必须验证外部读；其余 I/O 仍拒绝复用。
        self.external_io_verdict(cache, flags)?;
        if delta.is_empty() {
            self.entry_ctx_verdict(j)?;
            // core 的 ValueState 此前不含组恢复，builder 形状可与其失步。
            // 即使 core 已修，仍防御性检查行宽烘焙上下文这一不变量。
            // 直接借 builder 字段比较，不克隆整份 SideEffects（review 建议）。
            let cache_pre = self.cache[j].as_ref().and_then(|c| c.side_pre.as_ref());
            if let Some(pre) = cache_pre {
                let b = sink_builder(&mut self.expander);
                if pre.parshape != b.parshape || pre.parshape_stack != b.parshape_stack {
                    return Err("段入口 \\parshape 偏离录制状态（行宽烘焙上下文漂移）");
                }
            }
            return Ok(ReuseVerdict::Synced);
        }
        if delta.value_differs {
            return Err("值状态变化（非寄存器/非参数类别：catcode/编码表/流）");
        }
        // 参数归因闸（第二十七刀；core `cache_reject_reason_inner` 同款，layout
        // 缓存不存 error 故无「出错段」闸——出错段不进缓存）。
        if delta.param_global {
            return Err("参数变化（未归因参数，全局失效）");
        }
        if reads_touch_param_changes(
            self.expander.intern(),
            self.expander.eqtb().slots(),
            &cache.deps,
            &delta.param_changes,
        ) {
            return Err("读/写闭包触及变化参数（该段引用或写入被改参数）");
        }
        if reads_touch_register_changes(self.expander.intern(), self.expander.eqtb().slots(), &cache.deps, &delta.reg_changes) {
            return Err("读依赖闭包触及变化寄存器（该段引用的寄存器被改动）");
        }
        if writes_touch_register_changes(self.expander.intern(), self.expander.eqtb().slots(), &cache.deps.write_cs, &delta.reg_changes) {
            return Err("写集触及变化寄存器（跳过会让本应重写的值停留在被改值）");
        }
        // 输出可见控制态偏差（转录模式/追踪抑制/诊断行号/`ended`）：缓存转录
        // 按旧控制态录制（expand 层 `cache_reject_reason_inner` 同款闸），复用
        // 即漂移；不做段级归因，全局失效
        if delta.control_differs {
            return Err("输出可见控制态变化（\\tracingcommands 等转录模式，未做段级归因）");
        }
        if cache.deps.dynamic_cs {
            return Err("段含 \\csname（动态 cs 名，保守失效）");
        }
        if reads_touch_slots(
            self.expander.intern(),
            self.expander.eqtb().slots(),
            &cache.deps,
            &delta.slots,
        ) {
            return Err("读依赖闭包触及变化槽（该段引用的宏被改动）");
        }
        if writes_touch_slots(self.expander.intern(), &cache.deps.write_cs, &delta.slots) {
            return Err("写集触及变化槽（跳过会让本应重写的值停留在被改值）");
        }
        if !cache.state_neutral {
            return Err("段有状态副作用（有偏差时跳过不还原 post，不能跳过执行）");
        }
        {
            // 与**录制时**的段前上下文比（`cache.side_pre`），不是 `bounds[j].side`
            // ——后者在重放中已被前段的 `capture_boundary` 刷成本轮活状态，比较
            // 恒真（Codex review B1：`\topmark` 等装配状态读取会漏过）。
            let pre = match cache.side_pre.as_ref() {
                Some(p) => p,
                None => return Err("无录制时段前排版上下文（投机采纳段，保守执行）"),
            };
            incr_timed!(22, {
            let b = sink_builder(&mut self.expander);
            let insert_classes =
                insert_classes_for_reuse(&b.page_state.used_insert_classes, &cache.contrib);
            if !pre.matches_live(b, &insert_classes) {
                return Err("排版上下文偏离录制时段前状态（字体/参数/marks/盒子/页号链/断字表）");
            }
            });
        }
        incr_timed!(25, self.entry_ctx_verdict(j))?;
        Ok(ReuseVerdict::DepsCleared)
    }

    /// 读依赖**闭包**（段文本引用 → 当前宏体 / `\let` 别名，逐层）是否触及
    /// `names` 中的任一控制序列。
    ///
    /// `lex_deps` 只词法扫段文本（不展开）：段调用 `\foo`、`\foo` 的宏体才读
    /// `\pagetotal`/`\input` 时，表层依赖里只有 `foo`——不递归就漏闸（Codex
    /// review P1-2）。遍历口径与 [`reads_touch_slots`] 一致（沿**当前**宏体/别名，
    /// visited 去环）；宏体含 `\csname` 时运行期可构造任意 cs 名（含表中的原语）
    /// → 保守命中。
    fn deps_touch_cs(&self, deps: &SegmentDeps, names: &[&str]) -> bool {
        self.dep_closure(deps).touches(&self.expander, names)
    }

    /// 段 `j` 的闭包六类：录制期已缓存（中性段）直接取；非中性段现算闭包
    /// 分类（与旧逐名单查询同一口径）。
    fn verdict_flags(&self, j: usize) -> DepFlags {
        let cache = self.cache[j].as_ref().expect("调用方已判 Some");
        match cache.deps_flags {
            Some(flags) => flags,
            None => DepFlags::from_closure(&self.dep_closure(&cache.deps), &self.expander),
        }
    }

    /// 计算段读依赖闭包（见 [`DepClosure`]）。
    ///
    /// 遍历口径与 [`reads_touch_slots`] 一致（沿**当前**宏体/别名，visited 去环）。
    /// 段无读依赖时零分配早退；原语另按**值**匹配（`\let\writer=\write` 把原语
    /// 含义复制进新槽 `EqSlot::Primitive`，不是 `EqSlot::Alias`——只按 cs 名匹配
    /// 会漏掉别名段，Codex 终审 P1）。
    fn dep_closure(&self, deps: &SegmentDeps) -> DepClosure {
        if deps.dynamic_cs {
            return DepClosure {
                dynamic: true,
                ..DepClosure::default()
            };
        }
        if deps.read_cs.is_empty() {
            return DepClosure::default();
        }
        let intern = self.expander.intern();
        let slots = self.expander.eqtb().slots();
        let csname = intern.lookup("csname");
        let mut closure = DepClosure::default();
        let mut queue: Vec<u32> = deps
            .read_cs
            .iter()
            .filter_map(|n| intern.lookup(n))
            .collect();
        while let Some(csid) = queue.pop() {
            if !closure.ids.insert(csid) {
                continue;
            }
            match slots.get(csid as usize) {
                // 原语复制（`\let` 别名、`\futurelet` 等）与直接引用等价。
                Some(ntex_core::eqtb::EqSlot::Primitive(p)) => {
                    closure.prims.insert(*p as u16);
                }
                Some(ntex_core::eqtb::EqSlot::Macro(v)) => {
                    if let Some(csn) = csname {
                        if v.value.body.iter().any(|t| t.csid() == Some(csn)) {
                            closure.dynamic = true;
                        }
                    }
                    for t in v.value.body.iter() {
                        if let Some(c) = t.csid() {
                            queue.push(c);
                        }
                    }
                }
                // `\let\a\b`：读 `\a` 即读 `\b` 的当前含义。
                Some(ntex_core::eqtb::EqSlot::Alias(target)) => queue.push(*target),
                _ => {}
            }
        }
        closure
    }

    /// 只放宽入口指纹可判等的尾部与 marks 纯读取；其余装配读取仍保守执行。
    ///
    /// 判据按 [`ASSEMBLY_READ_CS`] 全集**封闭**：不在两个纯读子集里的
    /// 任何装配读取（含未来新增登记项）一律保守执行——清单以后扩表时不会
    /// 因「忘了同步余集」而静默放行。
    fn assembly_read_verdict(
        &mut self,
        j: usize,
        flags: DepFlags,
    ) -> std::result::Result<(), &'static str> {
        if !flags.assembly_any() {
            return Ok(());
        }
        let cache = self.cache[j].as_ref().expect("调用方已判 Some");
        let dynamic_cs = cache.deps.dynamic_cs;
        let expected = cache.tail_pre.clone();
        let page_resets = cache.page_resets;
        // 保守命中的诊断名单只在拒收路径需要（热路径不付现算闭包）。
        let hit_deps = flags
            .assembly_conservative
            .then(|| self.cache[j].as_ref().expect("调用方已判 Some").deps.clone());
        let reads_tail = flags.assembly_tail;
        let reads_marks = flags.assembly_marks;
        if let Some(deps) = hit_deps {
            let closure = self.dep_closure(&deps);
            let conservative_hits: Vec<&str> = ASSEMBLY_READ_CS
                .iter()
                .copied()
                .filter(|n| !TAIL_READ_CS.contains(n) && !MARKS_READ_CS.contains(n))
                .filter(|n| closure.touches(&self.expander, &[*n]))
                .collect();
            readdiag_note(
                j,
                dynamic_cs,
                &format!("conservative hits={conservative_hits:?}"),
            );
            return Err("段读装配状态（页累计量/主列表尾部改写，缓存嵌入录制时读值）");
        }
        let actual = TailReads::capture(sink_builder(&mut self.expander));
        if (reads_tail || reads_marks) && !expected.tail_part_eq(&actual) {
            // 各类拒绝都打同一诊断面（review21 P2-2）：只在保守命中处留痕时，
            // 排查复用率下降看不到指纹漂移/页重置两类。
            //
            // marks 读取也走这一半：`\firstmark`/`\topmark`/`\botmark` 的可见性
            // 是**页作用域**的——文本 marks map 相同时，页累计量/页目标仍可能
            // 漂移，使段内断页点前移、读取落到新页（新页 firstmark 归空）或反之。
            // 页几何判等 + 节点流相同 ⇒ 断页决策相同 ⇒ marks 轮转相同。
            readdiag_note(j, dynamic_cs, "tail fingerprint drift");
            return Err("段读装配状态（主列表尾部/页累计量指纹漂移，缓存读值过期）");
        }
        if reads_marks && !expected.marks_eq(&actual) {
            readdiag_note(j, dynamic_cs, "marks fingerprint drift");
            return Err("段读装配状态（marks 轮转指纹漂移，缓存读值过期）");
        }
        if (reads_tail || reads_marks) && page_resets > 0 {
            // 段内断页的切点按段外最佳断点历史：入口指纹相同也可能切在不同
            // 下标，回投余量与页最近贡献随之不同（Codex review19 P1）——缓存
            // 读值不可信，保守执行。
            readdiag_note(
                j,
                dynamic_cs,
                &format!("page reset in segment (resets={})", page_resets),
            );
            return Err(
                "段读装配状态（段内发生页重置（断页或页目标收紧重建），读取依赖断点历史）",
            );
        }
        Ok(())
    }

    /// 两条复用路径共用的 VFS 闸；宏闭包和 let 别名仍按原语值匹配。
    fn external_io_verdict(
        &self,
        cache: &SegmentCache,
        flags: DepFlags,
    ) -> std::result::Result<(), &'static str> {
        if !flags.external_io_any() {
            return Ok(());
        }
        if flags.external_io_conservative {
            return Err("段触及外部 I/O（\\input/\\write 族，缓存节点流不重放 VFS 读写）");
        }
        if flags.external_input {
            let (journal, want) = match (&self.vfs_journal, &cache.vfs_reads) {
                (Some(journal), Some(want)) if !want.is_empty() => (journal, want),
                _ => return Err("段 \\input 缺少非空 VFS 读指纹，须重算"),
            };
            if !journal.borrow_mut().read_matches(want) {
                return Err("段 \\input 读指纹漂移（文件内容或读取路径改变）");
            }
        }
        Ok(())
    }

    /// `\output` 文档的复用判定：**段状态中性 + 排版副作用中性**，且链偏差
    /// 不触及该段的读/写依赖。
    ///
    /// 与顺序路径的差别只有一处：跳过执行后**不能回写录制的 post**——例程可能
    /// 已按本轮页面内容点火，录制的旧副作用/页号链会把新值冲掉。因此这里比
    /// 顺序路径更严：段执行必须「不改 expand 状态」（`state_neutral`）且「不改
    /// 排版副作用」（`side_neutral`），跳过才与执行等价；链偏差则按顺序路径的
    /// 四闸判（值状态/控制态偏差、`\csname`、读依赖触槽、写集触槽）。
    ///
    /// 注入缓存节点流后若页面填满，调用方按全量语义执行输出例程
    /// （`edit` 的 `OutputSynced` 分支），例程产生的**新**副作用即权威结果。
    fn output_reuse_verdict(
        &mut self,
        j: usize,
        delta: &ChainDelta,
    ) -> std::result::Result<ReuseVerdict, &'static str> {
        if !self.expander.boundary_is_clean() {
            return Err("expand 段边界不干净（跨段构造：未闭合组/条件/数学）");
        }
        if !self.builder_shaped() {
            return Err("排版器非干净段边界（进行中段落/盒子/数学/组）");
        }
        let (state_neutral, side_neutral) = match self.cache[j].as_ref() {
            Some(c) => (c.state_neutral, c.side_neutral),
            None => return Err("无缓存（合并段 / 前轮执行止于此段之前）"),
        };
        let __t0 = std::time::Instant::now();
        let flags = incr_timed!(21, self.verdict_flags(j));
        let __t1 = std::time::Instant::now();
        if std::env::var_os("NTEX_INCR_VERDIAG").is_some() {
            let c = self.cache[j].as_ref().unwrap();
            eprintln!(
                "[verdiag] j={j} seg={:?} slots={} read_cs={} write_cs={} dyn={} deps_flags={} flags={:?} delta_value={} delta_slots={} delta_regs={} delta_params={} delta_global={} delta_ctrl={} vflags_us={} assembly_us={}",
                self.segments[j].chars().take(40).collect::<String>(),
                self.expander.eqtb().slots().len(), c.deps.read_cs.len(), c.deps.write_cs.len(), c.deps.dynamic_cs, c.deps_flags.is_some(), flags,
                delta.value_differs, delta.slots.len(), delta.reg_changes.len(), delta.param_changes.len(), delta.param_global, delta.control_differs,
                __t1.duration_since(__t0).as_micros(), 0
            );
        }
        let __t2 = std::time::Instant::now();
        incr_timed!(24, self.assembly_read_verdict(j, flags))?;
        if std::env::var_os("NTEX_INCR_VERDIAG").is_some() {
            eprintln!("[verdiag] j={j} assembly_us={}", __t2.elapsed().as_micros());
        }
        if let Some(cache) = self.cache[j].as_ref() {
            incr_timed!(24, self.external_io_verdict(cache, flags))?;
        }
        if !delta.is_empty() {
            if delta.value_differs {
                return Err("值状态变化（非寄存器/非参数类别：catcode/编码表/流）");
            }
            if delta.param_global {
                return Err("参数变化（未归因参数，全局失效）");
            }
            if let Some(cache) = self.cache[j].as_ref() {
                if reads_touch_param_changes(
                    self.expander.intern(),
                    self.expander.eqtb().slots(),
                    &cache.deps,
                    &delta.param_changes,
                ) {
                    return Err("读/写闭包触及变化参数（该段引用或写入被改参数）");
                }
            }
            if delta.control_differs {
                return Err("输出可见控制态变化（\\tracingcommands 等转录模式，未做段级归因）");
            }
            if let Some(cache) = self.cache[j].as_ref() {
                if reads_touch_register_changes(self.expander.intern(), self.expander.eqtb().slots(), &cache.deps, &delta.reg_changes) {
                    return Err("读依赖闭包触及变化寄存器（该段引用的寄存器被改动）");
                }
                if writes_touch_register_changes(self.expander.intern(), self.expander.eqtb().slots(), &cache.deps.write_cs, &delta.reg_changes) {
                    return Err("写集触及变化寄存器（跳过会让本应重写的值停留在被改值）");
                }
            }
            let (dynamic_cs, read_touch, write_touch) = {
                let c = self.cache[j].as_ref().expect("调用方已判 Some");
                (
                    c.deps.dynamic_cs,
                    reads_touch_slots(
                        self.expander.intern(),
                        self.expander.eqtb().slots(),
                        &c.deps,
                        &delta.slots,
                    ),
                    writes_touch_slots(self.expander.intern(), &c.deps.write_cs, &delta.slots),
                )
            };
            if dynamic_cs {
                return Err("段含 \\csname（动态 cs 名，保守失效）");
            }
            if read_touch {
                return Err("读依赖闭包触及变化槽（该段引用的宏被改动）");
            }
            if write_touch {
                return Err("写集触及变化槽（跳过会让本应重写的值停留在被改值）");
            }
        }
        if !state_neutral {
            return Err("段状态非中性（\\output 文档跳过执行不还原旧 post，只有「执行也不改状态」才健全）");
        }
        if !side_neutral {
            return Err("段排版副作用非中性（\\output 文档跳过执行需副作用不变）");
        }
        // 活排版上下文必须仍等于该段**录制时**的段前上下文（缓存节点流按旧上下文
        // 烘焙）。比较对象是 `cache.side_pre` 而非 `bounds[j].side`：后者在重放中
        // 已被前段的 `capture_boundary` 刷成本轮活状态，比较恒真（Codex review B1
        // 指出的空洞——`\topmark` 类装配状态读取可以「宏槽/寄存器全不变、本段双
        // 中性」却因断页变化而输出不同）。
        {
            let cache = self.cache[j].as_ref().expect("已判可复用");
            let pre = match cache.side_pre.as_ref() {
                Some(p) => p,
                None => return Err("无录制时段前排版上下文（投机采纳段，保守执行）"),
            };
            incr_timed!(22, {
            let b = sink_builder(&mut self.expander);
            let insert_classes =
                insert_classes_for_reuse(&b.page_state.used_insert_classes, &cache.contrib);
            if !pre.matches_live(b, &insert_classes) {
                return Err("排版上下文偏离录制时段前状态（字体/参数/marks/盒子/页号链/断字表）");
            }
            });
        }
        // 段前遗留待执行页面：全量路径在下一 token 边界先执行例程再产出本段
        // 节点；注入路径先注入节点，顺序不一致，保守拒绝交给执行路径。
        if !sink_builder(&mut self.expander)
            .page_state
            .pending_pages
            .is_empty()
        {
            return Err("段前有待执行的输出页（注入顺序与全量不一致）");
        }
        incr_timed!(25, self.entry_ctx_verdict(j))?;
        Ok(ReuseVerdict::OutputSynced)
    }

    /// 主列表垂直上下文是否与录制时一致（见 [`Self::reuse_verdict`] 条件 5）。
    fn entry_ctx_verdict(&mut self, j: usize) -> std::result::Result<(), &'static str> {
        let want = self.cache[j].as_ref().expect("调用方已判 Some").entry_ctx;
        let cur = main_above_depth(sink_builder(&mut self.expander));
        if cur == want {
            Ok(())
        } else {
            Err("主列表垂直上下文漂移（段首行间胶水按旧深度烘焙）")
        }
    }

    /// 完整捕获段边界（执行段、OutputSynced 或防御回落 → 写入 `bounds[j+1]`）。
    ///
    /// 排版半边快照每段维护（复用判定的对齐源/闸比较面）；回滚点按
    /// [`ROLLBACK_EVERY`] 间隔 + 末段刷新（`force` 用于段 0 与需要精确回滚点的
    /// 场景）。
    ///
    /// `exp_hint`：调用方**已知**该边界处的 expand 状态等于某份既有快照时传入
    /// （执行段之后 = 该段 `record_post`；同步态复用 = 缓存段的 `record_post`
    /// ——非中性段已整体还原、中性段与其输出等价（含控制态），两者同源；
    /// 依赖判定复用 = 上一执行段的 `record_post`，活状态未变），回滚点直接共享
    /// 引用，免一次整份 checkpoint 捕获。无共享源（本轮尚未执行过任何段）时才
    /// 传 `None` 走真捕获。
    fn capture_boundary(
        &mut self,
        at: usize,
        force: bool,
        exp_hint: Option<std::rc::Rc<StateSnapshot>>,
    ) {
        #[cfg(test)]
        boundary_refresh_probe(|p| p.captures += 1);
        let side = incr_timed!(5, sink_builder(&mut self.expander).side_effects());
        let rollback = if force || at % ROLLBACK_EVERY == 0 || at == self.segments.len() {
            let exp = match exp_hint {
                Some(s) => s,
                None => std::rc::Rc::new(StateSnapshot::capture(&self.expander)),
            };
            let layout = incr_timed!(6, LayoutBoundary::capture(self.builder_mut()));
            let vfs = incr_timed!(17, self.vfs_snapshot());
            Some(RollbackPoint { exp, layout, vfs })
        } else {
            None
        };
        #[cfg(test)]
        let __probe_assign = std::time::Instant::now();
        self.bounds[at] = Some(DocBoundary { side, rollback });
        #[cfg(test)]
        append_probe_record(3, __probe_assign.elapsed().as_nanos());
    }

    /// Synced / DepsCleared 复用后原地维护段边界，免整份副作用捕获与边界重装。
    /// `restore_side_effects` 已从旧 side 还原副作用；Synced 只需回写活 marks，
    /// DepsCleared（`keep_live_snapshot`）还须保留未被 restore 改写的活 params
    /// 与 insert_regs。注入不改这两面，刷新时读取恰等于完整捕获的结果。
    /// OutputSynced 的输出例程可能点火，活副作用权威，仍走完整捕获。
    ///
    /// 回滚点仍必须刷新：回滚点之后编辑改变页高/断点，页面构建器当前页已随
    /// 本轮重放变化，旧回滚点不能再用。非密度边界不残留回滚点
    /// （`capture_boundary` 只在相同条件创建）。
    fn refresh_boundary_after_reuse(
        &mut self,
        at: usize,
        exp_hint: Option<std::rc::Rc<StateSnapshot>>,
        marks: Option<MarksSnapshot>,
        keep_live_snapshot: bool,
    ) {
        if self.bounds.get(at).and_then(|b| b.as_ref()).is_none() {
            // 防御：边界缺失（不应发生于正常 compile 后）→ 走完整捕获。
            self.capture_boundary(at, false, exp_hint);
            return;
        }
        let need_rollback = at % ROLLBACK_EVERY == 0 || at == self.segments.len();
        if !need_rollback
            && self.bounds[at]
                .as_ref()
                .is_some_and(|b| b.rollback.is_some())
        {
            // 防御：非密度边界残留回滚点（理论不可达）→ 整份捕获覆盖。
            // 此时 builder 的 marks 已是活值，捕获结果准确。
            self.capture_boundary(at, false, exp_hint);
            return;
        }
        let rollback = need_rollback.then(|| {
            let exp = match exp_hint {
                Some(s) => s,
                None => std::rc::Rc::new(StateSnapshot::capture(&self.expander)),
            };
            let layout = incr_timed!(6, LayoutBoundary::capture(self.builder_mut()));
            let vfs = incr_timed!(17, self.vfs_snapshot());
            RollbackPoint { exp, layout, vfs }
        });
        // 先读 builder，再借 bounds；只复制 restore(false) 明确保留的两面。
        let live_snapshot = keep_live_snapshot.then(|| {
            let b = sink_builder(&mut self.expander);
            (b.params, b.page_state.insert_regs.clone())
        });
        #[cfg(test)]
        let live_side = BOUNDARY_REFRESH_PROBE.with(|p| {
            p.borrow().as_ref().map(|_| sink_builder(&mut self.expander).side_effects())
        });
        #[cfg(test)]
        boundary_refresh_probe(|p| p.refreshes.push((at, keep_live_snapshot, marks.is_some(), need_rollback)));
        let doc = self.bounds[at].as_mut().expect("上方已判边界存在");
        if let Some((params, insert_regs)) = live_snapshot {
            doc.side.params = params;
            doc.side.insert_regs = insert_regs;
        }
        if let Some(marks) = marks {
            marks.write_into_side(&mut doc.side);
        }
        if let Some(rp) = rollback {
            doc.rollback = Some(rp);
        } else {
            debug_assert!(doc.rollback.is_none(), "非回滚密度边界不应残留回滚点");
        }
        #[cfg(test)]
        if let Some(live) = live_side {
            assert_eq!(doc.side, live, "刷新边界 {at} 必须等于完整捕获");
        }
    }

    /// 撤销段 `j` 之后各边界的回滚点（本轮重放未经过它们，内容已过期）。
    fn invalidate_rollback_after(&mut self, j: usize) {
        for b in self.bounds[j + 1..].iter_mut().flatten() {
            b.rollback = None;
        }
    }

    /// 执行第 `j` 段：录制主列表节点流 → 缓存 → 捕获段后边界（无 `pre` 共享
    /// 提示的入口——投机路径与自愈路径用，段前状态照旧整份捕获）。
    fn execute_segment(&mut self, j: usize) -> Result<()> {
        self.execute_segment_with(j, None).map(|_| ())
    }

    /// 执行第 `j` 段，返回该段执行后的 `record_post`（供下一执行段作 `pre`
    /// 共享源）。
    ///
    /// `pre_hint`：调用方**已知**段前活状态等于某份既有快照时传入（上一执行
    /// 段的 `record_post`、`compile` 的段 0 回滚点）——直接共享引用，免一次
    /// 整份 checkpoint 捕获（M5 阶段六第五刀）。`record_post` 恒真捕获。
    fn execute_segment_with(
        &mut self,
        j: usize,
        pre_hint: Option<std::rc::Rc<StateSnapshot>>,
    ) -> Result<std::rc::Rc<StateSnapshot>> {
        // 段缓存只对该段"自含贡献"有效：段执行进入时须无悬挂构造（否则本段是
        // 在吸收前段未闭合段落——录制流跨段，不能代表本段），退出时须回到干净
        // 段边界（否则本段留下的开放段落在后续段才闭合，录制流同样跨段）。
        // 编辑文本不以空行/`\par` 收尾即触发（TeX 语义下与下一段合并成一段）；
        // 合并段的缓存作废，杜绝后续 `edit` 复用错位缓存（M5 阶段三测试锁定：
        // 还原编辑必须回到基线）。
        let dirty_entry = !self.builder_shaped();
        // 段前排版上下文快照：①`side_neutral`（`\output` 文档的复用闸）用它比
        // 执行前后；②缓存保存它作复用判定的**录制时**上下文基准——`bounds[j].side`
        // 会在重放中被前段 `capture_boundary` 刷成本轮活状态，与它比较恒真
        // （Codex review B1）。`side_effects()` ~1µs/段，相对段执行毫秒级可忽略。
        let side_before = Some(sink_builder(&mut self.expander).side_effects());
        let entry_ctx = main_above_depth(sink_builder(&mut self.expander));
        let tail_pre = TailReads::capture(sink_builder(&mut self.expander));
        let resets_before = sink_builder(&mut self.expander).page_state.page.page_resets();
        let record_exp = pre_hint.unwrap_or_else(|| {
            incr_timed!(0, std::rc::Rc::new(StateSnapshot::capture(&self.expander)))
        });
        let source = self.segments[j].clone();
        // 词法读/写依赖（超近似；`read_versions` 仅诊断留痕）。
        let mut deps = incr_timed!(1, lex_deps(&source).attach_versions(self.expander.intern(), self.expander.eqtb()));
        self.builder_mut().record_main = Some(Vec::new());
        sink_builder(&mut self.expander).param_after_material = false;
        sink_builder(&mut self.expander).late_insert_regs.clear();
        let read_mark = self.vfs_journal.as_ref().map(|j| j.borrow().read_mark());
        self.expander.feed_source(source);
        let result = incr_timed!(2, self.expander.run());
        let contrib = self.builder_mut().record_main.take().unwrap_or_default();
        // 出错即终止后续段（与全量 `run_source` 语义一致）；出错段的边界/缓存
        // 不更新——管线停在错误前状态，下次 `compile` 重建。
        result?;
        let vfs_reads = self.vfs_journal.as_ref().zip(read_mark)
            .map(|(j, mark)| j.borrow().reads_since(mark));
        // input 的文件内容也是本段执行输入。只记录路径/字节会漏掉文件内的
        // 宏读取、装配状态读取和写操作；合并所有实读文件（含嵌套 input）的
        // 词法依赖，继续走原有闭包/写集/外部 I/O 闸。版本字段仅供诊断。
        if let Some(reads) = &vfs_reads {
            for bytes in reads.values().flatten() {
                let file_deps = lex_deps(&String::from_utf8_lossy(bytes))
                    .attach_versions(self.expander.intern(), self.expander.eqtb());
                deps.read_cs.extend(file_deps.read_cs);
                deps.write_cs.extend(file_deps.write_cs);
                deps.dynamic_cs |= file_deps.dynamic_cs;
                deps.read_versions.extend(file_deps.read_versions);
            }
        }
        // 段后快照（与 `record_exp` 同源成对：同步态复用推进 + 状态中性判定都用它；
        // 独立于 `bounds[j+1]`——边界会被偏差路径复用刷新成当轮活状态）。
        let record_post = incr_timed!(3, std::rc::Rc::new(StateSnapshot::capture(&self.expander)));
        let dirty_exit = !self.builder_shaped();
        // 状态中性 = 执行前后 expand 状态语义一致（捕获时算一次，判定只查布尔；
        // 有链偏差时它是"跳过执行且不还原旧 post"的健全前提）。
        let state_neutral = incr_timed!(4, snapshot_states_equal(&record_exp, &record_post));
        let (side_neutral, ship_state_writes) = match side_before.as_ref() {
            Some(pre) => {
                let b = sink_builder(&mut self.expander);
                let live = b.side_effects();
                let equal = live == *pre;
                let ship = !pre.ship_visible_eq(&live);
                if equal {
                    // 内容相等 ⇒ 采纳段前快照的共享句柄（否则本段后续每段
                    // 判定都要深度比较盒子树，见 `matches_live`）。
                    adopt_matching_side_handles(b, pre);
                }
                (equal, ship)
            }
            None => (false, false),
        };
        // 段内是否改写了 shipout 可见页面状态：页号链镜像/例程标志按快照实差
        // 判定；marks 的**显式写入**（含宏体间接 `\mark`）按词法依赖加闸——
        // 点火时的 rotate_marks 不算（注入期页面装配会重放它）。
        let ship_writes =
            ship_state_writes || self.deps_touch_cs(&deps, MARKS_WRITER_CS);
        // 段状态中性 ⇒ 段前/段后语义同一 eqtb：此刻（post 态，含已合并的
        // `\input` 文件词法依赖）算出的闭包六类即判定期也会得出的答案。
        let deps_flags = state_neutral.then(|| {
            let closure = self.dep_closure(&deps);
            DepFlags::from_closure(&closure, &self.expander)
        });
        // 段后边界的 expand 半边复用该段 post（状态刚录到同一处，无需再捕获）。
        let exp_hint = std::rc::Rc::clone(&record_post);
        // 返回值：调用方用作下一执行段的 pre 共享源（`Rc` 克隆，非快照复制）。
        let post_out = std::rc::Rc::clone(&record_post);
        self.cache[j] = if dirty_entry || dirty_exit {
            None
        } else {
            Some(SegmentCache {
                vfs_reads,
                contrib,
                entry_ctx,
                tail_pre,
                page_resets: sink_builder(&mut self.expander)
                    .page_state
                    .page
                    .page_resets()
                    .saturating_sub(resets_before),
                ship_writes,
                late_param: sink_builder(&mut self.expander).param_after_material,
                late_insert_regs: std::mem::take(
                    &mut sink_builder(&mut self.expander).late_insert_regs,
                ),
                record_exp,
                record_post,
                deps,
                deps_flags,
                state_neutral,
                side_neutral,
                side_pre: side_before,
            })
        };
        self.capture_boundary(j + 1, false, Some(exp_hint));
        if self.builder_mut().page_state.output_defined {
            self.output_routine = true;
        }
        self.stats.executed += 1;
        Ok(post_out)
    }

    /// 收尾冲页（与 [`super::Typesetter::finish`] 步骤 1-4 同序的镜像实现，
    /// 语义分支一致）——但不摘 sink：管线保持可继续 `edit`。随后取走页面
    /// 与字体表快照（DVI 由调用方写出）。
    fn finish_doc(&mut self) -> Result<CompileOutput> {
        let ended = self.expander.is_ended();
        {
            let b = self.builder_mut();
            if b.box_state.pending_box.is_some() {
                if ended {
                    b.box_state.pending_box = None;
                } else {
                    return Err(Error::invalid_input("\\hbox/\\vbox 后缺少组"));
                }
            }
            if b.page_state.shipout_next {
                if ended {
                    b.page_state.shipout_next = false;
                } else {
                    return Err(Error::invalid_input("\\shipout 后缺少盒子"));
                }
            }
            if !b.groups.is_empty() {
                if ended {
                    let _ = b.write16(format!(
                        "(end occurred inside a group at level {})\n",
                        b.groups.len()
                    ));
                    b.groups.clear();
                } else {
                    return Err(Error::invalid_input("组未闭合（缺少 }）"));
                }
            }
            if !b.math_state.math.is_empty() {
                if ended {
                    let _ = b.write16("(end occurred inside a math list)\n".to_string());
                    b.math_state.math.clear();
                } else {
                    return Err(Error::invalid_input("数学模式未闭合（缺少 $）"));
                }
            }
            if b.mode() == Mode::Horizontal {
                b.close_paragraph();
            }
            if ended {
                while b.lists.len() > 1 {
                    b.lists.pop();
                    b.list_modes.pop();
                }
            }
        }
        // 执行 close_paragraph 产出的待执行输出例程，随后 `\end`/EOF 冲页
        // 交错（冲一页 → 执行例程 → 再冲）。its_all_over 入口一次性裁决
        // （同 finish：主列表真实材料 → 允许冲页；中间断页不置位）。
        self.expander.run_pending_output()?;
        {
            let b = self.builder_mut();
            if b.has_residual_material() && b.page_state.pagination {
                b.page_state.eject_final_pending = true;
            }
        }
        loop {
            let ejected = {
                let b = self.builder_mut();
                if b.page_state.pagination {
                    b.eject_one_page(false)?
                } else {
                    false
                }
            };
            if !ejected {
                break;
            }
            self.expander.run_pending_output()?;
        }
        // 输出例程可能重新打开水平列表：再收段 + 丢弃残留层，仅留主列表。
        {
            let b = self.builder_mut();
            if b.mode() == Mode::Horizontal {
                b.close_paragraph();
            }
            while b.lists.len() > 1 {
                b.lists.pop();
                b.list_modes.pop();
            }
        }
        // RFC-3：排版结束收尾 flush 残留延迟写流（TeX \end final_cleanup 语义）。
        self.expander.flush_writes()?;
        // 页面**共享**给调用方（不摘走）：builder 里的 shipped 是下一次 `edit`
        // 回滚截断的基准（前缀页面的逐位一致由它保证）。页树入队后只读，
        // 故交付的是 `Rc` 句柄——每次 compile/edit 只付 21 个引用计数，
        // 不再整页树深拷贝（M5 阶段六第四刀）。
        let pages = self.builder_mut().page_state.shipped.clone();
        let page_counts = self.builder_mut().shipped_page_counts().to_vec();
        let fonts = match &self.fonts {
            Fonts::Tfm(table) => table.borrow().clone(),
            Fonts::Fn { .. } => Vec::new(),
        };
        Ok(CompileOutput {
            pages,
            page_counts,
            fonts,
        })
    }

}
