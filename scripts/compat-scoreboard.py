#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""兼容性记分板：fixtures/compat 语料 → ntex-dvi 0 错率 + 对拍 XeLaTeX（页数 / 像素差）。

替代战略（plan.md §0.5）的唯一进度尺：
  - NTex：`ntex-dvi <doc> out.dvi --auto-pkg --utf8 --interaction=nonstopmode`
    → `ntex-pdf out.dvi out.pdf` → pymupdf 读页数/像素
  - GT  ：`xelatex -interaction=nonstopmode` 两趟 → pymupdf 读页数/像素
  - 判定：PASS = NTex 错 0 且页数与 GT 相同且平均像素差 <= PIX_TOL；
          FAIL = 超时 / 有错 / 无产物 / 页数不等 / 像素差超阈

用法：
  ~/.venvs/pixtools/bin/python scripts/compat-scoreboard.py [--only a,b]
       [--timeout 120] [--pix] [--no-report] [--json PATH]

退出码：全部 PASS 为 0，否则 1（可直接进 CI）。
幂等：work 目录每次清空重建；本地 TL 树取料，无网络依赖。
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
CORPUS = REPO / "fixtures" / "compat"
REPORT = REPO / "docs" / "compat-baseline.md"
WORK = REPO / "target" / "compat-work"
NTEX = REPO / "target" / "debug" / "ntex-dvi"
NTEX_PDF = REPO / "target" / "debug" / "ntex-pdf"

HOME = Path(os.path.expanduser("~"))
TLROOT = HOME / ".TinyTeX"
TLPDB = TLROOT / "tlpkg" / "texlive.tlpdb"
GT_BIN = HOME / ".local" / "bin" / "xelatex"
PIX_TOL = 8.0  # 平均绝对像素差阈值（0..255 灰度）


def ensure_bins():
    # ntex-pdf 可能未构建：只构建它（ntex-dvi 同理）。
    for crate, binary in (("ntex-dvi", NTEX), ("ntex-pdf", NTEX_PDF)):
        if not binary.exists():
            subprocess.run(
                ["cargo", "build", "-p", crate],
                cwd=REPO, check=True, capture_output=True, text=True,
            )


def count_errors(text: str) -> int:
    return sum(1 for line in text.splitlines() if line.lstrip().startswith("!"))


def run_ntex(tex: Path, work: Path, timeout: int):
    out_dvi = work / f"{tex.stem}.out.dvi"
    out_pdf = work / f"{tex.stem}.ntex.pdf"
    env = dict(
        os.environ,
        HOME=str(HOME),
        NTEX_TFM_DIR=str(HOME / ".ntex-fonts"),
        NTEX_OTF_DIR=str(HOME / ".ntex-fonts"),
    )
    cmd = [
        str(NTEX), str(tex), str(out_dvi),
        "--auto-pkg", "--pkg-tlpdb", str(TLPDB), "--pkg-root", str(TLROOT),
        "--utf8", "--interaction=nonstopmode",
    ]
    t0 = time.time()
    try:
        r = subprocess.run(cmd, cwd=work, env=env, capture_output=True,
                           text=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return {"status": "timeout", "errs": None, "pages": None,
                "secs": timeout, "detail": f"timeout>{timeout}s"}
    secs = time.time() - t0
    out = (r.stdout or "") + (r.stderr or "")
    errs = count_errors(out)
    if not out_dvi.exists():
        first = next((l for l in out.splitlines() if l.strip()), "no dvi")
        return {"status": "fail", "errs": errs, "pages": None, "secs": secs,
                "detail": first[:120]}
    if not out_pdf.exists():
        pr = subprocess.run([str(NTEX_PDF), str(out_dvi), str(out_pdf)],
                            cwd=work, capture_output=True, text=True, timeout=120)
        if not out_pdf.exists():
            return {"status": "fail", "errs": errs, "pages": None, "secs": secs,
                    "detail": "ntex-pdf 失败: " + (pr.stderr or pr.stdout or "")[-80:]}
    return {"status": "ok", "errs": errs, "pages": out_pdf, "secs": secs, "detail": ""}


def run_gt(tex: Path, work: Path, timeout: int):
    t0 = time.time()
    try:
        for _ in range(2):  # 两趟取稳（aux / 引用）
            subprocess.run([str(GT_BIN), "-interaction=nonstopmode", tex.name],
                           cwd=work, capture_output=True, text=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return {"status": "timeout", "errs": None, "pages": None, "secs": timeout}
    secs = time.time() - t0
    log = work / f"{tex.stem}.log"
    errs = count_errors(log.read_text(errors="replace")) if log.exists() else None
    pdf = work / f"{tex.stem}.pdf"
    return {"status": "ok" if pdf.exists() else "fail", "errs": errs,
            "pages": pdf if pdf.exists() else None, "secs": secs}


def pixel_diff(pdf_a: Path, pdf_b: Path):
    """逐页灰度渲染后求平均绝对差（页数不等直接返回 None）。"""
    import pymupdf
    da, db = pymupdf.open(str(pdf_a)), pymupdf.open(str(pdf_b))
    if da.page_count != db.page_count:
        return None
    if da.page_count == 0:
        return 0.0
    total, n = 0.0, 0
    for pa, pb in zip(da, db):
        ia = pa.get_pixmap(dpi=72, colorspace=pymupdf.csGRAY)
        ib = pb.get_pixmap(dpi=72, colorspace=pymupdf.csGRAY)
        if (ia.width, ia.height) != (ib.width, ib.height):
            # 尺寸不同：按各自缩放到共同尺寸再比
            ia = pa.get_pixmap(matrix=pymupdf.Matrix(1, 1), colorspace=pymupdf.csGRAY)
            ib = pb.get_pixmap(matrix=pymupdf.Matrix(1, 1), colorspace=pymupdf.csGRAY)
            if (ia.width, ia.height) != (ib.width, ib.height):
                return None
        sa, sb = ia.samples, ib.samples
        if len(sa) != len(sb):
            return None
        total += sum(abs(x - y) for x, y in zip(sa, sb)) / len(sa)
        n += 1
    return total / n


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--only", default="")
    ap.add_argument("--timeout", type=int, default=120)
    ap.add_argument("--pix", action="store_true", help="计算像素差（默认算）")
    ap.add_argument("--no-report", action="store_true")
    ap.add_argument("--json", default="")
    args = ap.parse_args()

    ensure_bins()
    docs = sorted(CORPUS.glob("*.tex"))
    if args.only:
        want = {s.strip() for s in args.only.split(",") if s.strip()}
        docs = [d for d in docs if d.stem in want]

    if WORK.exists():
        shutil.rmtree(WORK)
    WORK.mkdir(parents=True)

    rows = []
    for tex in docs:
        # 每个文档独立子目录（避免 aux/log 互相污染）
        d = WORK / tex.stem
        d.mkdir()
        shutil.copy(tex, d / tex.name)
        nres = run_ntex(tex, d, args.timeout)
        gres = run_gt(tex, d, 180)
        # 拷贝 GT 源到 GT 的运行目录（同目录即可：ntex 输出是独立文件名）
        npages = gpages = None
        pdiff = None
        nsize = gsize = None
        if nres["pages"]:
            import pymupdf
            dn = pymupdf.open(str(nres["pages"]))
            npages = dn.page_count
            if npages:
                nsize = (round(dn[0].rect.width, 1), round(dn[0].rect.height, 1))
        if gres["pages"]:
            import pymupdf
            dg = pymupdf.open(str(gres["pages"]))
            gpages = dg.page_count
            if gpages:
                gsize = (round(dg[0].rect.width, 1), round(dg[0].rect.height, 1))
        size_ok = (nsize is not None and nsize == gsize)
        if nres["pages"] and gres["pages"] and size_ok:
            try:
                pdiff = pixel_diff(nres["pages"], gres["pages"])
            except Exception as e:  # noqa: BLE001
                pdiff = None
                nres["detail"] = (nres["detail"] + f" pix:{e}")[:120]
        elif nres["pages"] and gres["pages"] and nsize != gsize:
            nres["detail"] = f"纸张尺寸不一致 ntex={nsize} gt={gsize}"[:120]

        ok = (
            nres["status"] == "ok"
            and nres["errs"] == 0
            and npages is not None and npages == gpages
            and size_ok
            and (pdiff is not None and pdiff <= PIX_TOL)
        )
        rows.append({
            "doc": tex.stem, "verdict": "PASS" if ok else "FAIL",
            "ntex_status": nres["status"], "ntex_errs": nres["errs"],
            "ntex_pages": npages, "ntex_secs": round(nres["secs"], 1),
            "gt_errs": gres["errs"], "gt_pages": gpages,
            "pix": None if pdiff is None else round(pdiff, 1),
            "ntex_size": nsize, "gt_size": gsize,
            "detail": nres["detail"],
        })
        r = rows[-1]
        print(f"{r['verdict']:4s} {r['doc']:20s} ntex: errs={r['ntex_errs']} pages={r['ntex_pages']} "
              f"{r['ntex_secs']}s | gt: errs={r['gt_errs']} pages={r['gt_pages']} | pix={r['pix']} {r['detail']}")

    passed = sum(1 for r in rows if r["verdict"] == "PASS")
    total = len(rows)
    print(f"\n0 错率(含页数/像素判定)：{passed}/{total} = {100.0 * passed / total:.0f}%" if total else "no docs")

    if args.json:
        Path(args.json).write_text(json.dumps(rows, ensure_ascii=False, indent=2))

    if not args.no_report:
        lines = [
            "# 兼容语料基线（替代战略 · plan.md §0.5 A4）",
            "",
            f"- 语料：`fixtures/compat/`（{total} 篇）",
            "- 跑法：`~/.venvs/pixtools/bin/python scripts/compat-scoreboard.py`",
            "- 判定：NTex 错 0 + 页数 == XeLaTeX GT + 纸张尺寸一致 + 平均像素差 ≤ %.0f（72dpi 灰度）" % PIX_TOL,
            "",
            "| 文档 | 判定 | NTex 错 | NTex 页 | NTex 秒 | GT 错 | GT 页 | 尺寸 | 像素差 | 备注 |",
            "|---|---|---|---|---|---|---|---|---|---|",
        ]
        for r in rows:
            lines.append(
                f"| `{r['doc']}` | {r['verdict']} | {r['ntex_errs']} | {r['ntex_pages']} | "
                f"{r['ntex_secs']} | {r['gt_errs']} | {r['gt_pages']} | "
                f"{r['ntex_size']} vs {r['gt_size']} | {r['pix']} | {r['detail']} |"
            )
        lines.append("")
        lines.append(f"**0 错率：{passed}/{total}（{100.0 * passed / total:.0f}%）**" if total else "")
        REPORT.write_text("\n".join(lines) + "\n")
        print("报告已写:", REPORT.relative_to(REPO))

    return 0 if total and passed == total else 1


if __name__ == "__main__":
    sys.exit(main())
