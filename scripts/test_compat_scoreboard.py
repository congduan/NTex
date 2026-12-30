"""兼容性记分板的正/反控制；不依赖 Rust 构建或真 TeX 安装。"""
import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import pymupdf

spec = importlib.util.spec_from_file_location("compat_scoreboard",
                                             Path(__file__).with_name("compat-scoreboard.py"))
score = importlib.util.module_from_spec(spec)
spec.loader.exec_module(score)


class ScoreboardTests(unittest.TestCase):
    def test_missing_or_unknown_only_is_not_empty_success(self):
        with self.assertRaises(ValueError):
            score.select_docs("baseline", "does-not-exist")
        with self.assertRaises(ValueError):
            score.select_docs("baseline", ",")
        with self.assertRaises(ValueError):
            score.select_docs("baseline", "en-01-article,typo")

    def test_process_failure_and_tex_error_are_separate_guards(self):
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            for script in ("raise SystemExit(1)", "print('! TeX error')"):
                r = score.run_logged([sys.executable, "-c", script], d,
                                     d / "stdout.log", 3)
                self.assertFalse(score.good(r))
            r = score.run_logged([sys.executable, "-c", "print('ok')"], d,
                                 d / "stdout.log", 3)
            self.assertTrue(score.good(r))

    def test_first_gt_pass_failure_cannot_be_hidden_by_existing_pdf(self):
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            tex = d / "case.tex"
            tex.write_text("test")
            work = d / "gt"
            work.mkdir()
            (work / "case.pdf").write_bytes(b"stale")
            (work / "case.log").write_text("stale")
            with patch.object(score, "run_logged", return_value={
                "rc": 1, "status": "fail", "errs": 0, "secs": 0.1,
            }) as run:
                result = score.run_gt(tex, work, SimpleNamespace(gt_bin="xelatex", timeout=1))
            self.assertFalse(score.good(result))
            self.assertIsNone(result["pdf"])
            self.assertFalse((work / "case.pdf").exists())
            self.assertEqual(run.call_count, 1)

    def test_reference_run_requires_fresh_pdf_on_both_passes(self):
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            tex = d / "case.tex"
            tex.write_text("test")
            work = d / "gt"
            work.mkdir()

            def fake(cmd, cwd, log, timeout):
                if "pass1" in log.name:
                    (cwd / "case.pdf").write_bytes(b"first")
                    (cwd / "case.log").write_text("ok")
                return {"rc": 0, "status": "ok", "errs": 0, "secs": 0.1}
            with patch.object(score, "run_logged", side_effect=fake):
                result = score.run_gt(tex, work, SimpleNamespace(gt_bin="xelatex", timeout=1))
            self.assertFalse(score.good(result))
            self.assertIsNone(result["pdf"])

    def test_pixel_diff_requires_every_page_size(self):
        with pymupdf.open() as a, pymupdf.open() as b:
            self.assertIsNone(score.pixel_diff(a, b))
            for d in (a, b):
                d.new_page(width=300, height=500)
            a.new_page(width=300, height=500)
            b.new_page(width=400, height=500)
            self.assertIsNone(score.pixel_diff(a, b))

    def test_zero_pixels_do_not_prove_real_link(self):
        with tempfile.TemporaryDirectory() as tmp:
            for target, expected in ((None, False), (100, True), (350, False)):
                path = Path(tmp) / f"{target}.pdf"
                with pymupdf.open() as doc:
                    doc.new_page()
                    doc.new_page()
                    doc[0].insert_text((70, 100), "NTEXGOTO")
                    doc[1].insert_text((70, 100), "NTEXDESTINATION")
                    if target is not None:
                        doc[0].insert_link({"kind": pymupdf.LINK_GOTO,
                                            "from": doc[0].search_for("NTEXGOTO")[0],
                                            "page": 1, "to": pymupdf.Point(70, target)})
                    doc.save(path)
                with pymupdf.open(path) as doc:
                    self.assertEqual(not score.semantic_errors("hyperlink-cross-page", doc),
                                     expected)
                    self.assertEqual(score.pixel_diff(doc, doc), 0)

    def test_named_goto_resolves_pdf_origin_coordinates_and_rejects_wrong_target(self):
        # 构造真实 PDF 名字树和 GoTo 注释，不用 mock 返回值。
        for y, expected in ((660, True), (300, False)):
            with tempfile.TemporaryDirectory() as tmp:
                path = Path(tmp) / "named.pdf"
                with pymupdf.open() as doc:
                    doc.new_page(width=600, height=760)
                    doc.new_page(width=600, height=760)
                    doc[0].insert_text((70, 100), "NTEXGOTO")
                    doc[1].insert_text((70, 100), "NTEXDESTINATION")
                    doc[0].insert_link({"kind": pymupdf.LINK_GOTO,
                                        "from": doc[0].search_for("NTEXGOTO")[0],
                                        "page": 1, "to": pymupdf.Point(70, 100)})
                    doc.save(path)
                with pymupdf.open(path) as doc:
                    link = doc[0].get_links()[0]
                    dest_page = doc[1].xref
                    doc.xref_set_key(doc.pdf_catalog(), "Names",
                                     f"<< /Dests << /Names [(testdest) [{dest_page} 0 R /XYZ 70 {y} 0]] >> >>")
                    doc.xref_set_key(link["xref"], "A", "<< /S /GoTo /D (testdest) >>")
                    doc.saveIncr()
                with pymupdf.open(path) as doc:
                    self.assertEqual(not score.semantic_errors("hyperlink-cross-page", doc),
                                     expected)

    def test_longtable_requires_all_rows_once_and_headers_on_actual_row_pages(self):
        with pymupdf.open() as doc:
            for page_no in range(2):
                p = doc.new_page(width=350, height=1000)
                p.insert_text((25, 25), "NTEXREPEATHEAD")
                for i in range(1, 41):
                    p.insert_text((25, 25 + i * 20), f"NTEXROW{page_no*40+i:03d}END")
            self.assertEqual(score.semantic_errors("longtable-multipage", doc), [])
            doc[1].insert_text((150, 900), "NTEXROW040END")
            self.assertTrue(any("NTEXROW040END" in err
                                for err in score.semantic_errors("longtable-multipage", doc)))

    def test_footnote_needs_distinct_pages(self):
        with pymupdf.open() as doc:
            p = doc.new_page()
            p.insert_text((60, 100), "NTEXNOTEALPHA")
            p.insert_text((60, 200), "NTEXNOTEOMEGA")
            self.assertTrue(score.semantic_errors("footnote-multipage", doc))
        with pymupdf.open() as doc:
            for page_no in range(2):
                p = doc.new_page()
                if page_no == 0:
                    p.insert_text((60, 100), "NTEXNOTEALPHA")
                for i in range(1, 7):
                    p.insert_text((60, 100 + i * 20), f"NTEXNOTEBLOCK{page_no*6+i:02d}END")
                if page_no == 1:
                    p.insert_text((60, 300), "NTEXNOTEOMEGA")
            self.assertEqual(score.semantic_errors("footnote-multipage", doc), [])
            doc[1].insert_text((60, 350), "NTEXNOTEBLOCK01END")
            self.assertTrue(score.semantic_errors("footnote-multipage", doc))


if __name__ == "__main__":
    unittest.main()
