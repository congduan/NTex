//! eqtb（等价表）槽：控制序列的运行时含义（RFC-1 §5）。
//!
//! 设计要点：
//! - token 只含 csid，等价关系一律查 eqtb 槽；
//! - 宏定义槽版本化（[`Versioned`]），供 M5 增量依赖追踪；
//! - `\let` 走 [`EqSlot::Alias`] 间接（不复制宏体）。

use std::rc::Rc;
use std::sync::Arc;

use crate::catcode::Catcode;
use crate::macrodef::MacroDef;
use crate::version::{Version, Versioned};

/// 控制序列的等价槽。
#[derive(Debug, Clone, PartialEq)]
pub enum EqSlot {
    /// 未定义。
    Undefined,
    /// 宏定义（版本化）。
    Macro(Versioned<Arc<MacroDef>>),
    /// 内建原语。
    Primitive(Primitive),
    /// `\let` 别名（cs → cs）。
    Alias(u32),
    /// `\let` 到字符（`char_given: false`）或 `\chardef` 绑定（`char_given: true`）。
    Char {
        catcode: Catcode,
        charcode: u32,
        char_given: bool,
    },
    /// 字体选择器（M3-4）：`\font\cs=cmr10` 定义；执行时设置当前字体。
    Font(u32),
    /// 寄存器引用（M3 收尾）：`\newcount\cs` 等把 cs 绑定到某寄存器槽。
    Register(crate::register::RegKind, usize),
    /// 流引用（RFC-3）：`\newwrite`/`\newread` 分配的流号（独立于 count 槽）。
    Stream(StreamKind, usize),
    /// 数学字符（ETRIP）：`\mathchardef\cs=<num>` 绑定（类<<15 | 族<<8 | 字符）。
    MathChar(u32),
}

/// 流类别（RFC-3）：读流（`\openin`/`\read`）与写流（`\openout`/`\write`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    Read,
    Write,
}

/// eqtb：按 csid 索引的等价槽数组。
///
/// **槽向量写时复制（M5 阶段六第七刀）**：`slots` 是 `Rc<Vec<EqSlot>>`，
/// 段边界检查点捕获（[`crate::expand::Expander::capture_checkpoint`]）只加
/// 一次引用计数，不再整份深拷贝（实测 465 槽：6.8µs → 0.11µs/次捕获，随槽量
/// 线性放大）。写路径一律经 `Rc::make_mut`：捕获后有写才克隆一次，本次写完
/// 引擎独占、下次捕获再 O(1)。语义与裸 `Vec` 完全等价——「拷贝变引用计数」
/// 是唯一变化，不含任何「相等⇒跳过」的优化。
///
/// 线程前提：M6 投机是 `fork_isolated` 的 fork 式顺序执行（无真线程）；
/// 将来真并行时这条路径升 `Arc` + 写侧锁（`Arc::make_mut` 需要 `Clone`，
/// 语义同形），届时 `levels` 与 `slots` 的一致性需同一把锁保护。
#[derive(Debug, Clone, Default)]
pub struct Eqtb {
    slots: Rc<Vec<EqSlot>>,
    /// 每槽"当前含义的层级"（tex.web eq_level，仅两档）：
    /// 0 = 全局（tex.web level_one；初值/`.fmt` 载入后均为此），
    /// 1 = 组内局部赋值后的当前值。unsave 恢复时层级为 0 的槽 **retain**
    /// （tex.web @<Store save_stack[save_ptr] in eqtb[p], unless eqtb[p]
    /// holds a global value@>）——组内"先局部触碰、后 \global 赋值"的陈旧
    /// save 条目不得把全局定义恢复掉（expl3 `\group_begin: …
    /// \cs_gset… \group_end:` 变体生成即依赖此语义）。
    levels: Vec<u8>,
}

impl Eqtb {
    pub fn new() -> Self {
        Self::default()
    }

    /// 确保 csid 槽存在（自动扩展为 `Undefined`）。
    fn ensure(&mut self, csid: u32) {
        // 写时复制：共享中的槽向量在此分离一次（`make_mut` 在唯一持有时零开销）。
        let slots = Rc::make_mut(&mut self.slots);
        while (slots.len() as u32) <= csid {
            slots.push(EqSlot::Undefined);
            self.levels.push(0);
        }
    }

    /// 读取槽（越界视为未定义）。
    pub fn slot(&self, csid: u32) -> &EqSlot {
        self.slots.get(csid as usize).unwrap_or(&EqSlot::Undefined)
    }

    /// 槽层级（越界 = 全局）。
    pub fn level(&self, csid: u32) -> u8 {
        self.levels.get(csid as usize).copied().unwrap_or(0)
    }

    /// 记槽层级（与槽值赋值配对调用）。
    pub fn set_level(&mut self, csid: u32, level: u8) {
        self.ensure(csid);
        self.levels[csid as usize] = level;
    }

    /// 可变槽（自动扩展；写时复制分离在 [`Self::ensure`] 内完成）。
    pub fn slot_mut(&mut self, csid: u32) -> &mut EqSlot {
        self.ensure(csid);
        &mut Rc::make_mut(&mut self.slots)[csid as usize]
    }

    /// 定义宏：已有宏槽则 bump 版本（保持版本单调），否则新建。
    ///
    /// **内容不变的重定义保留原槽**（`\def\x{same}` 空转重定义）：版本号不 bump、
    /// 宏体 `Arc` 身份不动。这是 M5 依赖追踪的两条不变量的落地保证——
    /// version.rs 头注约定「增必改」（版本递增必须对应内容变化），而此前
    /// 空转重定义也会 bump，违反约定；同时快照/链偏差判定的 `Arc::ptr_eq`
    /// 快路径（incremental::snapshot::slot_semantically_equal）得以命中，
    /// 空转重定义不再触发逐 token 深比较。比较用 `MacroDef::PartialEq`
    /// （只比参数规格与宏体，不比字节码缓存）= 语义相等。
    pub fn define_macro(&mut self, csid: u32, def: MacroDef) {
        let slot = self.slot_mut(csid);
        match slot {
            EqSlot::Macro(v) => {
                if v.value.as_ref() != &def {
                    v.bump(Arc::new(def));
                }
            }
            _ => *slot = EqSlot::Macro(Versioned::new(Arc::new(def))),
        }
    }

    /// 注册原语。
    pub fn set_primitive(&mut self, csid: u32, prim: Primitive) {
        *self.slot_mut(csid) = EqSlot::Primitive(prim);
    }

    /// `\let\cs\other`：cs → Alias(other)。
    pub fn alias(&mut self, csid: u32, target: u32) {
        *self.slot_mut(csid) = EqSlot::Alias(target);
    }

    /// `\let\cs=x`：cs 等价于字符 token。
    pub fn char_alias(&mut self, csid: u32, catcode: Catcode, charcode: u32) {
        *self.slot_mut(csid) = EqSlot::Char {
            catcode,
            charcode,
            char_given: false,
        };
    }

    /// `\font\cs=<名字>`：cs 定义为字体选择器。
    pub fn set_font(&mut self, csid: u32, font: u32) {
        *self.slot_mut(csid) = EqSlot::Font(font);
    }

    /// cs 绑定寄存器槽（引擎初始化期的 `\dimendef` 等价；全局层，无保存栈）。
    pub fn set_register(&mut self, csid: u32, kind: crate::register::RegKind, idx: usize) {
        *self.slot_mut(csid) = EqSlot::Register(kind, idx);
    }

    /// 槽版本（供 M5 依赖追踪；Undefined 返回 None）。
    pub fn version_of(&self, csid: u32) -> Option<Version> {
        match self.slot(csid) {
            EqSlot::Macro(v) => Some(v.version),
            _ => None,
        }
    }

    /// 全部槽（`.fmt` 快照：导出用）。
    pub fn slots(&self) -> &[EqSlot] {
        self.slots.as_slice()
    }

    /// 槽向量的共享句柄（M5 阶段六第七刀：段边界检查点捕获 = 一次引用计数）。
    pub(crate) fn slots_shared(&self) -> Rc<Vec<EqSlot>> {
        Rc::clone(&self.slots)
    }

    /// 整体替换槽（`.fmt` 快照：加载用）。层级全部复位为全局——
    /// dump 后的槽语义上等同初表原语（tex.web level_one）。
    pub fn replace_slots(&mut self, slots: Vec<EqSlot>) {
        self.levels = vec![0; slots.len()];
        self.slots = Rc::new(slots);
    }

    /// 整体替换槽（共享句柄；检查点还原用）。层级复位语义同 [`Self::replace_slots`]。
    ///
    /// 还原后引擎与检查点共享同一份槽向量：引擎下次写经 `Rc::make_mut` 自动
    /// 分离，检查点持有旧副本不被污染。
    pub(crate) fn replace_slots_shared(&mut self, slots: Rc<Vec<EqSlot>>) {
        self.levels = vec![0; slots.len()];
        self.slots = slots;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catcode::Catcode;
    use crate::token::Token;

    fn tiny_def() -> MacroDef {
        MacroDef {
            params: crate::macrodef::ParamSpec {
                num_params: 0,
                long: false,
                text: Default::default(),
            },
            body: Arc::from([Token::char(Catcode::Letter, b'A' as u32)]),
            code: None,
            protected: false,
            outer: false,
            active_slot: false,
        }
    }

    #[test]
    fn undefined_by_default() {
        let e = Eqtb::new();
        assert_eq!(e.slot(100), &EqSlot::Undefined);
    }

    #[test]
    fn define_macro_bumps_version() {
        let mut e = Eqtb::new();
        e.define_macro(1, tiny_def());
        let v1 = e.version_of(1).unwrap();
        let other = {
            let mut d = tiny_def();
            d.body = Arc::from([Token::char(Catcode::Letter, b'B' as u32)]);
            d
        };
        e.define_macro(1, other);
        let v2 = e.version_of(1).unwrap();
        assert!(v2 > v1);
    }

    /// 内容不变的重定义不 bump 版本（「增必改」不变量；M5 快照判定
    /// `Arc::ptr_eq` 快路径依赖 Arc 身份保留）。
    #[test]
    fn define_macro_noop_redefinition_keeps_slot() {
        let mut e = Eqtb::new();
        e.define_macro(1, tiny_def());
        let v1 = e.version_of(1).unwrap();
        let before = match e.slot(1) {
            EqSlot::Macro(m) => Arc::clone(&m.value),
            _ => panic!("槽应为宏槽"),
        };
        e.define_macro(1, tiny_def());
        let v2 = e.version_of(1).unwrap();
        assert_eq!(v2, v1);
        // Arc 身份保留：同内容重定义不换宏体指针
        match e.slot(1) {
            EqSlot::Macro(m) => assert!(Arc::ptr_eq(&m.value, &before)),
            _ => panic!("槽应为宏槽"),
        }
        // 内容变化的重定义仍须 bump 且换指针
        let mut other = tiny_def();
        other.body = Arc::from([Token::char(Catcode::Letter, b'B' as u32)]);
        e.define_macro(1, other);
        assert!(e.version_of(1).unwrap() > v2);
    }

    #[test]
    fn alias_redirects() {
        let mut e = Eqtb::new();
        e.alias(2, 3);
        assert_eq!(e.slot(2), &EqSlot::Alias(3));
    }

    #[test]
    fn char_alias_stores_catcode() {
        let mut e = Eqtb::new();
        e.char_alias(4, Catcode::Other, b'x' as u32);
        assert_eq!(
            e.slot(4),
            &EqSlot::Char {
                catcode: Catcode::Other,
                charcode: b'x' as u32,
                char_given: false,
            }
        );
    }

    #[test]
    fn ensure_grows_to_csid() {
        let mut e = Eqtb::new();
        e.set_primitive(50, Primitive::Relax);
        assert_eq!(e.slot(50), &EqSlot::Primitive(Primitive::Relax));
        // 中间槽保持 Undefined
        assert_eq!(e.slot(49), &EqSlot::Undefined);
    }

    #[test]
    fn set_font_slot() {
        let mut e = Eqtb::new();
        e.set_font(7, 3);
        assert_eq!(e.slot(7), &EqSlot::Font(3));
    }
}

// Primitive 枚举（include! 嵌入）
include!("primitive.rs");
