# 兼容语料基线（替代战略 · plan.md §0.5 A4）

- 语料：`fixtures/compat/`（3 篇）
- 跑法：`~/.venvs/pixtools/bin/python scripts/compat-scoreboard.py`
- 判定：NTex 错 0 + 页数 == XeLaTeX GT + 纸张尺寸一致 + 平均像素差 ≤ 8（72dpi 灰度）

| 文档 | 判定 | NTex 错 | NTex 页 | NTex 秒 | GT 错 | GT 页 | 尺寸 | 像素差 | 备注 |
|---|---|---|---|---|---|---|---|---|---|
| `ctex-01-article` | PASS | 0 | 2 | 15.1 | 0 | 2 | (595.3, 841.9) vs (595.3, 841.9) | 3.2 |  |
| `ctex-02-report` | PASS | 0 | 4 | 14.4 | 0 | 4 | (595.3, 841.9) vs (595.3, 841.9) | 1.0 |  |
| `en-01-article` | PASS | 0 | 1 | 3.9 | 0 | 1 | (595.3, 841.9) vs (595.3, 841.9) | 5.5 |  |

**0 错率：3/3（100%）**
