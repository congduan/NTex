#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""从仓库随行 TeX 资产生成 `crates/ntex-pdf/src/glyphlist.rs` 的字形名→Unicode 表。

数据源（均在 assets/tex-minimal 内，随仓库分发）：
- `tex/generic/pdftex/glyphtounicode.tex`
  （lcdf-typetools glyphtounicode.tex v2.95，聚合 Adobe glyphlist.txt v2.0 与
  texglyphlist.txt v2.95；随 pdftex 以 GPL 发布）的通用条目 = 基础表；
- `tex/latex/base/glyphtounicode-cmex.tex`（LPPL 1.3c；cmex 顶端族覆盖：
  原表 PUA 值 → 标准 Unicode，如 arrowvertex F8E6→23D0）的通用条目覆盖同名项；
- `\\pdfglyphtounicode{tfm:<font>/<glyph>}{HEX}` 条目独立成 TFM 表（字体专属覆盖，
  如 cmsy10 的 diamond 是 U+2662 而非通用表 2666）。

转换规则：
- 值去掉变体选择符 FE00–FE0F（文本层只留基字符），十六进制大写无分隔；
- `Digamma` 源文 `D875 DFCB` 解码为 U+2D7CB（CJK 扩展 B，笔误）——修正为
  U+1D7CB（MATHEMATICAL BOLD SMALL DIGAMMA）的正确代理对 `D835DFCB`。

用法：`python3 scripts/gen-glyphlist.py`（从仓库根运行，重写 glyphlist.rs）。
"""
import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
SRC_ROOT = REPO / "assets" / "tex-minimal"
PDFTEX = SRC_ROOT / "tex" / "generic" / "pdftex" / "glyphtounicode.tex"
CMEX = SRC_ROOT / "tex" / "latex" / "base" / "glyphtounicode-cmex.tex"
OUT = REPO / "crates" / "ntex-pdf" / "src" / "glyphlist.rs"

ENTRY_RE = re.compile(r"\\pdfglyphtounicode\{([^}]*)\}\{([^}]*)\}")


def parse(path):
    text = path.read_text(encoding="utf-8", errors="replace")
    out = {}
    for name, value in ENTRY_RE.findall(text):
        value = value.strip().replace(" ", "")
        if name.startswith("tfm:"):
            # tfm:<font>/<glyph> → (font, glyph) 键
            font, _, glyph = name[len("tfm:"):].partition("/")
            if not glyph:
                sys.exit(f"非法 tfm 条目：{name}")
            out[(font, glyph)] = value
        else:
            out[name] = value
    return out


def strip_variation(value):
    """去掉 UTF-16BE 码元串中 FE00–FE0F 变体选择符码元。"""
    keep = [
        value[i:i + 4]
        for i in range(0, len(value), 4)
        if not ("FE00" <= value[i:i + 4] <= "FE0F")
    ]
    return "".join(keep)


def main():
    generic = {}
    for src in (PDFTEX, CMEX):
        for name, value in parse(src).items():
            if isinstance(name, tuple):
                continue
            generic[name] = value
    tfm = {}
    for src in (PDFTEX, CMEX):
        for name, value in parse(src).items():
            if isinstance(name, tuple):
                tfm[name] = value
    # 上游笔误修正（见文件头说明）
    generic["Digamma"] = "D835DFCB"
    generic = {k: strip_variation(v) for k, v in generic.items()}
    tfm = {k: strip_variation(v) for k, v in tfm.items()}

    generic_lines = "\n".join(f"{k}={generic[k]}" for k in sorted(generic))
    tfm_lines = "\n".join(
        f"{font}/{glyph}={tfm[(font, glyph)]}" for font, glyph in sorted(tfm)
    )

    header = '''//! TeX 字形名（Type1 字体 `/Encoding /Differences` 里的名字）→ Unicode 码位。
//!
//! PDF 的 Type1 字体没有自带 Unicode 信息：内容流写的是单字节码，查看器
//! 按 `/Encoding` 的字形名查自己的表决定文本层。查看器表里没有的 TeX 专有
//! 名字（`summationdisplay`、`parenleftbig`、AMS 否定关系符族等）会被提取
//! 成乱码或空——`/ToUnicode` CMap 是唯一可靠的通道，本表就是它的数据源。
//!
//! **本文件由 `scripts/gen-glyphlist.py` 从仓库资产自动生成，勿手改。**
//!
//! 数据来源与规则：
//! - `assets/tex-minimal/tex/generic/pdftex/glyphtounicode.tex`（lcdf-typetools
//!   glyphtounicode.tex v2.95，聚合 Adobe glyphlist.txt v2.0 与 texglyphlist.txt
//!   v2.95；GPL，随 pdftex 分发）的通用条目 = 基础表；
//! - `assets/tex-minimal/tex/latex/base/glyphtounicode-cmex.tex`（LPPL 1.3c，
//!   版权见该文件头）的通用条目覆盖同名项（cmex 顶端族原表 PUA → 标准
//!   Unicode，如 `arrowvertex` F8E6→23D0）；
//! - 值为 UTF-16BE 码元串（去掉了变体选择符 FE00–FE0F；多码位直接拼接，
//!   如 `ffi=006600660069`）；`uniXXXX` / `uXXXX` 形态按约定现推，不进表；
//! - `Digamma` 上游源文 `D875 DFCB` 解码为 U+2D7CB（CJK 扩展 B 区，笔误），
//!   此处修正为 U+1D7CB（MATHEMATICAL BOLD SMALL DIGAMMA）的 `D835DFCB`；
//! - `TFM_TABLE` 收录 `\\pdfglyphtounicode{tfm:<font>/<glyph>}` 字体专属覆盖
//!   （键为 TeX 字体名（`tex_name`，小写）/字形名），查表时**先于**通用表，
//!   对齐 pdfTeX 的字体专属语义（如 cmsy10 的 diamond 是 U+2662，非通用 2666）。

use std::collections::HashMap;
use std::sync::OnceLock;

static TABLE: &str = r#"'''
    tfm_header = '''
/// 字体专属覆盖：每行 `<font>/<glyph>=HEX`（`\\pdfglyphtounicode{tfm:...}`）。
static TFM_TABLE: &str = r#"'''
    footer = ''';

static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();

fn map() -> &'static HashMap<&'static str, &'static str> {
    MAP.get_or_init(|| TABLE.lines().filter_map(|l| l.split_once('=')).collect())
}

static TFM_MAP: OnceLock<HashMap<&'static str, HashMap<&'static str, &'static str>>> =
    OnceLock::new();

fn tfm_map() -> &'static HashMap<&'static str, HashMap<&'static str, &'static str>> {
    TFM_MAP.get_or_init(|| {
        let mut m: HashMap<&'static str, HashMap<&'static str, &'static str>> = HashMap::new();
        for l in TFM_TABLE.lines() {
            if let Some((key, hex)) = l.split_once('=') {
                if let Some((font, glyph)) = key.split_once('/') {
                    m.entry(font).or_default().insert(glyph, hex);
                }
            }
        }
        m
    })
}

/// 字体专属（`tfm:<font>/<glyph>`）映射：`UTF-16BE` 十六进制串。
///
/// `font` 为 TeX 字体名（DVI `font_names` 的小写名，如 `cmsy10`）；未收录返回
/// `None`，调用方应回落到 [`utf16_hex`] 的通用表。
pub fn tfm_utf16_hex(font: &str, name: &str) -> Option<String> {
    tfm_map().get(font)?.get(name).map(|v| (*v).to_owned())
}

/// 字形名对应的 UTF-16BE 十六进制串（已大写、无分隔，可直接写进 bfchar）。
///
/// 未收录的名字返回 `None`——调用方应省略该码位的 `/ToUnicode` 条目，
/// 查看器按 `/Encoding` 字形名兜底（保持旧行为，不猜错映射）。
pub fn utf16_hex(name: &str) -> Option<String> {
    if let Some(v) = map().get(name) {
        return Some((*v).to_owned());
    }
    // 约定：`uniXXXX`（4 位）与 `uXXXX`/`uXXXXX`/`uXXXXXX`（4–6 位）
    let hex_part = name
        .strip_prefix("uni")
        .filter(|h| h.len() == 4)
        .or_else(|| {
            name.strip_prefix('u')
                .filter(|h| (4..=6).contains(&h.len()))
        })?;
    if !hex_part.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let cp = u32::from_str_radix(hex_part, 16).ok()?;
    let ch = char::from_u32(cp)?;
    let mut units = [0u16; 2];
    Some(
        ch.encode_utf16(&mut units)
            .iter()
            .map(|u| format!("{u:04X}"))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_tex_glyph_names_map_to_unicode() {
        assert_eq!(utf16_hex("bullet").as_deref(), Some("2022"));
        assert_eq!(utf16_hex("summationdisplay").as_deref(), Some("2211"));
        assert_eq!(utf16_hex("parenleftbig").as_deref(), Some("0028"));
        assert_eq!(utf16_hex("A").as_deref(), Some("0041"));
        // 连字名 `fi` 数据源给的是双字符 "fi"（文本层提取更稳，NFKC 亦等价）
        assert_eq!(utf16_hex("fi").as_deref(), Some("00660069"));
    }

    #[test]
    fn uni_prefix_names_are_derived() {
        assert_eq!(utf16_hex("uni0E3F").as_deref(), Some("0E3F"));
        assert_eq!(utf16_hex("u1F600").as_deref(), Some("D83DDE00"));
        assert_eq!(utf16_hex("uniZZZZ"), None);
        assert_eq!(utf16_hex("totally-unknown-name"), None);
    }

    #[test]
    fn cmex_overrides_replace_pua_glyph_names() {
        // glyphtounicode-cmex.tex 覆盖 glyphtounicode.tex 的旧 PUA 值
        assert_eq!(utf16_hex("arrowvertex").as_deref(), Some("23D0"));
        assert_eq!(utf16_hex("braceex").as_deref(), Some("23AA"));
        assert_eq!(utf16_hex("parenlefttp").as_deref(), Some("239B"));
        // 变体选择符剔除（summationdisplay 源文 2211 FE02）
        assert_eq!(utf16_hex("summationdisplay").as_deref(), Some("2211"));
    }

    #[test]
    fn digamma_maps_to_mathematical_digamma_not_cjk() {
        assert_eq!(utf16_hex("Digamma").as_deref(), Some("D835DFCB"));
    }

    #[test]
    fn font_specific_overrides_win_over_generic_table() {
        // cmsy10 的 diamond/heart 是几何符号（U+2662/U+2661），通用表 diamond 是花色 2666
        assert_eq!(tfm_utf16_hex("cmsy10", "diamond").as_deref(), Some("2662"));
        assert_eq!(tfm_utf16_hex("cmsy10", "heart").as_deref(), Some("2661"));
        assert_eq!(utf16_hex("diamond").as_deref(), Some("2666"));
        // cmmi10 的 phi/phi1 与通用表相反
        assert_eq!(tfm_utf16_hex("cmmi10", "phi").as_deref(), Some("03D5"));
        assert_eq!(tfm_utf16_hex("cmmi10", "phi1").as_deref(), Some("03C6"));
        assert_eq!(utf16_hex("phi").as_deref(), Some("03C6"));
        // 未收录的字体/字形返回 None（调用方回落通用表）
        assert_eq!(tfm_utf16_hex("nosuchfont", "diamond"), None);
        assert_eq!(tfm_utf16_hex("cmsy10", "nosuchglyph"), None);
    }
}
'''
    OUT.write_text(
        header + generic_lines + '"#;\n' + tfm_header + tfm_lines + '"#' + footer,
        encoding="utf-8",
    )
    print(f"wrote {OUT}: {len(generic)} generic, {len(tfm)} tfm entries")


if __name__ == "__main__":
    main()
