use super::*;

impl NodeBuilder {
    /// 页构建器只在处理 Ins 时读三联数组。未出现的类（如 LaTeX 的
    /// count@/skip@）录制变更证据但不立即置闸；复用时按活已用类重新校验。
    /// 已产出该类 Ins 且本段已有材料后改值（含组尾恢复），注入不能复现
    /// 读取时点（也含 hold-over 重试），保守执行。未来段读还原后的段后值。
    fn note_insert_reg_change(&mut self, idx: usize, changed: bool) {
        if changed
            && !self.page_state.in_output_group
            && self
                .record_main
                .as_ref()
                .is_some_and(|nodes| !nodes.is_empty())
        {
            self.late_insert_regs.insert(idx);
            if self.page_state.used_insert_classes.contains(&idx) {
                self.param_after_material = true;
            }
        }
    }
}

impl PageSink for NodeBuilder {
    fn page_dimen(&self, index: u8) -> i64 {
        self.page_state
            .page
            .page_dimen(index, self.page_state.in_output_group)
    }
    fn set_page_dimen(&mut self, index: u8, value: i64) {
        self.page_state.page.set_page_dimen(index, value);
    }
    fn output_defined(&mut self, defined: bool) -> Result<()> {
        self.page_state.output_defined = defined;
        if !defined {
            // 例程恢复未定义：未处理页面无法再经例程产出，直接丢弃（TeX 语义）
            self.page_state.pending_pages.clear();
            self.page_state.page.clear_fired_penalties();
        }
        Ok(())
    }
    fn output_pending(&self) -> bool {
        !self.page_state.pending_pages.is_empty()
    }
    fn take_output_pending(&mut self) -> bool {
        self.output_pending()
    }
    fn output_pending_count(&self) -> usize {
        self.page_state.pending_pages.len()
    }
    fn output_consumed(&mut self) -> bool {
        self.page_state.output_consumed_count > 0
    }
    fn discard_pending_pages(&mut self) {
        self.page_state.pending_pages.clear();
        // 队列与断点惩罚一一对应，丢弃页面时同步丢弃惩罚
        self.page_state.page.clear_fired_penalties();
    }
    fn output_break_penalty(&mut self) -> Option<i64> {
        // 每次注入取走队首页的断点惩罚（take 语义：无新点火不重复读同一值，
        // 与单槽口径一致）；队空回退最近一次点火值——\setbox255 直接种页没有
        // fire_up，tex.web 中 \outputpenalty 是只写不清的全局整数
        let _ = std::mem::take(&mut self.page_state.output_consumed_count);
        self.page_state.page.take_front_output_penalty()
    }
    fn insert_penalties(&self) -> i64 {
        // M6：页面构建器的插入物累计——投机 builder 的页状态从 S0 克隆，
        // 不含窗口内前段对页面的推进（RFC-5 §3.5 黑名单项）。
        self.mark_spec_taint();
        self.page_state.page.insert_penalties()
    }
    fn take_page_shipped(&mut self) -> bool {
        std::mem::take(&mut self.page_state.page_shipped)
    }
    fn default_output_routine(&mut self) {
        // tex.web @<Perform the default output routine@>：待处理页面不经用户
        // 例程直接 shipout（dead cycles 分支——`\output` 例程从不 ship 时）。
        self.page_state.page.clear_fired_penalties();
        // 本路径不经过 GroupKind::Output 闭组：fire_up 暂存的 held-over insert
        // 前缀须在此回投主贡献列表前端（排在 fire_up 余料之前），否则收尾判据
        // （页空 + 贡献无可冲材料）看不见它，余量静默丢失。
        let prefix = self.page_state.page.take_new_page_prefix();
        if !prefix.is_empty() {
            self.lists[0].splice(0..0, prefix);
        }
        while let Some(p) = self.page_state.pending_pages.pop_front() {
            self.ship_page(p);
        }
    }
    /// `\count<n>` 赋值镜像（输出例程刀 5 页号链）：shipout 页标签与 DVI bop
    /// 计数的取值源（tex.web ship_out L12694 直接读 count(j)）。
    fn count_changed(&mut self, idx: usize, value: i64) -> Result<()> {
        let changed = self
            .page_state
            .insert_regs
            .counts()
            .get(idx)
            .is_some_and(|old| *old != value);
        self.note_insert_reg_change(idx, changed);
        self.page_state.insert_regs.set_count(idx, value);
        self.count_changed(idx, value);
        Ok(())
    }
    fn dimen_changed(&mut self, idx: usize, value: i64) -> Result<()> {
        let changed = self
            .page_state
            .insert_regs
            .dimens()
            .get(idx)
            .is_some_and(|old| *old != value);
        self.note_insert_reg_change(idx, changed);
        self.page_state.insert_regs.set_dimen(idx, value);
        Ok(())
    }
    fn skip_changed(&mut self, idx: usize, value: ntex_core::Glue) -> Result<()> {
        let changed = self
            .page_state
            .insert_regs
            .skips()
            .get(idx)
            .is_some_and(|old| *old != value);
        self.note_insert_reg_change(idx, changed);
        self.page_state.insert_regs.set_skip(idx, value);
        Ok(())
    }
    // ---- ETRIP 冲刺：e-TeX marks 族查询 ----
    // （注意：轮转在 feed_one 产出页时立即执行，不在查询时修改状态。）
    //
    // M6：marks 随断页轮转演化——投机 builder 的 marks 是 S0 时刻的值，不含
    // 窗口内前段造成的轮转 → 读取即 taint（段作废）。
    fn topmarks(&self, class: i64) -> String {
        self.mark_spec_taint();
        self.page_state
            .marks_top
            .get(&class)
            .cloned()
            .unwrap_or_default()
    }
    fn firstmarks(&self, class: i64) -> String {
        self.mark_spec_taint();
        self.page_state
            .marks_first
            .get(&class)
            .cloned()
            .unwrap_or_default()
    }
    fn botmarks(&self, class: i64) -> String {
        self.mark_spec_taint();
        self.page_state
            .marks_bot
            .get(&class)
            .cloned()
            .unwrap_or_default()
    }
    fn splitfirstmarks(&self, class: i64) -> String {
        self.mark_spec_taint();
        self.page_state
            .marks_split_first
            .get(&class)
            .cloned()
            .unwrap_or_default()
    }
    fn splittopmarks(&self, class: i64) -> String {
        self.mark_spec_taint();
        self.page_state
            .marks_split_top
            .get(&class)
            .cloned()
            .unwrap_or_default()
    }
    fn splitbotmarks(&self, class: i64) -> String {
        self.mark_spec_taint();
        self.page_state
            .marks_split_bot
            .get(&class)
            .cloned()
            .unwrap_or_default()
    }
    fn topmarks_tokens(&self, class: i64) -> Vec<ntex_core::Token> {
        self.mark_spec_taint();
        self.page_state
            .marks_top_tokens
            .get(&class)
            .cloned()
            .unwrap_or_default()
    }
    fn firstmarks_tokens(&self, class: i64) -> Vec<ntex_core::Token> {
        self.mark_spec_taint();
        self.page_state
            .marks_first_tokens
            .get(&class)
            .cloned()
            .unwrap_or_default()
    }
    fn botmarks_tokens(&self, class: i64) -> Vec<ntex_core::Token> {
        self.mark_spec_taint();
        self.page_state
            .marks_bot_tokens
            .get(&class)
            .cloned()
            .unwrap_or_default()
    }
    fn splitfirstmarks_tokens(&self, class: i64) -> Vec<ntex_core::Token> {
        self.mark_spec_taint();
        self.page_state
            .marks_split_first_tokens
            .get(&class)
            .cloned()
            .unwrap_or_default()
    }
    fn splittopmarks_tokens(&self, class: i64) -> Vec<ntex_core::Token> {
        self.mark_spec_taint();
        self.page_state
            .marks_split_top_tokens
            .get(&class)
            .cloned()
            .unwrap_or_default()
    }
    fn splitbotmarks_tokens(&self, class: i64) -> Vec<ntex_core::Token> {
        self.mark_spec_taint();
        self.page_state
            .marks_split_bot_tokens
            .get(&class)
            .cloned()
            .unwrap_or_default()
    }
    /// `\insert<num>{`：下一个组为 insert 组（tex.web group_code=insert_group=11）。
    ///
    /// tex.web `begin_insert_or_adjust`：`scan_eight_bit_int` → `saved(0):=cur_val`
    /// → `new_save_level(insert_group); scan_left_brace; normal_paragraph; push_nest;
    /// mode:=-vmode`——组体由主循环在内部垂直模式照常排版，`}` 处 group_end 的
    /// Insert 臂 vpack(natural) 后挂 ins_node（体排版在此真正发生，脚注文本因此
    /// 可回流页底）。`\insert255` 按 tex.web 报错并改道 0（box 255 是页面寄存器）
    /// ——否则 fire_up 累积会写穿 [`PAGE_BOX`] 页队列。
    fn insert_begin(&mut self, class: usize) -> Result<()> {
        let mut class = class;
        if class == PAGE_BOX {
            self.report_error("You can't \\insert255.");
            self.report_help("I'm changing to \\insert0; box 255 is special.");
            class = 0;
        }
        self.box_state.pending_kind = Some(GroupKind::Insert);
        self.box_state.pending_insert_class = class;
        Ok(())
    }
    /// `\vadjust{...}`：下一个组为 adjust 组，体在内部垂直模式排版。
    fn vadjust(&mut self, toks: Vec<Token>) -> Result<()> {
        debug_assert!(toks.is_empty());
        self.box_state.pending_kind = Some(GroupKind::VAdjust);
        Ok(())
    }
    /// 输出例程的隐式组：组种类 8（output group，tex.web group_code）。
    fn output_routine_begin(&mut self) -> Result<()> {
        self.box_state.pending_kind = Some(GroupKind::Output);
        Ok(())
    }
    /// Store both the diagnostic spelling and the exact mark token list.
    fn mark(&mut self, class: Option<i64>, text: String) -> Result<()> {
        let tokens = text
            .chars()
            .map(|ch| {
                ntex_core::Token::char(
                    if ch == ' ' {
                        ntex_core::Catcode::Space
                    } else {
                        ntex_core::Catcode::Other
                    },
                    ch as u32,
                )
            })
            .collect();
        self.mark_tokens(class, tokens, text)
    }
    fn mark_tokens(
        &mut self,
        class: Option<i64>,
        tokens: Vec<ntex_core::Token>,
        text: String,
    ) -> Result<()> {
        let c = class.unwrap_or(0);
        self.page_state
            .marks_first
            .entry(c)
            .or_insert_with(|| text.clone());
        self.page_state.marks_bot.insert(c, text.clone());
        self.page_state
            .marks_first_tokens
            .entry(c)
            .or_insert_with(|| tokens.clone());
        self.page_state.marks_bot_tokens.insert(c, tokens.clone());
        self.append(Node::Mark {
            class,
            text,
            tokens,
        });
        Ok(())
    }
    fn take_write_flush_pending(&mut self) -> bool {
        let v = self.page_state.write_flush_pending;
        self.page_state.write_flush_pending = false;
        v
    }
}
