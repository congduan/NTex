#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""兼容性记分板（plan.md §0.5 A4）：原生 NTex 与 XeLaTeX 对拍。

默认语料 fixtures/compat；--suite probes 运行尚待收口的跨页语义探针。
判定同时要求两侧进程成功、零错误、非空 PDF、每页纸张尺寸/页数一致、
72dpi 灰度平均像素差 <= 8、文本层归一化相似度 >= TEXT_MIN、文本召回/精确率
>= COVER_MIN，以及探针规定的非视觉断言。文本层闸防止「像素几乎相同但内容
行静默丢失」的假 PASS（2026-12-30 ctex-09 longtable 数据行丢失曾以 3.2 像素差
蒙混过关）；召回率闸补 ratio 的盲区（短文档删整张表 ratio 仍 >= 0.75）。
每次先构建指定 profile；--skip-build 仅供已显式构建的 CI 等调用。
每个引擎独立目录保存输出及日志，绝不复用旧产物。
"""
import argparse
import difflib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
REPORT = REPO / "docs" / "compat-baseline.md"
SUITES = {"baseline": REPO / "fixtures" / "compat",
          "probes": REPO / "fixtures" / "compat-probes"}
PIX_TOL = 8.0
TEXT_MIN = 0.75
COVER_MIN = 0.85
HOME = Path.home()
TLROOT = HOME / ".TinyTeX"
GT_BIN = HOME / ".local" / "bin" / "xelatex"


def count_errors(text):
    return sum(line.lstrip().startswith("!") for line in text.splitlines())


def run_logged(cmd, cwd, log, timeout, env=None):
    """所有出口都记录完整诊断；超时/起进程失败不允许被旧产物掩盖。"""
    t0 = time.perf_counter()
    try:
        r = subprocess.run([str(x) for x in cmd], cwd=cwd, env=env,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                           text=True, errors="replace", timeout=timeout)
        rc, out, status = r.returncode, r.stdout, "ok" if r.returncode == 0 else "fail"
    except subprocess.TimeoutExpired as exc:
        rc, status = None, "timeout"
        out = exc.stdout or ""
        if isinstance(out, bytes):
            out = out.decode("utf-8", "replace")
        out += f"\n[TIMEOUT {timeout}s]"
    except OSError as exc:
        rc, status, out = None, "fail", str(exc)
    log.write_text(out, encoding="utf-8")
    return dict(rc=rc, status=status, errs=count_errors(out),
                secs=time.perf_counter() - t0)


def good(result):
    return result["status"] == "ok" and result["rc"] == 0 and result["errs"] == 0


def first_error(log):
    if not log.is_file():
        return ""
    return next((line.strip() for line in log.read_text(errors="replace").splitlines()
                 if line.lstrip().startswith("!")), "")[:240]


def run_ntex(tex, work, args, ntex, ntex_pdf):
    src = work / tex.name
    shutil.copyfile(tex, src)
    dvi = work / "out.dvi"
    pdf = work / "out.pdf"
    cmd = [ntex, src, dvi, "--utf8", "--interaction=nonstopmode"]
    if not args.no_auto_pkg:
        cmd += ["--auto-pkg", "--pkg-tlpdb", args.tlpdb, "--pkg-root", args.tlroot]
    env = os.environ.copy()
    env.setdefault("NTEX_TFM_DIR", str(HOME / ".ntex-fonts"))
    env.setdefault("NTEX_OTF_DIR", str(HOME / ".ntex-fonts"))
    # 与 GT 同口径跑两趟：保留 aux/toc/label 稳定引用，但每趟必须重新产出 DVI/PDF。
    total, errors = 0.0, 0
    r = None
    for i in (1, 2):
        dvi.unlink(missing_ok=True)
        pdf.unlink(missing_ok=True)
        r = run_logged(cmd, work, work / f"ntex-pass{i}.log", args.timeout, env)
        total += r["secs"]
        errors += r["errs"]
        shutil.copyfile(work / f"ntex-pass{i}.log", work / "ntex.log")
        pass_ok = good(r) and dvi.is_file() and dvi.stat().st_size > 0
        r.update(errs=errors, secs=total, pdf=None, detail="")
        if not pass_ok:
            r["status"] = "fail" if r["status"] == "ok" else r["status"]
            r["detail"] = f"ntex-dvi 第 {i} 趟未成功生成 DVI: " + first_error(work / "ntex.log")
            return r
    pr = run_logged([ntex_pdf, dvi, pdf], work, work / "pdf.log", args.timeout, env)
    r["pdf_rc"] = pr["rc"]
    r["pdf_secs"] = pr["secs"]
    if not good(pr) or not pdf.is_file() or pdf.stat().st_size == 0:
        r["status"] = "fail"
        r["detail"] = "ntex-pdf 未成功生成 PDF: " + first_error(work / "pdf.log")
        return r
    r["pdf"] = pdf
    return r


def run_gt(tex, work, args):
    shutil.copyfile(tex, work / tex.name)
    log = work / f"{tex.stem}.log"
    pdf = work / f"{tex.stem}.pdf"
    total, errors = 0.0, 0
    for i in (1, 2):
        # 保留 aux 稳定引用，但每趟必须真的产生新日志和 PDF。
        log.unlink(missing_ok=True)
        pdf.unlink(missing_ok=True)
        r = run_logged([args.gt_bin, "-interaction=nonstopmode", "-halt-on-error",
                        "-no-shell-escape", tex.name],
                       work, work / f"gt-pass{i}.stdout.log", args.timeout)
        total += r["secs"]
        has_log = log.is_file()
        if has_log:
            errors += max(r["errs"], count_errors(log.read_text(errors="replace")))
            shutil.copyfile(log, work / f"gt-pass{i}.tex.log")
        else:
            errors += r["errs"]
        r.update(errs=errors, secs=total, pdf=None)
        if not good(r) or not has_log or not pdf.is_file() or pdf.stat().st_size == 0:
            r["status"] = "fail" if r["status"] == "ok" else r["status"]
            r["detail"] = (f"XeLaTeX 第 {i} 趟未成功生成日志/PDF: "
                           + first_error(log))
            return r
    r.update(pdf=pdf, detail="")
    return r


def sizes(doc):
    return [(round(p.rect.width, 1), round(p.rect.height, 1)) for p in doc]


def pixel_diff(da, db):
    """尺寸或页数不同直接拒绝比较，禁止裁剪或缩放掩盖错页。"""
    import pymupdf
    if da.page_count == 0 or da.page_count != db.page_count or sizes(da) != sizes(db):
        return None
    diffs = []
    for pa, pb in zip(da, db):
        ia = pa.get_pixmap(dpi=72, colorspace=pymupdf.csGRAY)
        ib = pb.get_pixmap(dpi=72, colorspace=pymupdf.csGRAY)
        if (ia.width, ia.height) != (ib.width, ib.height):
            return None
        a, b = ia.samples, ib.samples
        if not a or len(a) != len(b):
            return None
        diffs.append(sum(abs(x - y) for x, y in zip(a, b)) / len(a))
    return sum(diffs) / len(diffs)


def occurrences(doc, token):
    return [(i, r) for i, page in enumerate(doc) for r in page.search_for(token)]


def normalized_text(doc):
    """全文文本层去空白归一化（排版换行/空格差异不算内容差异）。"""
    return "".join("".join(page.get_text().split()) for page in doc)


def text_metrics(da, db):
    """文本层比对：返回 {'ratio', 'recall', 'precision'} 或 None（页数/尺寸不合）。

    与像素差互补：像素差对「缺行但版面骨架一致」不敏感，文本层序列对比能抓到
    内容静默丢失；反过来字形映射/ToUnicode 差异会让相似度低于 1，故只设下限。
    ratio 对短文档里删掉整张表不敏感（标题/正文占大头仍能过 0.75）；recall 是
    GT 文本被 NTex 文本层覆盖的比例，能抓到整块内容缺失（ctex-09 删 10 行数据
    ratio≈0.82 但 recall≈0.70）；precision 反向防 NTex 侧重复/垃圾文本。
    autojunk=False：默认启发式会把长文本高频字符踢出索引，插入一行表头即
    0.997→0.0 误杀（longtable-multipage 实证）。
    """
    if da.page_count == 0 or da.page_count != db.page_count or sizes(da) != sizes(db):
        return None
    a, b = normalized_text(da), normalized_text(db)
    if not a and not b:
        return {"ratio": 1.0, "recall": 1.0, "precision": 1.0}
    if not a or not b:
        return {"ratio": 0.0, "recall": 0.0, "precision": 0.0}
    sm = difflib.SequenceMatcher(None, a, b, autojunk=False)
    matched = sum(block.size for block in sm.get_matching_blocks())
    return {"ratio": sm.ratio(), "recall": matched / len(b),
            "precision": matched / len(a)}


def text_similarity(da, db):
    """两侧 PDF 文本层归一化相似度（difflib ratio，0..1）；页数/尺寸不合返回 None。"""
    m = text_metrics(da, db)
    return None if m is None else m["ratio"]


def semantic_errors(name, doc):
    """探针正反例：不靠页数或低像素差推断 PDF 语义。"""
    import pymupdf
    errors = []
    if name == "longtable-multipage":
        row_pages = set()
        for num in range(1, 81):
            token = f"NTEXROW{num:03d}END"
            hits = occurrences(doc, token)
            if len(hits) != 1:
                errors.append(f"{token}: 应恰好出现一次，实际 {len(hits)}")
            row_pages.update(i for i, _ in hits)
        if len(row_pages) < 2:
            errors.append("表格实际数据未跨至少两页")
        for i in sorted(row_pages):
            if len(doc[i].search_for("NTEXREPEATHEAD")) != 1:
                errors.append(f"第 {i+1} 页表头未恰好出现一次")
    elif name == "footnote-multipage":
        first = occurrences(doc, "NTEXNOTEALPHA")
        last = occurrences(doc, "NTEXNOTEOMEGA")
        if len(first) != 1 or len(last) != 1:
            errors.append("长脚注首尾锚点未各出现一次")
        elif first[0][0] >= last[0][0]:
            errors.append("长脚注首尾未按顺序跨页")
        # 段落锚点逐个核对，避免首尾幸存掩盖正文丢段。
        block_pages = []
        for i in range(1, 13):
            token = f"NTEXNOTEBLOCK{i:02d}END"
            hits = occurrences(doc, token)
            if len(hits) != 1:
                errors.append(f"{token}: 应恰好出现一次，实际 {len(hits)}")
            else:
                block_pages.append(hits[0][0])
        if block_pages != sorted(block_pages):
            errors.append("长脚注段落页顺序错误")
    elif name == "hyperlink-cross-page":
        src = occurrences(doc, "NTEXGOTO")
        dest = occurrences(doc, "NTEXDESTINATION")
        if len(src) != 1 or len(dest) != 1:
            return ["链接源/目标文本未各出现一次"]
        si, srect = src[0]
        di, drect = dest[0]
        if di <= si:
            return ["目标必须在源之后的不同页面"]
        # PyMuPDF 对显式页内 GoTo 返回顶部原点坐标；XeLaTeX 也可产生
        # 命名 GoTo（kind=LINK_NAMED）。必须查真实命名目标表，而不是接受
        # 任意 Named action（如 NextPage），且将 PDF 底部原点转为页面坐标。
        points = []
        for link in doc[si].get_links():
            if not link["from"].intersects(srect):
                continue
            if link.get("kind") == pymupdf.LINK_GOTO and link.get("page") == di:
                if link.get("to") is not None:
                    points.append(link["to"])
            elif link.get("kind") == pymupdf.LINK_NAMED and link.get("nameddest"):
                # 要求源注释确为内部 GoTo，不把其他命名操作视为链接。
                typ, action = doc.xref_get_key(link["xref"], "A/S")
                dest_type, _ = doc.xref_get_key(link["xref"], "Dest")
                if not ((typ == "name" and action == "/GoTo")
                        or (typ == "null" and dest_type in ("name", "string"))):
                    continue
                target = doc.resolve_names().get(link["nameddest"], {})
                if target.get("page") == di and target.get("to") is not None:
                    points.append(pymupdf.Point(*target["to"]) * doc[di].transformation_matrix)
        # 允许字体基线与 PDF 目的地锚点的正常偏移，但不接受跳至错误区域。
        if not any(abs(point.y - drect.y0) <= 36 and abs(point.x - drect.x0) <= 36
                   for point in points):
            errors.append("缺少命中源文字、目标页和目标坐标的真实 PDF GoTo 链接")
    return errors


def compare(name, nres, gres):
    import pymupdf
    row = {"ntex_pages": None, "gt_pages": None, "ntex_size": None,
           "gt_size": None, "pix": None, "text_sim": None,
           "text_recall": None, "text_precision": None,
           "ntex_semantic_errors": [], "gt_semantic_errors": []}
    if not (good(nres) and good(gres) and nres["pdf"] and gres["pdf"]):
        return False, row, " / ".join(x["detail"] for x in (nres, gres) if x["detail"])
    try:
        with pymupdf.open(nres["pdf"]) as dn, pymupdf.open(gres["pdf"]) as dg:
            ns, gs = sizes(dn), sizes(dg)
            pdiff = pixel_diff(dn, dg)
            tm = text_metrics(dn, dg)
            ne, ge = semantic_errors(name, dn), semantic_errors(name, dg)
            row.update(ntex_pages=dn.page_count, gt_pages=dg.page_count,
                       ntex_size=ns, gt_size=gs,
                       pix=round(pdiff, 1) if pdiff is not None else None,
                       ntex_semantic_errors=ne, gt_semantic_errors=ge)
            if tm is not None:
                row.update(text_sim=round(tm["ratio"], 3),
                           text_recall=round(tm["recall"], 3),
                           text_precision=round(tm["precision"], 3))
            ok = (pdiff is not None and pdiff <= PIX_TOL
                  and tm is not None and tm["ratio"] >= TEXT_MIN
                  and tm["recall"] >= COVER_MIN and tm["precision"] >= COVER_MIN
                  and not ne and not ge)
            detail = "; ".join(["GT: " + x for x in ge] + ["NTex: " + x for x in ne])
            if pdiff is None or tm is None:
                detail = "页数/尺寸/光栅不一致或空 PDF; " + detail
            else:
                if pdiff > PIX_TOL:
                    detail = f"平均像素差超阈值 {pdiff:.3f}; " + detail
                if tm["ratio"] < TEXT_MIN:
                    detail = f"文本层相似度 {tm['ratio']:.3f} < {TEXT_MIN:g}（内容缺失）; " + detail
                if tm["recall"] < COVER_MIN:
                    detail = (f"文本召回率 {tm['recall']:.3f} < {COVER_MIN:g}"
                              f"（GT 内容在 NTex 文本层缺失）; ") + detail
                if tm["precision"] < COVER_MIN:
                    detail = (f"文本精确率 {tm['precision']:.3f} < {COVER_MIN:g}"
                              f"（NTex 文本层多余/重复）; ") + detail
            return ok, row, detail
    except Exception as exc:
        return False, row, f"PDF 读取或语义检查失败: {exc}"


def select_docs(suite, only):
    all_docs = sorted(SUITES[suite].glob("*.tex"))
    if not all_docs:
        raise ValueError(f"空语料目录: {SUITES[suite]}")
    if not only:
        return all_docs
    want = {x.strip() for x in only.split(",") if x.strip()}
    missing = want - {p.stem for p in all_docs}
    if not want or missing:
        raise ValueError(f"无匹配样张: {sorted(missing)}")
    return [p for p in all_docs if p.stem in want]


def write_report(rows):
    passed, total = sum(r["verdict"] == "PASS" for r in rows), len(rows)
    def display_size(s):
        if not s:
            return None
        return s[0] if all(x == s[0] for x in s) else s
    lines = [
        "# 兼容语料基线（替代战略 · plan.md §0.5 A4）", "",
        f"- 语料：`fixtures/compat/`（{total} 篇）",
        "- 跑法：`python scripts/compat-scoreboard.py`",
        f"- 判定：双方退出成功且 0 错 + 非空 PDF + 页数/每页纸张尺寸一致 + 平均像素差 ≤ {PIX_TOL:g}（72dpi 灰度）"
        f" + 文本层归一化相似度 ≥ {TEXT_MIN:g} + 文本召回/精确率 ≥ {COVER_MIN:g}", "",
        "| 文档 | 判定 | NTex 错 | NTex 页 | NTex 秒 | GT 错 | GT 页 | 尺寸 | 像素差 | 文本相似度 | 召回 | 精确 | 备注 |",
        "|---|---|---|---|---|---|---|---|---|---|---|---|---|",
    ]
    for r in rows:
        detail = r["detail"].replace("|", "\\|").replace("\n", " ")[:240]
        lines.append(f"| `{r['doc']}` | {r['verdict']} | {r['ntex_errs']} | {r['ntex_pages']} | "
                     f"{r['ntex_secs']} | {r['gt_errs']} | {r['gt_pages']} | "
                     f"{display_size(r['ntex_size'])} vs {display_size(r['gt_size'])} | "
                     f"{r['pix']} | {r.get('text_sim')} | {r.get('text_recall')} | "
                     f"{r.get('text_precision')} | {detail} |")
    lines += ["", f"**0 错率：{passed}/{total}（{100.0*passed/total:.0f}%）**"]
    REPORT.write_text("\n".join(lines) + "\n", encoding="utf-8")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--suite", choices=SUITES, default="baseline")
    ap.add_argument("--only", default="")
    ap.add_argument("--timeout", type=int, default=180)
    ap.add_argument("--pix", action="store_true", help="兼容旧参数：始终计算像素差")
    ap.add_argument("--no-report", action="store_true")
    ap.add_argument("--json", type=Path)
    ap.add_argument("--work", type=Path, help="新建独立工作目录，不删除已有文件")
    ap.add_argument("--profile", choices=("debug", "release"), default="debug")
    ap.add_argument("--skip-build", action="store_true")
    ap.add_argument("--gt-bin", default=str(GT_BIN) if GT_BIN.is_file() else "xelatex")
    ap.add_argument("--tlroot", type=Path, default=TLROOT)
    ap.add_argument("--tlpdb", type=Path)
    ap.add_argument("--no-auto-pkg", action="store_true",
                    help="使用发行资产与本机 TeX 搜索链，不依赖 TinyTeX tlpdb")
    args = ap.parse_args()
    try:
        docs = select_docs(args.suite, args.only)
    except ValueError as exc:
        ap.error(str(exc))
    if args.timeout <= 0:
        ap.error("--timeout 必须为正数")
    args.tlroot = args.tlroot.resolve()
    args.tlpdb = (args.tlpdb or args.tlroot / "tlpkg" / "texlive.tlpdb").resolve()
    if not args.no_auto_pkg and not args.tlpdb.is_file():
        ap.error("找不到 tlpdb；显式指定 --tlpdb 或使用 --no-auto-pkg")
    resolved_gt = shutil.which(args.gt_bin)
    if not resolved_gt:
        ap.error(f"找不到 XeLaTeX: {args.gt_bin}")
    args.gt_bin = os.path.abspath(resolved_gt)
    if not args.skip_build:
        cmd = ["cargo", "build", "-p", "ntex-dvi", "-p", "ntex-pdf"]
        if args.profile == "release":
            cmd.append("--release")
        subprocess.run(cmd, cwd=REPO, check=True)
    target = Path(os.environ.get("CARGO_TARGET_DIR", REPO / "target"))
    if not target.is_absolute():
        target = REPO / target
    ntex, ntex_pdf = (target / args.profile / name for name in ("ntex-dvi", "ntex-pdf"))
    if not all(p.is_file() for p in (ntex, ntex_pdf)):
        ap.error("缺少指定 profile 的 ntex-dvi/ntex-pdf")
    target.mkdir(parents=True, exist_ok=True)
    if args.work:
        work = args.work.resolve()
        try:
            work.mkdir(parents=True, exist_ok=False)
        except FileExistsError:
            ap.error(f"工作目录已存在（不会删除）：{work}")
    else:
        work = Path(tempfile.mkdtemp(prefix="compat-work-", dir=target))
    print(f"工作目录（保留日志与 PDF）：{work}", flush=True)
    rows = []
    for tex in docs:
        nd, gd = work / tex.stem / "ntex", work / tex.stem / "gt"
        for d in (nd, gd):
            d.mkdir(parents=True)
        nres = run_ntex(tex, nd, args, ntex, ntex_pdf)
        gres = run_gt(tex, gd, args)
        ok, measured, detail = compare(tex.stem, nres, gres)
        row = dict(doc=tex.stem, verdict="PASS" if ok else "FAIL",
                   ntex_status=nres["status"], ntex_rc=nres["rc"],
                   ntex_pdf_rc=nres.get("pdf_rc"), ntex_errs=nres["errs"],
                   ntex_secs=round(nres["secs"], 1), ntex_pdf_secs=nres.get("pdf_secs"),
                   gt_status=gres["status"], gt_rc=gres["rc"], gt_errs=gres["errs"],
                   gt_secs=round(gres["secs"], 1), detail=detail, **measured)
        rows.append(row)
        print(f"{row['verdict']} {tex.stem} ntex: rc={row['ntex_rc']} errs={row['ntex_errs']} "
              f"pages={row['ntex_pages']} | gt: rc={row['gt_rc']} errs={row['gt_errs']} "
              f"pages={row['gt_pages']} | pix={row['pix']} text={row.get('text_sim')} "
              f"recall={row.get('text_recall')} prec={row.get('text_precision')} {detail}",
              flush=True)
    passed = sum(r["verdict"] == "PASS" for r in rows)
    print(f"\n通过：{passed}/{len(rows)}")
    if args.json:
        args.json.write_text(json.dumps(rows, ensure_ascii=False, indent=2), encoding="utf-8")
    # 定向重跑和未收口探针不覆盖历史完整基线。
    if args.suite == "baseline" and not args.only and not args.no_report:
        write_report(rows)
    return 0 if passed == len(rows) else 1


if __name__ == "__main__":
    sys.exit(main())
