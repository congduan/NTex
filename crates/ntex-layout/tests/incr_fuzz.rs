//! Deterministic paragraph edits: incremental output must equal a fresh compile.
//!
//! 第十九刀：文档形状从 1 种（A：plain 段落/行内数学/显示数学/hangindent/marks/
//! count0）扩到 5 种：
//! - B：`\output` 自定义例程（例程内 `\count0` 自增 + `\mark`，`\penalty-10000` 强制断页）；
//! - C：insert/脚注跨页拆分（`\insert254` + `\skip254`，单段超长脚注文本逼拆分）；
//! - D：`\immediate\write` / `\openout` 文件流（run 结束按落盘字节逐字节对拍）；
//! - E：`\halign` 对齐表 + `\parshape` 变宽段落。
//!
//! 第二十刀：
//! - **F**：非 `\immediate\write`（token 列表进 `write_streams.pending`，到 shipout
//!   边界才展开落盘）+ `\openout`/`\closeout`，同样逐字节对拍——覆盖「延迟写」的
//!   回滚重放路径（`\immediate` 形态由 D 覆盖，两者落盘时点不同）。
//! - 文件流形状（D/F）加**非空守卫**：全量侧同为空文件时形状已退化为空跑，判据不再有效。
//! - E 的首段恢复「头定义 + 正文」混合形态。第二十二刀删除文档级 parshape 闸，
//!   补齐对齐行贡献录制；E 的正文编辑 op 0/1/2 同时检查段复用。
//!
//! 第二十三刀：G 为块状/行内 `\input` VFS 注入、文件切换与后续宏读取，
//! 覆盖读指纹复用；每个全量 oracle 使用新 VFS 播种相同的三文件。
//!
//! 每个形状都按同一套「挑段替换/追加/截短」随机编辑，并与全新
//! `IncrementalTypesetter::compile(expected_doc)` 逐位比较 pages/page_counts/fonts；
//! 形状 D/F 另加文件字节比较。每 8 轮对拍 `Typesetter::typeset_dvi` 全量引擎路径。

use fastrand::Rng;

/// 可在测试侧保留句柄、事后读回内容的 VFS（`set_vfs` 吃掉 Box，故用 Rc 共享）。
#[derive(Debug, Clone)]
struct SharedMemVfs(std::rc::Rc<std::cell::RefCell<ntex_io::MemVfs>>);

impl SharedMemVfs {
    /// 返回（注入用句柄，观察用句柄）——两者共享同一份内容。
    fn pair() -> (Self, Self) {
        let rc = std::rc::Rc::new(std::cell::RefCell::new(ntex_io::MemVfs::new()));
        (Self(rc.clone()), Self(rc))
    }

    fn put(&self, path: &str, bytes: &[u8]) {
        ntex_io::Vfs::write(&mut *self.0.borrow_mut(), path, bytes).unwrap();
    }

    fn bytes(&self, path: &str) -> Vec<u8> {
        self.0
            .borrow()
            .get(path)
            .map(|b| b.to_vec())
            .unwrap_or_default()
    }
}

impl ntex_io::Vfs for SharedMemVfs {
    fn read(&mut self, path: &str) -> std::io::Result<Option<Vec<u8>>> {
        self.0.borrow_mut().read(path)
    }
    fn write(&mut self, path: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.0.borrow_mut().write(path, bytes)
    }
    fn append(&mut self, path: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.0.borrow_mut().append(path, bytes)
    }
    fn create_dir_all(&mut self, path: &str) -> std::io::Result<()> {
        self.0.borrow_mut().create_dir_all(path)
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

use ntex_layout::typeset::{IncrementalTypesetter, Typesetter};

const SEED: u64 = 0x4E54_5835_4D35_4631;
const WORDS: [&str; 24] = [
    "the",
    "engine",
    "keeps",
    "checkpoint",
    "each",
    "paragraph",
    "boundary",
    "editing",
    "segment",
    "only",
    "retypesets",
    "affected",
    "lines",
    "reassembles",
    "pages",
    "glue",
    "penalty",
    "breakpoint",
    "boxes",
    "baseline",
    "measure",
    "width",
    "height",
    "depth",
];

fn body(i: usize) -> String {
    let mut s = String::from("Fuzz ");
    for sentence in 0..4 {
        for word in 0..10 {
            s.push_str(WORDS[(i * 7 + sentence * 3 + word * 5) % WORDS.len()]);
            s.push(' ');
        }
        s.pop();
        s.push_str(". ");
    }
    s
}

/// 生成一个长「脚注体」（单段，无空行——plain `\footnote` 非 `\long`）。
fn long_note(i: usize, count: usize) -> String {
    let mut s = String::new();
    for w in 0..count {
        s.push_str(WORDS[(i * 11 + w * 3) % WORDS.len()]);
        s.push(' ');
    }
    s.pop();
    s
}

// ---------------------------------------------------------------------------
// 形状 A：原有 plain 文档（保留原逻辑）
// ---------------------------------------------------------------------------

fn build_doc() -> String {
    let mut s = String::from(
        "\\hsize 300pt\n\\vsize 320pt\n\\parindent 20pt\n\
         \\font\\tenrm=cmr10\n\\tenrm\n\
         \\textfont0=\\tenrm \\scriptfont0=\\tenrm \\scriptscriptfont0=\\tenrm\n\
         \\def\\topic#1{\\par\\vskip 6pt\\noindent #1\\par}\n\n",
    );
    for i in 0..24 {
        match i % 8 {
            0 | 1 | 6 | 7 => s.push_str(&body(i)),
            2 => {
                s.push_str(&body(i));
                s.push_str(" Inline math $x_i + y_i = z_i$ ends here. ");
            }
            3 => {
                s.push_str(&body(i));
                s.push_str("\n$${a \\over b} + x_i = y_i$$\n");
                s.push_str(&body(i + 1));
            }
            4 => {
                for item in 0..3 {
                    s.push_str(&format!(
                        "\\hangindent 20pt\\hangafter 1\\noindent --{} item {} {}\\par\n",
                        WORDS[(i + item) % WORDS.len()],
                        i,
                        item
                    ));
                }
            }
            5 => s.push_str("\\mark{A} Marked paragraph.\\par Read: \\firstmark\\par "),
            _ => unreachable!(),
        }
        if i % 8 == 7 {
            s.push_str("\\count0=\\count0\\advance\\count0 by 1 \\the\\count0\\par ");
        }
        s.push_str("\n\n");
    }
    s.push_str("\\par\n");
    s
}

fn span(segments: &[String], k: usize) -> std::ops::Range<usize> {
    let start: usize = segments[..k].iter().map(String::len).sum();
    start..start + segments[k].len()
}

fn replace(doc: &str, segments: &[String], k: usize, new_text: &str) -> String {
    let range = span(segments, k);
    format!("{}{}{}", &doc[..range.start], new_text, &doc[range.end..])
}

fn toggle(s: &str, a: &str, b: &str) -> String {
    if s.contains(a) {
        s.replacen(a, b, 1)
    } else {
        assert!(s.contains(b), "expected toggle target: {a} or {b}");
        s.replacen(b, a, 1)
    }
}

/// 300 轮累积编辑后段可能退化为单句/无 WORDS 词——此时改走安全追加，
/// 避免 fuzz 因**样例生成**失败中断（案例生成问题 ≠ 引擎分歧）。
fn word_edit(old: &str, rng: &mut Rng) -> String {
    match WORDS.iter().position(|w| old.contains(w)) {
        Some(position) => {
            let replacement = WORDS[(position + rng.usize(1..WORDS.len())) % WORDS.len()];
            old.replacen(WORDS[position], replacement, 1)
        }
        None => format!("{} Extra words.\n\n", old.trim_end()),
    }
}

/// 去掉末句；不足两句时安全追加（同上）。
fn drop_last_sentence(old: &str) -> String {
    let trimmed = old.trim_end();
    if let Some(end) = trimmed.rfind('.') {
        if let Some(previous) = trimmed[..end].rfind(". ") {
            return format!("{}\n\n", &trimmed[..=previous]);
        }
    }
    format!("{} More words.\n\n", trimmed)
}

// ---------------------------------------------------------------------------
// 形状 B/C/D/E：参数化构建 + 编辑
// ---------------------------------------------------------------------------

const HEADER: &str = "\
\\hsize 300pt\n\\vsize 320pt\n\\parindent 0pt\n\
\\font\\tenrm=cmr10\n\\tenrm\n\
\\textfont0=\\tenrm \\scriptfont0=\\tenrm \\scriptscriptfont0=\\tenrm\n";

fn build_b() -> String {
    let mut s = String::from(HEADER);
    s.push_str("\\count0=1\n");
    s.push_str(
        "\\output={\\global\\advance\\count0 by 1 \\mark{OUT\\the\\count0} \\shipout\\box255}\n\n",
    );
    for i in 0..30 {
        s.push_str(&format!("Bfuzz {} ", i));
        s.push_str(&body(i));
        if i % 6 == 5 {
            s.push_str("\\par\\penalty-10000 ");
        }
        s.push_str("\n\n");
    }
    s.push_str("\\par\n");
    s
}

fn build_c() -> String {
    let mut s = String::from(HEADER);
    s.push_str("\\chardef\\footins=254\n\\skip254=10pt\n\n");
    for i in 0..30 {
        s.push_str(&format!("Cfuzz {} ", i));
        s.push_str(&body(i));
        s.push(' ');
        if i % 7 == 3 {
            // 单段超长脚注文本：逼 insert split 跨页。
            s.push_str(&format!(
                "\\insert254{{Cfuzz note {} {} }}\\skip254 ",
                i,
                long_note(i, 60)
            ));
        }
        s.push_str("\n\n");
    }
    s.push_str("\\par\n");
    s
}

fn build_d() -> String {
    let mut s = String::from(HEADER);
    // 段 0 **故意**混放头定义 + `\openout` + 首个正文段（第二十刀）：缓存段的
    // 节点流是在**段内**参数（页目标 `\vsize`）生效后产出的，复用注入前必须先把
    // 参数镜像推到段后值，否则每个行盒各断一张零高页（回归锁见
    // `incremental_tests::mixed_header_first_segment_identity_edit_matches_base`）。
    // 第十九刀曾用「header-only 段 0」规避该接缝，本刀修复后恢复混合形态。
    s.push_str("\\openout0=b19out.txt\n");
    s.push_str(&format!(
        "Dfuzz 0 \\immediate\\write0{{D-line-0}} {}\n\n",
        body(0)
    ));
    for i in 1..30 {
        s.push_str(&format!(
            "Dfuzz {} \\immediate\\write0{{D-line-{}}} {}\n\n",
            i,
            i,
            body(i)
        ));
    }
    s.push_str("\\par\n");
    s
}

fn build_e() -> String {
    let mut s = String::from(HEADER);
    // 段 0 **故意**混放头定义与正文（第二十刀）：第十九刀曾用「header-only 段 0」
    // 规避「首段复用 → 零高空页」接缝，真根因是注入期参数镜像滞后（页目标），
    // 已由 `seed_params_for_injection` 修掉（见形状 D 与 `incremental_tests` 的
    // 混合首段回归锁）。第二十二刀 E 恢复段复用，同时覆盖头段参数播种与
    // 对齐行的缓存贡献录制。
    s.push_str("Efuzz 0 ");
    s.push_str(&body(0));
    s.push_str("\n\n");
    for i in 0..24 {
        match i % 6 {
            0 | 1 => {
                s.push_str(&format!("Efuzz {} ", i));
                s.push_str(&body(i));
                s.push_str("\n\n");
            }
            2 => {
                // 整块 halign 放同一段（内部不得有空行——会切段）。
                s.push_str("\\halign{#\\hfil&\\hfil#\\cr\n");
                for row in 0..4 {
                    s.push_str(&format!(
                        "Efuzz row {} col a & cell {}\\cr\n",
                        row,
                        WORDS[(i + row) % WORDS.len()]
                    ));
                }
                s.push_str("}\n\n");
            }
            _ => {
                s.push_str(&format!("Efuzz {} ", i));
                s.push_str("\\parshape 2 20pt 260pt 40pt 220pt\n");
                s.push_str(&body(i));
                s.push_str("\n\n");
            }
        }
    }
    s.push_str("\\par\n");
    s
}

/// 形状所需的 VFS 输入文件（每次编译实例独立播种一份）。
type VfsFixture = fn() -> Vec<(&'static str, String)>;

/// 形状规格：`ops` 个编辑操作；`pick` 返回该操作可用段下标（header 操作固定 [0]）；
/// `edit` 据操作与随机数生成新段文本；`write_path` 为需要逐字节对拍的落盘文件。
/// `vfs` 提供每个编译实例都需独立播种的输入文件。
struct ShapeSpec {
    name: &'static str,
    build: fn() -> String,
    ops: usize,
    pick: fn(&[String], usize) -> Vec<usize>,
    edit: fn(&str, usize, &mut Rng) -> String,
    write_path: Option<&'static str>,
    vfs: Option<VfsFixture>,
}

fn body_candidates(segments: &[String], marker: &str) -> Vec<usize> {
    segments
        .iter()
        .enumerate()
        .filter_map(|(k, s)| {
            (k > 0 && s.starts_with(marker) && !s.contains("\\parshape")).then_some(k)
        })
        .collect()
}

fn spec_b() -> ShapeSpec {
    ShapeSpec {
        name: "B",
        build: build_b,
        ops: 5,
        pick: |segments, op| {
            if op == 3 {
                vec![0]
            } else if op == 4 {
                segments
                    .iter()
                    .enumerate()
                    .filter_map(|(k, s)| {
                        (s.contains("\\penalty-10000") || s.contains("\\penalty 10000"))
                            .then_some(k)
                    })
                    .collect()
            } else {
                body_candidates(segments, "Bfuzz")
            }
        },
        edit: |old, op, rng| match op {
            0 => word_edit(old, rng),
            1 => format!("{} Extra sentence $x+y=z$ ends here. ", old.trim_end()) + "\n\n",
            2 => drop_last_sentence(old),
            3 => toggle(old, "\\vsize 320pt", "\\vsize 280pt"),
            4 => toggle(old, "\\penalty-10000", "\\penalty 10000"),
            _ => unreachable!(),
        },
        write_path: None,
        vfs: None,
    }
}

fn spec_c() -> ShapeSpec {
    ShapeSpec {
        name: "C",
        build: build_c,
        ops: 4,
        pick: |segments, op| {
            if op == 3 {
                vec![0]
            } else if op == 2 {
                segments
                    .iter()
                    .enumerate()
                    .filter_map(|(k, s)| s.contains("\\insert254").then_some(k))
                    .collect()
            } else {
                body_candidates(segments, "Cfuzz")
            }
        },
        edit: |old, op, rng| match op {
            0 => word_edit(old, rng),
            1 => format!("{} More words about the insert mechanism. ", old.trim_end()) + "\n\n",
            2 => {
                // 截短脚注体：只改 `\insert254{...}` 大括号内的注文，保留 `}` 与 `\skip254`。
                let open = old.find("\\insert254{").expect("insert open");
                let inner_start = open + "\\insert254{".len();
                let close = old[inner_start..].find('}').expect("insert close") + inner_start;
                let note = &old[inner_start..close];
                let words: Vec<&str> = note.split_whitespace().collect();
                let cut = words.len().saturating_sub(12);
                format!(
                    "{}{}{}\n\n",
                    &old[..inner_start],
                    words[..cut].join(" "),
                    &old[close..]
                )
            }
            3 => toggle(old, "\\skip254=10pt", "\\skip254=14pt"),
            _ => unreachable!(),
        },
        write_path: None,
        vfs: None,
    }
}

fn spec_d() -> ShapeSpec {
    ShapeSpec {
        name: "D",
        build: build_d,
        ops: 5,
        pick: |segments, op| {
            if op == 4 {
                vec![0]
            } else {
                body_candidates(segments, "Dfuzz")
            }
        },
        edit: |old, op, rng| match op {
            0 => word_edit(old, rng),
            1 => format!("{} Extra written sentence. ", old.trim_end()) + "\n\n",
            2 => drop_last_sentence(old),
            3 => toggle(old, "D-line-", "D-EDIT-"),
            4 => toggle(old, "\\hsize 300pt", "\\hsize 280pt"),
            _ => unreachable!(),
        },
        write_path: Some("b19out.txt"),
        vfs: None,
    }
}

fn spec_e() -> ShapeSpec {
    ShapeSpec {
        name: "E",
        build: build_e,
        ops: 5,
        pick: |segments, op| {
            if op == 3 {
                vec![0]
            } else if op == 4 {
                segments
                    .iter()
                    .enumerate()
                    .filter_map(|(k, s)| s.contains("\\parshape").then_some(k))
                    .collect()
            } else {
                body_candidates(segments, "Efuzz")
            }
        },
        edit: |old, op, rng| match op {
            0 => word_edit(old, rng),
            1 => format!("{} Extra aligned sentence. ", old.trim_end()) + "\n\n",
            2 => drop_last_sentence(old),
            3 => toggle(old, "\\vsize 320pt", "\\vsize 280pt"),
            4 => toggle(
                old,
                "\\parshape 2 20pt 260pt 40pt 220pt",
                "\\parshape 2 24pt 250pt 44pt 210pt",
            ),
            _ => unreachable!(),
        },
        write_path: None,
        vfs: None,
    }
}

fn build_f() -> String {
    let mut s = String::from(HEADER);
    // 非 `\immediate` 的 `\write`：token 列表进 `write_streams.pending`，到
    // **shipout 边界**才展开并 append（tex.web write_out 语义）。与形状 D 的
    // `\immediate\write` 不同，它的落盘时机与分页几何耦合。
    s.push_str("\\openout0=b20out.txt\n\n");
    for i in 0..30 {
        s.push_str(&format!(
            "Ffuzz {} \\write0{{F-line-{}}} {}\n\n",
            i,
            i,
            body(i)
        ));
    }
    s.push_str("\\par\n\\closeout0\n");
    s
}

fn spec_f() -> ShapeSpec {
    ShapeSpec {
        name: "F",
        build: build_f,
        ops: 5,
        pick: |segments, op| {
            if op == 3 {
                vec![0]
            } else if op == 4 {
                segments
                    .iter()
                    .enumerate()
                    .filter_map(|(k, s)| (k > 0 && s.contains("\\write0{")).then_some(k))
                    .collect()
            } else {
                body_candidates(segments, "Ffuzz")
            }
        },
        edit: |old, op, rng| match op {
            0 => word_edit(old, rng),
            1 => format!("{} Extra sentence about writes. ", old.trim_end()) + "\n\n",
            2 => drop_last_sentence(old),
            3 => toggle(old, "\\vsize 320pt", "\\vsize 280pt"),
            // 改写延迟写的行内容（token 列表在 flush 时展开——名字在此变化）。
            4 => old.replacen("F-line-", "F-edit-", 1),
            _ => unreachable!(),
        },
        write_path: Some("b20out.txt"),
        vfs: None,
    }
}

fn part_text(marker: &str, n: usize) -> String {
    let mut s = format!("\\def\\gmark{{MARK-{marker}}}\n\n");
    for i in 0..n {
        s.push_str(&format!("{marker} {i} "));
        for sentence in 0..3 {
            for word in 0..10 {
                s.push_str(WORDS[(i * 5 + sentence * 7 + word * 3) % WORDS.len()]);
                s.push(' ');
            }
            s.pop();
            s.push_str(". ");
        }
        s.push_str("\n\n");
    }
    s
}

fn build_g() -> String {
    let mut s = String::from(HEADER);
    s.push('\n');
    for i in 0..8 {
        s.push_str(&format!(
            "Gfuzz {i} {}\n\n",
            body(i).trim_start_matches("Fuzz ")
        ));
    }
    s.push_str("\\input{gpart}\n\n");
    for i in 8..16 {
        s.push_str(&format!(
            "Gfuzz {i} {}\n\n",
            body(i).trim_start_matches("Fuzz ")
        ));
    }
    s.push_str("Mark value: \\gmark\\par\n\n");
    s.push_str("Inline include: \\input{ginline} tail words here.\n\n");
    s.push_str("\\par\n");
    s
}

fn fixtures_g() -> Vec<(&'static str, String)> {
    vec![
        ("gpart.tex", part_text("Gpart", 8)),
        ("gpart2.tex", part_text("Gpart2", 5)),
        ("ginline.tex", part_text("Ginline", 1).replace("\n\n", " ")),
    ]
}

fn seed_vfs(spec: &ShapeSpec, vfs: &SharedMemVfs) {
    if let Some(files) = spec.vfs {
        for (path, contents) in files() {
            vfs.put(path, contents.as_bytes());
        }
    }
}

fn spec_g() -> ShapeSpec {
    ShapeSpec {
        name: "G",
        build: build_g,
        ops: 6,
        pick: |segments, op| {
            segments
                .iter()
                .enumerate()
                .filter_map(|(k, s)| {
                    let ok = match op {
                        3 => k == 0,
                        4 => s.contains("\\input{gpart"),
                        5 => s.contains("\\input{ginline}"),
                        _ => k > 0 && s.starts_with("Gfuzz"),
                    };
                    ok.then_some(k)
                })
                .collect()
        },
        edit: |old, op, rng| match op {
            0 | 5 => word_edit(old, rng),
            1 => format!("{} Extra sentence $x+y=z$ ends here. \n\n", old.trim_end()),
            2 => drop_last_sentence(old),
            3 => toggle(old, "\\vsize 320pt", "\\vsize 280pt"),
            4 => toggle(old, "\\input{gpart}", "\\input{gpart2}"),
            _ => unreachable!(),
        },
        write_path: None,
        vfs: Some(fixtures_g),
    }
}

// ---------------------------------------------------------------------------
// 运行器
// ---------------------------------------------------------------------------

fn env_seed() -> u64 {
    std::env::var("NTEX_INCR_FUZZ_SEED")
        .ok()
        .map(|v| v.parse().expect("NTEX_INCR_FUZZ_SEED must be u64"))
        .unwrap_or(SEED)
}

fn env_rounds(default: usize) -> usize {
    std::env::var("NTEX_INCR_FUZZ_ROUNDS")
        .ok()
        .map(|v| v.parse().expect("NTEX_INCR_FUZZ_ROUNDS must be usize"))
        .unwrap_or(default)
}

fn run(rounds: usize, deep: bool) {
    let seed = env_seed();
    let rounds = env_rounds(rounds);
    let mut rng = Rng::with_seed(seed);
    let mut doc = build_doc();
    let mut it = IncrementalTypesetter::with_tfm_paginated();
    let initial = it.compile(&doc).expect("initial compile");
    assert!(initial.pages.len() >= 2, "fixture should span pages");
    for r in 0..rounds {
        let segments = it.segments().to_vec();
        assert_eq!(
            segments.concat(),
            doc,
            "round={r} seed={seed}: segment drift"
        );
        let ops = if deep { 7 } else { 6 };
        // 候选池按操作挑：编辑令段落互相合并/截短后，某个操作可能暂时无候选
        // （例如只剩单句的正文段落放不进 op=2 的「去末句」形）——换下一个操作
        // 重试，而不是让 fuzz 因**样例生成**失败中断（案例生成问题 ≠ 引擎分歧）。
        let pick_candidates = |op: usize, segments: &[String]| -> Vec<usize> {
            segments
                .iter()
                .enumerate()
                .filter_map(|(k, s)| {
                    (k > 0
                        && s.starts_with("Fuzz ")
                        && !s.contains("\\count0")
                        && (if op == 3 {
                            s.contains("$$")
                        } else {
                            !s.contains("$$")
                        })
                        && (op != 2 || s.trim_end().matches(". ").count() >= 2))
                        .then_some(k)
                })
                .collect()
        };
        let mut op = rng.usize(0..ops);
        let mut candidates = pick_candidates(op, &segments);
        for _ in 0..ops {
            if !candidates.is_empty() || op == 4 || op == 5 {
                break;
            }
            op = (op + 1) % ops;
            candidates = pick_candidates(op, &segments);
        }
        let k = if op == 4 || op == 5 {
            0
        } else {
            assert!(!candidates.is_empty(), "round={r} op={op}: 无候选段");
            candidates[rng.usize(0..candidates.len())]
        };
        let old = &segments[k];
        let new_text = match op {
            0 => word_edit(old, &mut rng),
            1 => format!("{} Extra sentence $x+y=z$ ends here. ", old.trim_end()) + "\n\n",
            2 => drop_last_sentence(old),
            3 => {
                if old.contains("$$x+y=z$$") {
                    old.replacen("$$x+y=z$$", "", 1)
                } else {
                    format!("{} $$x+y=z$$\n\n", old.trim_end())
                }
            }
            4 => toggle(old, "\\vskip 6pt", "\\vskip 4pt"),
            5 => toggle(old, "\\hsize 300pt", "\\hsize 280pt"),
            6 => old.replacen(". ", ".\n\n", 1),
            _ => unreachable!(),
        };
        let expected_doc = replace(&doc, &segments, k, &new_text);
        if let Ok(dir) = std::env::var("NTEX_INCR_FUZZ_DUMP") {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(format!("{dir}/doc-{r}.tex"), &doc);
            let _ = std::fs::write(format!("{dir}/new-{r}.txt"), &new_text);
            let _ = std::fs::write(
                format!("{dir}/meta-{r}.txt"),
                format!("r={r} k={k} op={op} segments={}\n", segments.len()),
            );
        }
        let out = it.edit(k, &new_text).expect("legal edit");
        let context = format!("round={r} op={op} seg={k} seed={seed}");
        assert_eq!(
            it.segments().concat(),
            expected_doc,
            "{context}: segment drift"
        );
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        let reference = fresh.compile(&expected_doc).expect("fresh compile");
        let mismatch = format!(
            "{context}: 增量 != 全量（页数 {} vs {}）",
            out.pages.len(),
            reference.pages.len()
        );
        assert!(
            out.pages == reference.pages,
            "{mismatch}; first differing page={:?}; stats={:?}; rejects={:?}; old={old:?}; new={new_text:?}",
            out.pages.iter().zip(&reference.pages).position(|(a, b)| a != b), it.stats(), it.last_rejects()
        );
        assert_eq!(out.page_counts, reference.page_counts, "{mismatch}");
        assert_eq!(out.fonts, reference.fonts, "{mismatch}");
        assert!(!out.pages.is_empty(), "{context}: no pages");
        if r % 8 == 0 {
            let mut ts = Typesetter::with_tfm_paginated();
            let (pages, fonts) = ts.typeset_dvi(&expected_doc).expect("engine full compile");
            assert_eq!(reference.pages, pages, "{context}: pipeline != engine");
            assert_eq!(
                reference.fonts, fonts,
                "{context}: pipeline fonts != engine"
            );
        }
        doc = expected_doc;
    }
    println!("incr fuzz A: seed={seed} rounds={rounds} deep={deep}");
}

fn run_shape(spec: &ShapeSpec, rounds: usize, deep: bool) {
    let seed = env_seed();
    let rounds = env_rounds(rounds);
    let mut rng = Rng::with_seed(seed);
    let mut doc = (spec.build)();
    let needs_vfs = spec.write_path.is_some() || spec.vfs.is_some();

    let (it_vfs, it_obs) = SharedMemVfs::pair();
    seed_vfs(spec, &it_obs);
    let mut it = IncrementalTypesetter::with_tfm_paginated();
    if needs_vfs {
        it.set_vfs(Box::new(it_vfs));
    }
    let initial = it.compile(&doc).expect("initial compile");
    assert!(
        initial.pages.len() >= 2,
        "{} fixture should span pages, got {}",
        spec.name,
        initial.pages.len()
    );

    for r in 0..rounds {
        let segments = it.segments().to_vec();
        assert_eq!(
            segments.concat(),
            doc,
            "{} round={r} seed={seed}: segment drift",
            spec.name
        );
        let mut op = rng.usize(0..spec.ops);
        let mut candidates = (spec.pick)(&segments, op);
        for _ in 0..spec.ops {
            if !candidates.is_empty() {
                break;
            }
            op = (op + 1) % spec.ops;
            candidates = (spec.pick)(&segments, op);
        }
        assert!(
            !candidates.is_empty(),
            "{} round={r} op={op}: 无候选段",
            spec.name
        );
        let k = candidates[rng.usize(0..candidates.len())];
        let old = &segments[k];
        let new_text = (spec.edit)(old, op, &mut rng);
        let expected_doc = replace(&doc, &segments, k, &new_text);

        let (fresh_vfs, fresh_obs) = SharedMemVfs::pair();
        seed_vfs(spec, &fresh_obs);
        let mut fresh = IncrementalTypesetter::with_tfm_paginated();
        if needs_vfs {
            fresh.set_vfs(Box::new(fresh_vfs));
        }

        let out = it.edit(k, &new_text).expect("legal edit");
        let context = format!("{} round={r} op={op} seg={k} seed={seed}", spec.name);
        if ["E", "G"].contains(&spec.name) && op <= 2 {
            if spec.name == "E" {
                assert!(old.starts_with("Efuzz") && !old.contains("\\parshape"));
            } else {
                assert!(old.starts_with("Gfuzz") && !old.contains("\\input"));
            }
            assert!(
                it.stats().reused > 0,
                "{context}: 正文编辑应复用段，stats={:?}",
                it.stats()
            );
        }
        assert_eq!(
            it.segments().concat(),
            expected_doc,
            "{context}: segment drift"
        );
        let reference = fresh.compile(&expected_doc).expect("fresh compile");
        let mismatch = format!(
            "{context}: 增量 != 全量（页数 {} vs {}）",
            out.pages.len(),
            reference.pages.len()
        );
        assert!(
            out.pages == reference.pages,
            "{mismatch}; first differing page={:?}; stats={:?}; rejects={:?}; old={old:?}; new={new_text:?}",
            out.pages.iter().zip(&reference.pages).position(|(a, b)| a != b), it.stats(), it.last_rejects()
        );
        assert_eq!(out.page_counts, reference.page_counts, "{mismatch}");
        assert_eq!(out.fonts, reference.fonts, "{mismatch}");
        assert!(!out.pages.is_empty(), "{context}: no pages");
        if let Some(path) = spec.write_path {
            let incr_bytes = it_obs.bytes(path);
            let fresh_bytes = fresh_obs.bytes(path);
            // 非空守卫：写通道若从未真正落盘，两侧同为 0 字节会让本形状静默变成
            // 「空跑」——文件流形状的判据必须建立在真有内容上。
            assert!(
                !fresh_bytes.is_empty(),
                "{context}: 全量侧写流为空——形状未真正覆盖写通道"
            );
            assert_eq!(
                incr_bytes,
                fresh_bytes,
                "{context}: 文件字节不一致（增量 vs 全量）\n增量={:?}\n全量={:?}",
                String::from_utf8_lossy(&incr_bytes),
                String::from_utf8_lossy(&fresh_bytes),
            );
        }
        if r % 8 == 0 {
            let mut ts = Typesetter::with_tfm_paginated();
            if needs_vfs {
                let (probe_vfs, _) = SharedMemVfs::pair();
                seed_vfs(spec, &probe_vfs);
                ts.set_vfs(Box::new(probe_vfs));
            }
            let (pages, fonts) = ts.typeset_dvi(&expected_doc).expect("engine full compile");
            assert_eq!(reference.pages, pages, "{context}: pipeline != engine");
            assert_eq!(
                reference.fonts, fonts,
                "{context}: pipeline fonts != engine"
            );
        }
        doc = expected_doc;
    }
    println!(
        "incr fuzz {}: seed={seed} rounds={rounds} deep={deep}",
        spec.name
    );
}

// ---------------------------------------------------------------------------
// 测试入口
// ---------------------------------------------------------------------------

#[test]
fn incr_edit_fuzz_quick() {
    run(24, false);
}

#[test]
#[ignore]
fn incr_edit_fuzz_deep() {
    run(300, true);
}

#[test]
fn incr_shape_b_quick() {
    run_shape(&spec_b(), 24, false);
}
#[test]
#[ignore]
fn incr_shape_b_deep() {
    run_shape(&spec_b(), 300, true);
}

#[test]
fn incr_shape_c_quick() {
    run_shape(&spec_c(), 24, false);
}
#[test]
#[ignore]
fn incr_shape_c_deep() {
    run_shape(&spec_c(), 300, true);
}

#[test]
fn incr_shape_d_quick() {
    run_shape(&spec_d(), 24, false);
}
#[test]
#[ignore]
fn incr_shape_d_deep() {
    run_shape(&spec_d(), 300, true);
}

#[test]
fn incr_shape_e_quick() {
    run_shape(&spec_e(), 24, false);
}
#[test]
#[ignore]
fn incr_shape_e_deep() {
    run_shape(&spec_e(), 300, true);
}

#[test]
fn incr_shape_f_quick() {
    run_shape(&spec_f(), 24, false);
}
#[test]
#[ignore]
fn incr_shape_f_deep() {
    run_shape(&spec_f(), 300, true);
}

#[test]
fn incr_shape_g_quick() {
    run_shape(&spec_g(), 24, false);
}
#[test]
#[ignore]
fn incr_shape_g_deep() {
    run_shape(&spec_g(), 300, true);
}
