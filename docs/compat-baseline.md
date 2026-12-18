# 兼容语料基线（替代战略 · plan.md §0.5 A4）

- 语料：`fixtures/compat/`（3 篇）
- 跑法：`~/.venvs/pixtools/bin/python scripts/compat-scoreboard.py`
- 判定：NTex 错 0 + 页数 == XeLaTeX GT + 纸张尺寸一致 + 平均像素差 ≤ 8（72dpi 灰度）

| 文档 | 判定 | NTex 错 | NTex 页 | NTex 秒 | GT 错 | GT 页 | 尺寸 | 像素差 | 备注 |
|---|---|---|---|---|---|---|---|---|---|
| `ctex-01-article` | FAIL | None | None | 45 | 0 | 2 | None vs (595.3, 841.9) | None | timeout>45s |
| `ctex-02-report` | FAIL | 0 | 4 | 8.8 | 0 | 4 | (612.0, 792.0) vs (595.3, 841.9) | None | 纸张尺寸不一致 ntex=(612.0, 792.0) gt=(595.3, 841.9) |
| `en-01-article` | FAIL | 0 | 1 | 4.2 | 0 | 1 | (612.0, 792.0) vs (595.3, 841.9) | None | 纸张尺寸不一致 ntex=(612.0, 792.0) gt=(595.3, 841.9) |

**0 错率：0/3（0%）**
