//! Deterministic paragraph edits: incremental output must equal a fresh compile.

use fastrand::Rng;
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

fn run(rounds: usize, deep: bool) {
    let seed = std::env::var("NTEX_INCR_FUZZ_SEED")
        .ok()
        .map(|v| v.parse().expect("NTEX_INCR_FUZZ_SEED must be u64"))
        .unwrap_or(SEED);
    let rounds = std::env::var("NTEX_INCR_FUZZ_ROUNDS")
        .ok()
        .map(|v| v.parse().expect("NTEX_INCR_FUZZ_ROUNDS must be usize"))
        .unwrap_or(rounds);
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
            0 => {
                let position = WORDS
                    .iter()
                    .position(|w| old.contains(w))
                    .expect("body word");
                let replacement = WORDS[(position + rng.usize(1..WORDS.len())) % WORDS.len()];
                old.replacen(WORDS[position], replacement, 1)
            }
            1 => format!("{} Extra sentence $x+y=z$ ends here. ", old.trim_end()) + "\n\n",
            2 => {
                let trimmed = old.trim_end();
                let end = trimmed.rfind('.').expect("sentence end");
                let previous = trimmed[..end].rfind(". ").expect("previous sentence");
                format!("{}\n\n", &trimmed[..=previous])
            }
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
    println!("incr fuzz: seed={seed} rounds={rounds} deep={deep}");
}

#[test]
fn incr_edit_fuzz_quick() {
    run(24, false);
}

#[test]
#[ignore]
fn incr_edit_fuzz_deep() {
    run(300, true);
}
