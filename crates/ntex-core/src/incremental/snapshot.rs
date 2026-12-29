//! 段边界状态快照 + 段级依赖记录（M5 阶段二，plan.md §7"依赖追踪"）。
//!
//! 失效判定的三层信息都在这里：
//! - [`StateSnapshot`]：段执行前/后的引擎状态——可还原的完整检查点
//!   （值状态精确比较 + eqtb 槽级比较 + 回滚用真值/控制状态）；
//! - [`ChainDelta`]：活状态相对旧缓存链的偏差（一次全量扫描，各段判定只查
//!   偏差集 ∩ 依赖，免每段全状态比较）；寄存器按 dirty 影子表键并集做槽级
//!   归因（`reg_changes`，第二十五刀），参数按已审计白名单做槽级归因
//!   （`param_changes` / `param_global`，第二十七刀；白名单外仍全局失效），
//!   其余 ValueState 字段仍整体比较；
//! - [`SegmentDeps`]：该段**读过**哪些 cs（词法超近似）与**写过**哪些 cs，
//!   以及缓存时各读依赖的宏槽版本。

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use crate::eqtb::EqSlot;
use crate::expand::{EngineCheckpoint, Expander, ValueState};
use crate::intern::InternTable;
use crate::param::{is_attributed_param, ParamKey, ATTRIBUTED_PARAMS};
use crate::register::{RegKind, RegisterValue};

/// 段边界引擎状态快照（缓存失效判定的基准）。
///
/// **轻量**是硬约束：寄存器文件 32768×5 槽整份克隆 ~3MB，逐段存完整快照不可行，
/// 故寄存器只带 [`crate::register::Registers::dirty`] 影子表（已写槽的精确值，
/// 未写槽可能来自导入基线）、其余 `.fmt` 未覆盖字段走指纹（比较）+ 真值（还原）。
///
/// 阶段二起快照**可还原**：`EngineCheckpoint` 额外携带指纹覆盖字段的真实值与
/// 控制状态，`edit` 借此把引擎整体回滚到段前（不再重建引擎）；比较口径不变
/// （[`ValueState::PartialEq`] + eqtb 逐槽语义相等）。
#[derive(Debug, Clone)]
pub struct StateSnapshot {
    /// 完整检查点（eqtb 槽 + 值状态 + 指纹字段真值 + 控制状态）。
    pub(crate) cp: EngineCheckpoint,
}

impl StateSnapshot {
    pub fn capture(e: &Expander) -> Self {
        Self {
            cp: e.capture_checkpoint(),
        }
    }

    /// 值状态（比较口径；[`ValueState::PartialEq`] 含运行时指纹）。
    pub(crate) fn value(&self) -> &ValueState {
        &self.cp.value
    }

    /// eqtb 全部槽（共享句柄 `Rc`，不再浅拷贝；宏体 `Arc` 共享；槽级比较
    /// 支持"只失效受影响段"）。
    pub(crate) fn eqtb(&self) -> &[EqSlot] {
        self.cp.eqtb.as_slice()
    }

    /// 整体还原检查点（M5 阶段三排版层管线的跨 crate 回滚入口——检查点字段
    /// 对外不可见，还原必须经此方法）。
    pub fn restore_to(&self, e: &mut Expander) {
        e.restore_checkpoint(&self.cp);
    }
}

/// 当前状态是否与快照语义一致（值状态精确相等 + eqtb 逐槽语义相等）。
///
/// 阶段二 `edit` 用它做回滚后的完整性校验（防御检查点字段遗漏）；阶段三
/// 排版层管线（ntex-layout）用它做"缓存段可否免执行"的边界判定——排版层
/// 没有词法依赖可用，同步态（活状态与段前快照精确一致）是它唯一可判的口径。
/// 阶段二重放中的失效判定仍走 [`ChainDelta`]（一次全量扫描 + 各段依赖检查）。
pub fn state_matches(value: &ValueState, eqtb: &[EqSlot], snap: &StateSnapshot) -> bool {
    value == snap.value() && slots_semantically_equal(eqtb, snap.eqtb())
}

/// 两份快照的状态是否语义一致（值状态精确相等 + eqtb 逐槽语义相等 +
/// **可观察输出面**的控制状态一致）。
///
/// 排版层管线（ntex-layout）用它做**段状态中性**判定：段执行前/后快照一致 ⇒
/// 跳过该段的执行不动状态——有链偏差时这是"免执行且不还原旧 post"的健全前提
/// （旧 post 会把偏差槽的新值冲掉，不能整体还原）。
///
/// 控制状态维度（2026-11 P1-1）：`\tracingcommands` 等只改
/// `ControlState::shown_trace_mode` 而不动值/eqtb 的段，若按前两维判中性，
/// 跳过执行会让活状态停留在旧值，而同步态复用仍把旧 `record_post` 共享进
/// 回滚点——下一轮 `edit` 回滚即恢复旧段的转录模式记忆，后续转录与全量
/// 不一致。比较面只取对输出可见的字段（见 `ControlState` 文档的排除项），
/// 逐字段比较无克隆，捕获段时算一次、不进 `edit` 热路径。
pub fn snapshot_states_equal(a: &StateSnapshot, b: &StateSnapshot) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    let prof = std::env::var_os("NTEX_CORE_PROF").is_some();
    #[cfg(not(target_arch = "wasm32"))]
    let t0 = std::time::Instant::now();
    let v = a.value() == b.value();
    #[cfg(not(target_arch = "wasm32"))]
    let t1 = std::time::Instant::now();
    let s = slots_semantically_equal(a.eqtb(), b.eqtb());
    #[cfg(not(target_arch = "wasm32"))]
    let t2 = std::time::Instant::now();
    let c = a.cp.control.output_visible_equal(&b.cp.control);
    #[cfg(not(target_arch = "wasm32"))]
    if prof {
        eprintln!(
            "[coreprof] states_equal value={}us slots={}us ctrl={}us value_eq={}",
            t1.duration_since(t0).as_micros(),
            t2.duration_since(t1).as_micros(),
            t2.elapsed().as_micros(),
            v
        );
    }
    v && s && c
}

/// 活状态相对参照快照的偏差（一次全量扫描的产物，供各段廉价判定）。
///
/// 阶段二 expand 层引擎（`engine`）以"旧缓存链上当前位置"为参照、每次执行段后
/// 重算一次；阶段四排版层管线（ntex-layout）以**各段录制时的段前快照**为参照、
/// 逐段判定（缓存段免执行的依据 = 偏差集不触及该段依赖，见 `reads_touch_slots`）。
/// 偏差为空 = 活状态与参照精确一致（同步态，缓存段免判定）。
#[derive(Debug, Clone)]
pub struct ChainDelta {
    /// 非寄存器、**非参数**值状态有偏差（catcode/编码表/流，全局失效）。
    /// 参数单独走 [`Self::param_changes`] / [`Self::param_global`]。
    pub value_differs: bool,
    /// dirty 影子表键并集上的变化；单侧缺键保守算变化，不假定基线为零。
    pub reg_changes: HashSet<(u8, usize)>,
    /// 已归因白名单参数的变化键（空 = 无白名单参数变化）。
    /// 是否命中某段的读/写依赖闭包由 `reads_touch_param_changes` 判定。
    pub param_changes: BTreeSet<ParamKey>,
    /// 至少一个变化参数**不在**白名单 → 全局失效（保持第二十六刀前的行为）。
    pub param_global: bool,
    /// 语义有偏差的 eqtb 槽（含槽规模变化时多出的尾部槽）。
    pub slots: HashSet<u32>,
    /// **输出可见控制态**有偏差（转录模式/追踪抑制/诊断行号/`ended`）。
    ///
    /// 2026-11 P1（P1-1 的同款缺口在链偏差层复发）：`shown_trace_mode`
    /// （`\tracingcommands` 的模式前缀记忆）等字段只活在 `ControlState` 里，
    /// 既不在 `ValueState` 也不在 eqtb 槽。编辑段只动这些字段时前两维都判
    /// "无偏差"→ 其后缓存段被当同步态复用（跳过执行，旧转录留在链上）、回滚点
    /// 共享旧 `post`（旧控制态）→ 下一轮 `edit` 回滚即转录漂移。该维度**不做
    /// 段级归因**（保守全局失效）。
    pub control_differs: bool,
}

impl ChainDelta {
    /// 空偏差（同步态：活状态与参照状态精确一致）。
    pub(crate) fn empty() -> Self {
        Self {
            value_differs: false,
            reg_changes: HashSet::new(),
            param_changes: BTreeSet::new(),
            param_global: false,
            slots: HashSet::new(),
            control_differs: false,
        }
    }

    /// 活引擎状态相对 `reference`（旧链上"下一段执行前"的状态）的偏差。
    ///
    /// 槽规模不一致（段间新驻留 cs / 回滚截断）时，超出共同前缀的槽一律视为
    /// 变化——"未驻留"即 `Undefined`，与已有槽不等。
    pub fn capture(e: &Expander, reference: &StateSnapshot) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let prof = std::env::var_os("NTEX_CORE_PROF").is_some();
        #[cfg(not(target_arch = "wasm32"))]
        let t0 = std::time::Instant::now();
        let value = e.value_state();
        let value_differs = non_register_values_differ(&value, reference.value());
        #[cfg(not(target_arch = "wasm32"))]
        let t1 = std::time::Instant::now();
        let reg_changes = register_changes(&value.registers, &reference.value().registers);
        #[cfg(not(target_arch = "wasm32"))]
        let t2 = std::time::Instant::now();
        // 参数穷举比较 → 按键分拣：白名单内进 param_changes（可归因），
        // 任一白名单外变化则 param_global=true（全局失效，保持现状行为）。
        let changed = value.params.changed_keys(&reference.value().params);
        let mut param_changes = BTreeSet::new();
        let mut param_global = false;
        for key in &changed {
            if is_attributed_param(key) {
                param_changes.insert(*key);
            } else {
                param_global = true;
            }
        }
        // `\escapechar` 变化 + 任一侧 tracing（`\tracingassigns`/`\tracingrestores`
        // 等）开启 → 赋值/恢复追踪行经 `esc()` 隐式读 escapechar，重放旧段转录会
        // 漂移；原语名不必在段内出现，名字集合闸覆盖不到 → 全局失效（review P1）。
        if changed.contains(&ParamKey::Misc(34))
            && (value.params.tracing_esc_active() || reference.value().params.tracing_esc_active())
        {
            param_global = true;
        }
        // 输出可见控制态：只比字段（免整份 `ControlState` 克隆），口径见
        // `Expander::control_output_visible_equal`（与 `snapshot_states_equal`
        // 的 `ControlState::output_visible_equal` 同一字段清单）。
        let control_differs = !e.control_output_visible_equal(&reference.cp.control);
        let cur = e.eqtb().slots();
        let snap = reference.eqtb();
        let common = cur.len().min(snap.len());
        #[cfg(not(target_arch = "wasm32"))]
        let t4 = std::time::Instant::now();
        let mut slots: HashSet<u32> = HashSet::new();
        for (csid, (a, b)) in cur[..common].iter().zip(&snap[..common]).enumerate() {
            if !slot_semantically_equal(a, b) {
                slots.insert(csid as u32);
            }
        }
        for csid in common..cur.len().max(snap.len()) {
            slots.insert(csid as u32);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if prof {
            eprintln!("[coreprof] delta value={}us regs={}us params+ctrl={}us slotscan={}us changed_slots={} value_differs={}",
                t1.duration_since(t0).as_micros(), t2.duration_since(t1).as_micros(),
                t4.duration_since(t2).as_micros(), t4.elapsed().as_micros(), slots.len(), value_differs);
        }
        Self {
            value_differs,
            reg_changes,
            param_changes,
            param_global,
            slots,
            control_differs,
        }
    }

    /// 是否无偏差（值状态一致 + 参数一致 + 无变化槽 + 输出可见控制态一致）。
    pub fn is_empty(&self) -> bool {
        !self.value_differs
            && self.reg_changes.is_empty()
            && self.param_changes.is_empty()
            && !self.param_global
            && self.slots.is_empty()
            && !self.control_differs
    }
}

/// 段级依赖记录。
///
/// 词法**超近似**：只多不少。漏报会导致缓存错（正确性铁律不允许），多报只会
/// 多算几个段（性能损失）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SegmentDeps {
    /// 段内词法引用的控制序列名（含定义命令自身；注释里的引用也计入——多报无害）。
    pub read_cs: BTreeSet<String>,
    /// 段内词法定义/赋值的控制序列名（`\def`/`\let`/`\countdef`/`\font` 等定义
    /// 命令后的第一个 cs；宏体内的嵌套定义也计入——保守多报）。
    pub write_cs: BTreeSet<String>,
    /// 段内出现 `\csname`：cs 名可动态构造 → 视为读**任意**槽（保守失效）。
    pub dynamic_cs: bool,
    /// 缓存时各读依赖的宏槽版本（未驻留 / 非宏槽为 `None`；诊断与报告用——
    /// 失效判定走 [`StateSnapshot`] 的槽比较，不依赖这里）。
    pub read_versions: BTreeMap<String, Option<u64>>,
}

/// 定义类命令：其后第一个控制序列是**写**目标（`\let\a=\b` 的 `\a` 等）。
const DEFINING_CS: &[&str] = &[
    "def",
    "gdef",
    "edef",
    "xdef",
    "let",
    "futurelet",
    "chardef",
    "mathchardef",
    "countdef",
    "dimendef",
    "skipdef",
    "muskipdef",
    "toksdef",
    "font",
];

/// 词法提取段内控制序列的读/写依赖（不展开、不看引擎）。
pub fn lex_deps(source: &str) -> SegmentDeps {
    let mut deps = SegmentDeps::default();
    let bytes = source.as_bytes();
    // pending_def：刚见过定义类命令 → 下一个 cs 名是写目标
    let mut pending_def = false;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            i += 1;
            continue;
        }
        let start = i + 1;
        if start >= bytes.len() {
            break;
        }
        let end = if bytes[start].is_ascii_alphabetic() {
            let mut j = start;
            while j < bytes.len() && bytes[j].is_ascii_alphabetic() {
                j += 1;
            }
            j
        } else {
            start + 1 // 控制符 cs（单字节名字）
        };
        // cs 名可含非字母字符（catcode 11 的 @/数字等，如 `\foo@bar`）——文本层
        // 无法知 catcode，保守**延伸到定界符**（空白/组括号/反斜杠/换行）取整段名；
        // 同时保留字母前缀（真名可能就是前缀：@ 非 letter 时 `\def\foo@bar` 定义
        // 的是 \foo）。双记只多不少（超近似）；漏记会缓存错（tmp 测试实证：
        // 编辑 \foo@bar 定义后引用段错误复用旧输出）。
        let mut end2 = end;
        while end2 < bytes.len()
            && !matches!(
                bytes[end2],
                b' ' | b'\t' | b'\r' | b'\n' | b'{' | b'}' | b'\\' | b'%' | b'\0'
            )
        {
            end2 += 1;
        }
        // 候选名集合：字母前缀（`\foo@bar` 的真名可能是 foo）+ 整段扩展名
        // （可能是 foo@bar）——文本层不知 catcode，双记只多不少（超近似）。
        let name = std::str::from_utf8(&bytes[start..end]).unwrap_or_default();
        let full = if end2 > end {
            std::str::from_utf8(&bytes[start..end2]).unwrap_or_default()
        } else {
            ""
        };
        // 处理顺序：
        // ① 定义目标（pending_def）：候选名全部记**写**，清位；
        // ② 定义类命令自身（读 + 置 pending_def，其后的 cs 才是写目标）；
        // ③ 其余（含 \csname）记**读**。
        let mut targets: Vec<&str> = Vec::new();
        if !full.is_empty() {
            targets.push(full);
            if full != name && !name.is_empty() {
                targets.push(name);
            }
        } else if !name.is_empty() {
            targets.push(name);
        }
        if pending_def {
            for t in &targets {
                deps.write_cs.insert(t.to_string());
            }
            pending_def = false;
        } else if targets.iter().any(|t| DEFINING_CS.contains(t)) {
            for t in &targets {
                deps.read_cs.insert(t.to_string());
            }
            pending_def = true;
        } else {
            for t in &targets {
                if *t == "csname" {
                    deps.dynamic_cs = true;
                } else {
                    deps.read_cs.insert(t.to_string());
                }
            }
        }
        // 指针推进到整段名末尾（扩展名存在时其字符是宏名的一部分，不再作文本扫）
        i = end2;
    }
    deps
}

impl SegmentDeps {
    /// 解析读依赖的宏槽版本（`Expander::eqtb` 的版本化槽，RFC-1 §5）。
    pub fn attach_versions(mut self, intern: &InternTable, eqtb: &crate::eqtb::Eqtb) -> Self {
        for name in &self.read_cs {
            let v = intern
                .lookup(name)
                .and_then(|csid| eqtb.version_of(csid))
                .map(|v| v.get());
            self.read_versions.insert(name.clone(), v);
        }
        self
    }
}

/// 槽的**语义**相等：宏槽只比内容（参数规格 + 宏体），不比版本号。
///
/// 版本号是"改必增"的痕迹——`\def\x{same}` 这类内容不变的重定义也会 bump。
/// 内容不变则后续任何段的输出都不可能变化，依赖判定必须按内容比，才能把
/// 这种空转重定义识别为"未失效"（`MacroDef::PartialEq` 本就只比参数规格与
/// 宏体、不比字节码，即语义相等）。
///
/// 快路径：两份快照/活状态里的宏体多为同一 `Arc`（快照浅拷贝共享），指针相等
/// 即内容相等——免去逐 token 深比较。这是每次失效判定的主要开销来源（500 段
/// 文档一轮判定 = 500 × 全槽扫描），`Arc` 的 `PartialEq` 会退化为解引用深比较。
pub(crate) fn slot_semantically_equal(a: &EqSlot, b: &EqSlot) -> bool {
    match (a, b) {
        (EqSlot::Macro(x), EqSlot::Macro(y)) => {
            Arc::ptr_eq(&x.value, &y.value) || x.value == y.value
        }
        _ => a == b,
    }
}

/// 槽序列的语义相等（长度 + 逐槽 [`slot_semantically_equal`]）。
pub(crate) fn slots_semantically_equal(a: &[EqSlot], b: &[EqSlot]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| slot_semantically_equal(x, y))
}

/// **写集**是否触及偏差槽。
///
/// 段要写的槽若已被动过，跳过该段执行会让"本应重写的值"停留在被改后的值，
/// 后续读它的段就会拿到错值（见 `engine` 失效判定分支 2）。
pub fn writes_touch_slots(
    intern: &InternTable,
    names: &BTreeSet<String>,
    slots: &HashSet<u32>,
) -> bool {
    names
        .iter()
        .filter_map(|n| intern.lookup(n))
        .any(|csid| slots.contains(&csid))
}

/// 读依赖闭包是否触及**偏差槽**。
///
/// 闭包 = 段内词法引用的 cs → 其宏体内引用的 cs（逐层展开）→ `\let` 别名指向
/// 的 cs。沿**当前**宏体遍历保证健全：闭包里某个宏的槽在偏差集里，访问到它
/// 时立即返回；不在偏差集里则其宏体与缓存时一致，继续遍历不漏。
pub fn reads_touch_slots(
    intern: &InternTable,
    eqtb: &[EqSlot],
    deps: &SegmentDeps,
    slots: &HashSet<u32>,
) -> bool {
    let csname_csid = intern.lookup("csname");
    let mut visited: HashSet<u32> = HashSet::new();
    let mut queue: Vec<u32> = deps
        .read_cs
        .iter()
        .filter_map(|n| intern.lookup(n))
        .collect();
    while let Some(csid) = queue.pop() {
        if !visited.insert(csid) {
            continue;
        }
        if slots.contains(&csid) {
            return true;
        }
        match eqtb.get(csid as usize) {
            Some(EqSlot::Macro(v)) => {
                // `\csname` 可在运行期构造任意 cs 名 → 保守失效
                if let Some(csn) = csname_csid {
                    if v.value.body.iter().any(|t| t.csid() == Some(csn)) {
                        return true;
                    }
                }
                for t in v.value.body.iter() {
                    if let Some(c) = t.csid() {
                        queue.push(c);
                    }
                }
            }
            // `\let\a\b`：读 \a 即读 \b 的当前含义
            Some(EqSlot::Alias(target)) => queue.push(*target),
            // 寄存器值另走 reads_touch_register_changes；字体/流走值状态余集。
            _ => {}
        }
    }
    false
}

/// 读/写依赖闭包是否触及**已归因白名单参数的变化键**。
///
/// 变化键 → 白名单里登记的 cs 名字集合（读 ∪ 写，超近似）；从段的读/写依赖
/// 出发走与 [`reads_touch_slots`] 同款闭包（宏体逐 token、`\let` 别名跟目标、
/// `\csname` 保守真），任一节点的规范名落在集合里即必须重算。
///
/// 为什么需要名字集合而非"参数名词法闭包"：第二十六刀实证 `\string` 隐式读
/// `\escapechar`、`\the\pdfrandomseed` 的 `pdfrandomseed` 不在 `int_param_index`
/// ——这些隐式读取在词法依赖里只体现为原语名（`string`/`pdfrandomseed`），故按
/// 白名单登记的名字集合匹配。报错消息会嵌入 escapechar，但那部分由 core 的
/// 「出错段一律不复用」闸覆盖（`CachedSegment::error`），不在这里登记全部报错原语。
pub fn reads_touch_param_changes(
    intern: &InternTable,
    eqtb: &[EqSlot],
    deps: &SegmentDeps,
    changes: &BTreeSet<ParamKey>,
) -> bool {
    if changes.is_empty() {
        return false;
    }
    // 变化键 → 触及名字集合（并集，超近似）。
    let mut names: HashSet<&str> = HashSet::new();
    for key in changes {
        if let Some((_, ns)) = ATTRIBUTED_PARAMS.iter().find(|(k, _)| k == key) {
            names.extend(ns.iter().copied());
        }
    }
    if names.is_empty() {
        return false;
    }
    if deps.dynamic_cs {
        return true;
    }
    let csname_csid = intern.lookup("csname");
    let mut visited: HashSet<u32> = HashSet::new();
    let mut queue: Vec<u32> = deps
        .read_cs
        .iter()
        .chain(deps.write_cs.iter())
        .filter_map(|n| intern.lookup(n))
        .collect();
    while let Some(csid) = queue.pop() {
        if !visited.insert(csid) {
            continue;
        }
        if Some(csid) == csname_csid {
            return true;
        }
        if names.contains(intern.name(csid)) {
            return true;
        }
        match eqtb.get(csid as usize) {
            Some(EqSlot::Macro(v)) => {
                if let Some(csn) = csname_csid {
                    if v.value.body.iter().any(|t| t.csid() == Some(csn)) {
                        return true;
                    }
                }
                for t in v.value.body.iter() {
                    if let Some(c) = t.csid() {
                        queue.push(c);
                    }
                }
            }
            Some(EqSlot::Alias(target)) => queue.push(*target),
            _ => {}
        }
    }
    false
}

/// 穷举字段，新增 ValueState 字段必须显式决定归因口径。
/// 参数不在此列：第二十七刀起单独走 `ChainDelta::param_changes` / `param_global`
/// 归因（白名单内槽级、白名单外全局失效）。
fn non_register_values_differ(a: &ValueState, b: &ValueState) -> bool {
    let ValueState {
        catcodes,
        catcode_tables,
        sfcodes,
        params: _,
        lccodes,
        uccodes,
        output_toks,
        mathcodes,
        delcodes,
        font_loads,
        font_names,
        font_cs_names,
        math_fonts,
        fontdimens,
        protrusions,
        runtime_digest,
        registers: _,
    } = a;
    catcodes != &b.catcodes
        || catcode_tables != &b.catcode_tables
        || sfcodes != &b.sfcodes
        || lccodes != &b.lccodes
        || uccodes != &b.uccodes
        || output_toks != &b.output_toks
        || mathcodes != &b.mathcodes
        || delcodes != &b.delcodes
        || font_loads != &b.font_loads
        || font_names != &b.font_names
        || font_cs_names != &b.font_cs_names
        || math_fonts != &b.math_fonts
        || fontdimens != &b.fontdimens
        || protrusions != &b.protrusions
        || runtime_digest != &b.runtime_digest
}

/// 缺键不代表零：import 的非零基线并不进入 dirty。
fn register_changes(
    a: &BTreeMap<(u8, usize), RegisterValue>,
    b: &BTreeMap<(u8, usize), RegisterValue>,
) -> HashSet<(u8, usize)> {
    a.keys()
        .chain(b.keys())
        .filter(|key| a.get(key) != b.get(key))
        .copied()
        .collect()
}

fn register_slot_touched(slot: &EqSlot, changes: &HashSet<(u8, usize)>) -> bool {
    use crate::eqtb::Primitive;
    let kind = match slot {
        EqSlot::Register(kind, idx) => return changes.contains(&(*kind as u8, *idx)),
        EqSlot::Primitive(p) => match p {
            Primitive::Count => RegKind::Count,
            Primitive::Dimen => RegKind::Dimen,
            Primitive::Skip => RegKind::Skip,
            Primitive::Muskip => RegKind::Muskip,
            Primitive::Toks => RegKind::Toks,
            _ => return false,
        },
        _ => return false,
    };
    changes.iter().any(|(k, _)| *k == kind as u8)
}

/// 读依赖闭包上的寄存器槽/原语族归因；动态名字保守拒绝。
pub fn reads_touch_register_changes(
    intern: &InternTable,
    eqtb: &[EqSlot],
    deps: &SegmentDeps,
    changes: &HashSet<(u8, usize)>,
) -> bool {
    if changes.is_empty() {
        return false;
    }
    if deps.dynamic_cs {
        return true;
    }
    let csname_csid = intern.lookup("csname");
    let mut visited = HashSet::new();
    let mut queue: Vec<u32> = deps
        .read_cs
        .iter()
        .filter_map(|n| intern.lookup(n))
        .collect();
    while let Some(csid) = queue.pop() {
        if !visited.insert(csid) {
            continue;
        }
        if Some(csid) == csname_csid {
            return true;
        }
        if let Some(slot) = eqtb.get(csid as usize) {
            if register_slot_touched(slot, changes) {
                return true;
            }
            match slot {
                EqSlot::Macro(v) => queue.extend(v.value.body.iter().filter_map(|t| t.csid())),
                EqSlot::Alias(target) => queue.push(*target),
                _ => {}
            }
        }
    }
    false
}

/// 写目标的寄存器槽/原语族归因（读侧同款保守别名闭包）。
pub fn writes_touch_register_changes(
    intern: &InternTable,
    eqtb: &[EqSlot],
    names: &BTreeSet<String>,
    changes: &HashSet<(u8, usize)>,
) -> bool {
    if changes.is_empty() {
        return false;
    }
    let deps = SegmentDeps {
        read_cs: names.clone(),
        ..SegmentDeps::default()
    };
    reads_touch_register_changes(intern, eqtb, &deps, changes)
}

#[cfg(test)]
mod register_attribution_tests {
    use super::*;
    use crate::macrodef::TokenArray;
    use crate::register::Glue;

    #[test]
    fn dirty_key_union_preserves_imported_baseline_uncertainty() {
        let empty = BTreeMap::new();
        assert!(register_changes(&empty, &empty).is_empty());
        for (kind, value, different) in [
            (RegKind::Count, RegisterValue::Int(0), RegisterValue::Int(1)),
            (
                RegKind::Dimen,
                RegisterValue::Int(0),
                RegisterValue::Int(65536),
            ),
            (
                RegKind::Skip,
                RegisterValue::Glue(Glue::ZERO),
                RegisterValue::Glue(Glue {
                    width: 1,
                    ..Glue::ZERO
                }),
            ),
            (
                RegKind::Muskip,
                RegisterValue::Glue(Glue::ZERO),
                RegisterValue::Glue(Glue {
                    width: 2,
                    ..Glue::ZERO
                }),
            ),
            (
                RegKind::Toks,
                RegisterValue::Toks(TokenArray::default()),
                RegisterValue::Toks(vec![crate::token::Token::end_group()].into()),
            ),
        ] {
            let key = (kind as u8, 10);
            let a = BTreeMap::from([(key, value)]);
            let b = BTreeMap::from([(key, different)]);
            assert_eq!(register_changes(&a, &empty), HashSet::from([key]));
            assert_eq!(register_changes(&empty, &a), HashSet::from([key]));
            assert!(register_changes(&a, &a).is_empty());
            assert_eq!(register_changes(&a, &b), HashSet::from([key]));
        }
    }
}

/// 第二十六刀勘察锁（第二十七刀参数归因后转正式锁）：参数名闭包并不包含 VM
/// 的全部隐式参数读取（`\string` → escapechar、misc 64 不在 `int_param_index`），
/// 必须由白名单名字集合 + 闭包闸归因后才能真正复用中性段。
#[cfg(test)]
mod param_implicit_read_tests {
    use super::*;
    use crate::eqtb::Primitive;
    use crate::incremental::SegmentEngine;

    const PARAM_TOUCH_REJECT: &str = "读/写闭包触及变化参数（该段引用或写入被改参数）";
    const PARAM_GLOBAL_REJECT: &str = "参数变化（未归因参数，全局失效）";
    const PARAM_ERROR_REJECT: &str = "参数变化且缓存段为出错段（报错消息随参数变化，保守重算）";

    #[test]
    fn escapechar_edit_must_invalidate_string_without_parameter_name() {
        let old = "\\escapechar=92\n\n";
        let new = "\\escapechar=33\n\n";
        let tail = "\\string\\relax\n\n";
        let deps = lex_deps(tail);
        assert!(!deps.dynamic_cs);
        assert!(!deps.read_cs.contains("escapechar"));
        assert!(deps.write_cs.is_empty());
        // 写侧落点：`escapechar` 不在 DEFINING_CS，词法上落进 read_cs；归因闭包取
        // read_cs ∪ write_cs，故写也算触及（超近似，多报无害）——回答简报 §2.d。
        assert!(lex_deps(old).read_cs.contains("escapechar"));
        assert!(lex_deps(old).write_cs.is_empty());
        assert_eq!(crate::expand::param_kind_of(Primitive::String_), None);
        assert_eq!(crate::expand::param_kind_of(Primitive::Relax), None);
        println!(
            "implicit escapechar: read_cs={:?}, write_cs={:?}, dynamic_cs={}",
            deps.read_cs, deps.write_cs, deps.dynamic_cs
        );

        let mut inc = SegmentEngine::new();
        assert!(inc
            .run(&format!("{old}{tail}"))
            .iter()
            .all(|r| r.error.is_none()));
        let before = inc.text();
        let base_executed = inc.stats().executed;
        assert!(inc.edit(0, new).unwrap().iter().all(|r| r.error.is_none()));
        // 编辑段 + `\string` 读段重算；中性段（若插在中间）复用。
        assert_eq!(
            inc.stats().executed - base_executed,
            2,
            "{:?}",
            inc.last_rejects()
        );
        assert_eq!(
            inc.last_rejects()[1],
            Some(PARAM_TOUCH_REJECT),
            "{:?}",
            inc.last_rejects()
        );
        let mut fresh = SegmentEngine::new();
        assert!(fresh
            .run(&format!("{new}{tail}"))
            .iter()
            .all(|r| r.error.is_none()));
        assert!(before.contains("\\relax"), "{before:?}");
        assert!(fresh.text().contains("!relax"), "{:?}", fresh.text());
        println!(
            "implicit escapechar: incremental={:?}, fresh={:?}, rejects={:?}",
            inc.text(),
            fresh.text(),
            inc.last_rejects()
        );
        assert_eq!(
            inc.text(),
            fresh.text(),
            "implicit escapechar read must rerun"
        );
    }

    #[test]
    fn randomseed_read_is_outside_named_parameter_mapping() {
        // free.rs 明确排除 int_param_index 的 misc 64：只读原语不能进入赋值分派。
        assert_eq!(crate::expand::param_kind_of(Primitive::PdfRandomSeed), None);
        let old = "\\pdfsetrandomseed=123\n\n";
        let new = "\\pdfsetrandomseed=456\n\n";
        let tail = "\\the\\pdfrandomseed\n\n";
        let deps = lex_deps(tail);
        println!(
            "randomseed: read_cs={:?}, write_cs={:?}, dynamic_cs={}",
            deps.read_cs, deps.write_cs, deps.dynamic_cs
        );
        let mut inc = SegmentEngine::new();
        assert!(inc
            .run(&format!("{old}{tail}"))
            .iter()
            .all(|r| r.error.is_none()));
        assert!(inc.text().contains("123"));
        let base_executed = inc.stats().executed;
        assert!(inc.edit(0, new).unwrap().iter().all(|r| r.error.is_none()));
        assert_eq!(
            inc.stats().executed - base_executed,
            2,
            "{:?}",
            inc.last_rejects()
        );
        assert_eq!(
            inc.last_rejects()[1],
            Some(PARAM_TOUCH_REJECT),
            "{:?}",
            inc.last_rejects()
        );
        let mut fresh = SegmentEngine::new();
        assert!(fresh
            .run(&format!("{new}{tail}"))
            .iter()
            .all(|r| r.error.is_none()));
        assert!(fresh.text().contains("456"));
        println!(
            "randomseed: incremental={:?}, fresh={:?}, rejects={:?}",
            inc.text(),
            fresh.text(),
            inc.last_rejects()
        );
        assert_eq!(inc.text(), fresh.text(), "misc 64 read must rerun");
    }

    /// misc 64 读写原语 `\pdfuniformdeviate` 推进种子：读+写种子，编辑种子后
    /// 该段必须重算（命中白名单名字集合），且输出与全量一致。
    #[test]
    fn pdfuniformdeviate_segment_reruns_on_seed_edit() {
        let old = "\\pdfsetrandomseed=123\n\n";
        let new = "\\pdfsetrandomseed=456\n\n";
        // 该段读+写 misc 64（名字集合含 pdfuniformdeviate），并回读结果。
        let tail = "\\pdfuniformdeviate1000 \\the\\pdfrandomseed\n\n";
        let mut inc = SegmentEngine::new();
        assert!(inc
            .run(&format!("{old}{tail}"))
            .iter()
            .all(|r| r.error.is_none()));
        let base_executed = inc.stats().executed;
        assert!(inc.edit(0, new).unwrap().iter().all(|r| r.error.is_none()));
        assert_eq!(
            inc.stats().executed - base_executed,
            2,
            "{:?}",
            inc.last_rejects()
        );
        assert_eq!(
            inc.last_rejects()[1],
            Some(PARAM_TOUCH_REJECT),
            "{:?}",
            inc.last_rejects()
        );
        let mut fresh = SegmentEngine::new();
        assert!(fresh
            .run(&format!("{new}{tail}"))
            .iter()
            .all(|r| r.error.is_none()));
        assert_eq!(inc.text(), fresh.text());
    }

    /// 否定锁：白名单外参数（\parindent，具名字段）编辑 → param_global 全局
    /// 失效，后续所有段重算（executed 增量 = 32），拒绝原因是全局参数原因。
    #[test]
    fn non_whitelisted_param_edit_global_invalidates_all() {
        let old = "\\parindent=10pt\n\n";
        let new = "\\parindent=20pt\n\n";
        let mut doc = String::from(old);
        for _ in 0..30 {
            doc.push_str("Neutral body paragraph with ordinary words.\n\n");
        }
        doc.push_str("Tail: plain text.\n\n");
        let mut inc = SegmentEngine::new();
        inc.run(&doc);
        let base_executed = inc.stats().executed;
        inc.edit(0, new).unwrap();
        // 编辑段 + 31 后续段全部重算（共 32 段）。
        assert_eq!(
            inc.stats().executed - base_executed,
            32,
            "{:?}",
            inc.last_rejects()
        );
        assert_eq!(
            inc.last_rejects()[1],
            Some(PARAM_GLOBAL_REJECT),
            "{:?}",
            inc.last_rejects()
        );
        assert_eq!(inc.last_rejects()[31], Some(PARAM_GLOBAL_REJECT));
    }

    /// 出错段闸锁：缓存中出错的段在白名单参数变化后必须重算。错误用段末
    /// `\let`（fetch 到输入末尾 → Err "缺少控制序列"），其词法依赖只有
    /// `let`（不在 escapechar 名字集合里）——若没有出错段闸它会被错误复用。
    #[test]
    fn error_segment_reruns_when_attributed_param_changes() {
        let old = "\\escapechar=92\n\n";
        let new = "\\escapechar=33\n\n";
        let neutral = "\\relax\n\n";
        let bad = "\\let\n\n"; // 段末 \let：扫描到输入末尾 → Err
        let mut inc = SegmentEngine::new();
        let results = inc.run(&format!("{old}{neutral}{bad}"));
        assert!(results[2].error.is_some(), "{results:?}");
        assert!(results[..2].iter().all(|r| r.error.is_none()));
        let base_executed = inc.stats().executed;
        inc.edit(0, new).unwrap();
        assert_eq!(
            inc.stats().executed - base_executed,
            2,
            "{:?}",
            inc.last_rejects()
        );
        assert_eq!(
            inc.last_rejects()[1],
            None,
            "中性段应复用：{:?}",
            inc.last_rejects()
        );
        assert_eq!(
            inc.last_rejects()[2],
            Some(PARAM_ERROR_REJECT),
            "{:?}",
            inc.last_rejects()
        );
    }

    /// review P1 锁：`\tracingassigns` 开启时赋值追踪行经 `esc()` 隐式读
    /// escapechar（段内不必出现白名单名字）——改 escapechar 必须全局失效，
    /// 重放后的转录与全量逐字一致。
    #[test]
    fn escapechar_edit_globals_invalidates_when_tracing_assigns_active() {
        let first = "\\tracingassigns=1 \\let\\a\\relax\n\n";
        let old = "\\escapechar=92\n\n";
        let new = "\\escapechar=33\n\n";
        let tail = "\\let\\a\\relax\n\n";
        let tail_deps = lex_deps(tail);
        assert!(!tail_deps.read_cs.contains("escapechar"), "{tail_deps:?}");
        let mut inc = SegmentEngine::new();
        let rs = inc.run(&format!("{first}{old}{tail}"));
        assert!(rs.iter().all(|r| r.error.is_none()), "{rs:?}");
        let before = inc.transcript();
        assert!(before.contains("{reassigning \\a=\\relax}"), "{before:?}");
        assert!(inc.edit(1, new).unwrap().iter().all(|r| r.error.is_none()));
        let mut fresh = SegmentEngine::new();
        let rs = fresh.run(&format!("{first}{new}{tail}"));
        assert!(rs.iter().all(|r| r.error.is_none()), "{rs:?}");
        let want = fresh.transcript();
        assert!(want.contains("{reassigning !a=\\relax}"), "{want:?}");
        assert_eq!(
            inc.last_rejects()[2],
            Some(PARAM_GLOBAL_REJECT),
            "{:?}",
            inc.last_rejects()
        );
        assert_eq!(
            inc.transcript(),
            want,
            "tracing transcript must match fresh"
        );
    }

    /// review P1 锁：`\special` 载荷经 `expand_to_string` 隐式读 escapechar，白名单
    /// 必须登记 `special`——改 escapechar 后该段必须重算（不能沿用旧载荷）。
    #[test]
    fn escapechar_edit_reruns_special_payload_segment() {
        let old = "\\escapechar=92\n\n";
        let new = "\\escapechar=33\n\n";
        let tail = "\\special{\\relax}\n\n";
        assert!(lex_deps(tail).read_cs.contains("special"));
        let mut inc = SegmentEngine::new();
        let rs = inc.run(&format!("{old}{tail}"));
        assert!(rs.iter().all(|r| r.error.is_none()), "{rs:?}");
        let base = inc.stats().executed;
        assert!(inc.edit(0, new).unwrap().iter().all(|r| r.error.is_none()));
        assert_eq!(inc.stats().executed - base, 2, "{:?}", inc.last_rejects());
        assert_eq!(
            inc.last_rejects()[1],
            Some(PARAM_TOUCH_REJECT),
            "{:?}",
            inc.last_rejects()
        );
    }

    /// review P1 锁：`\showtokens` 转录经 `expand_to_string` 隐式读 escapechar；
    /// 编辑 escapechar 后增量转录必须与全量逐字一致。
    #[test]
    fn escapechar_edit_reproduces_showtokens_transcript() {
        let old = "\\escapechar=92\n\n";
        let new = "\\escapechar=33\n\n";
        let tail = "\\showtokens{\\relax}\n\n";
        let mut inc = SegmentEngine::new();
        let rs = inc.run(&format!("{old}{tail}"));
        assert!(rs.iter().all(|r| r.error.is_none()), "{rs:?}");
        let before = inc.transcript();
        assert!(before.contains("\\relax ."), "{before:?}");
        let base = inc.stats().executed;
        assert!(inc.edit(0, new).unwrap().iter().all(|r| r.error.is_none()));
        assert_eq!(inc.stats().executed - base, 2, "{:?}", inc.last_rejects());
        assert_eq!(
            inc.last_rejects()[1],
            Some(PARAM_TOUCH_REJECT),
            "{:?}",
            inc.last_rejects()
        );
        let mut fresh = SegmentEngine::new();
        let rs = fresh.run(&format!("{new}{tail}"));
        assert!(rs.iter().all(|r| r.error.is_none()), "{rs:?}");
        let want = fresh.transcript();
        assert!(want.contains("!relax ."), "{want:?}");
        assert_eq!(inc.transcript(), want);
    }
}
