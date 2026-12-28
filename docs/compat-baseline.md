# 兼容语料基线（替代战略 · plan.md §0.5 A4）

- 语料：`fixtures/compat/`（10 篇）
- 跑法：`~/.venvs/pixtools/bin/python scripts/compat-scoreboard.py`
- 判定：NTex 错 0 + 页数 == XeLaTeX GT + 纸张尺寸一致 + 平均像素差 ≤ 8（72dpi 灰度）

| 文档 | 判定 | NTex 错 | NTex 页 | NTex 秒 | GT 错 | GT 页 | 尺寸 | 像素差 | 备注 |
|---|---|---|---|---|---|---|---|---|---|
| `ctex-01-article` | PASS | 0 | 2 | 27.2 | 0 | 2 | (595.3, 841.9) vs (595.3, 841.9) | 3.2 |  |
| `ctex-02-report` | PASS | 0 | 4 | 31.0 | 0 | 4 | (595.3, 841.9) vs (595.3, 841.9) | 1.0 |  |
| `ctex-03-fonts` | PASS | 0 | 1 | 22.9 | 0 | 1 | (595.3, 841.9) vs (595.3, 841.9) | 4.6 |  |
| `ctex-04-math` | PASS | 0 | 1 | 21.5 | 0 | 1 | (595.3, 841.9) vs (595.3, 841.9) | 3.3 |  |
| `ctex-05-structure` | PASS | 0 | 2 | 20.2 | 0 | 2 | (595.3, 841.9) vs (595.3, 841.9) | 2.2 |  |
| `ctex-06-xecjk` | FAIL | 5 | 2 | 2.6 | 0 | 1 | (595.3, 841.9) vs (595.3, 841.9) | None |  |
| `ctex-07-footnote` | PASS | 0 | 1 | 22.1 | 0 | 1 | (595.3, 841.9) vs (595.3, 841.9) | 3.5 |  |
| `en-01-article` | PASS | 0 | 1 | 5.2 | 0 | 1 | (595.3, 841.9) vs (595.3, 841.9) | 5.5 |  |
| `en-02-hyperref` | PASS | 0 | 1 | 13.4 | 0 | 1 | (595.3, 841.9) vs (595.3, 841.9) | 3.5 |  |
| `en-03-fontspec` | FAIL | 3 | None | 1.1 | 0 | 1 | None vs (595.3, 841.9) | None | [auto] 检测到 LaTeX 特征，载入 /home/ubuntu/NTex/crates/ntex-dvi/../../assets/fmt/latex.fmt |

**0 错率：8/10（80%）**
