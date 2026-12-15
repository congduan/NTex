# M5 阶段六第二十三刀战报 —— input VFS 读指纹复用与 fuzz 形状 G

- 日期：2026-12-15；开工 HEAD：`79f7f87`。
- 仅改工作区，未 commit / push / stash / checkout / git restore；等待主控验收与独立 review。
- 所有 cargo 串行，统一 `CARGO_TARGET_DIR=/tmp/ntex-cron-target`，未跑全 workspace 测试。

## 1. 根因与修法

旧路径对 `EXTERNAL_IO_CS` 中的所有原语一律拒绝复用，注入 VFS 的 `\input` 也不例外。
本刀在 `WriteJournal` 增按路径保留最近读取结果的日志（含 `Ok(None)`），段执行前取序号，
成功后保存该段的读取结果。复用判定直接调用内层 VFS 逐路径比较字节，不污染日志；
读取错误视为不匹配。序号溢出显式返回 I/O 错误，不回绕、不 panic。

顺序与 output 两条路径共用 `external_io_verdict`，同步快路之前同样检查。
`input/include` 需要 journal、非空读指纹和逐路径判等；其余外部 I/O 仍拒绝，
理由保留“外部 I/O”。不可放行集合从原表扣除两项得到，原表和投机黑名单均未改动。
投机缓存构造点补 `vfs_reads: None`：简报所称“唯一构造点”不成立，首次编译暴露
`speculate.rs` 的第二处构造点；没有改投机执行行为。

**对抗实测补修**：只加读指纹仍不充分。文件内容不变、前段改其引用宏时，
文件内的宏不在原段词法依赖里，复用旧节点导致页树与全新编译不一致；
文件内的 `\write` 也绕过外部 I/O 闸。新增两锁先红后绿：
将所有实际读到的文件（含嵌套 input）的词法读/写依赖及 dynamic_cs 合并进段依赖，
沿用既有宏闭包、写集、装配状态与外部 I/O 判定。没有弱化比较口径或增加依赖。

## 2. 探针转正与通道证据

主控提供的 blade22 基线：独立探针默认种子 60/400 轮及两个替换种子各 200 轮通过，
这是旧禁令下的重算路径证据，本轮不重复跑基线。
独立探针转正到 `incr_fuzz.rs` 的 G 形状，并删除未跟踪的 `incr_input_probe.rs`。
保留三文件 `gpart.tex/gpart2.tex/ginline.tex`、块状/行内 input、后续 gmark 读取及六个 op。
B–F 的 ShapeSpec 新增 vfs 字段均为 None；A 原本是独立 runner，继续保持无 VFS。
G 的增量实例、每轮 fresh、每八轮 Typesetter oracle 各自播种同样的三文件。
quick 24 轮、deep 300 轮；G 的正文 op 0/1/2 断言 reused > 0，三个种子均稳定。

所有主锁均用新建 `IncrementalTypesetter::compile(expected_doc)` 对拍
pages / page_counts / fonts；G 每八轮另对拍 `Typesetter::typeset_dvi`。
复用锁的 input_idx=2、edit_idx=3，明确落在 boundary 0 重放窗口内；
不仅检查总 reused，还检查 input 段 last_rejects=None。
文件改写锁只证明重放窗口内指纹生效，不扩大 edit 契约。
TRIP 用本次重建 ntex-dvi、工作目录内 trip.tfm 和既定 SHA 基线。

## 3. 回归锁与反事实原始输出

新增六锁：

1. `input_segment_reused_when_file_unchanged`：文件不变时 input 段复用，reused=13。
2. `input_file_change_invalidates_cached_segment`：文件内容变化拒绝复用，理由含读指纹。
3. `let_aliased_input_uses_read_fingerprint`：let 别名同样拒绝漂移内容。
4. `write_then_input_rereads_after_write_edit`：改写流段后重读新内容，input_idx=5 / edit_idx=3。
5. `input_contents_macro_dependency_invalidates`：文件内读取的宏进入段依赖。
6. `input_contents_write_is_not_reused`：文件内写操作仍命中外部 I/O 闸。

反事实均亲跑：恢复 input 禁令→锁 1 红；跳过 read_matches→锁 2/3/4 页树不一致；
关闭原语值匹配→锁 3 页树不一致；缺少文件内容依赖合并→锁 5 页树不一致、锁 6 拒绝理由断言红。
所有临时变更均恢复为本刀实现，没有留下短路或死代码。以下保留完整输出，
并包括首次编译发现第二处缓存构造点的失败。

### 旧禁令：cargo test -q -p ntex-layout --lib input_ -- --nocapture

```text

running 8 tests
.
thread 'typeset::incremental_tests::input_file_change_invalidates_cached_segment' (2870351) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3858:13:
rejects=[None, None, Some("段触及外部 I/O（\\input/\\write 族，缓存节点流不重放 VFS 读写）"), Some("被编辑段（必算）"), Some("读依赖闭包触及变化槽（该段引用的宏被改动）"), None, None, None, None, None, None, None, None, None, None]
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

thread 'typeset::incremental_tests::input_segment_reused_when_file_unchanged' (2870352) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3862:13:
rejects=[None, None, Some("段触及外部 I/O（\\input/\\write 族，缓存节点流不重放 VFS 读写）"), Some("被编辑段（必算）"), Some("主列表垂直上下文漂移（段首行间胶水按旧深度烘焙）"), None, None, None, None, None, None, None, None, None, None]
 1/8
typeset::incremental_tests::input_file_change_invalidates_cached_segment --- FAILED
typeset::incremental_tests::input_segment_reused_when_file_unchanged --- FAILED

thread 'typeset::incremental_tests::let_aliased_input_uses_read_fingerprint' (2870419) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3858:13:
rejects=[Some("段触及外部 I/O（\\input/\\write 族，缓存节点流不重放 VFS 读写）"), None, Some("段触及外部 I/O（\\input/\\write 族，缓存节点流不重放 VFS 读写）"), Some("被编辑段（必算）"), Some("读依赖闭包触及变化槽（该段引用的宏被改动）"), None, None, None, None, None, None, None, None, None, None]
typeset::incremental_tests::let_aliased_input_uses_read_fingerprint --- FAILED

thread 'typeset::incremental_tests::write_then_input_rereads_after_write_edit' (2870420) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3858:13:
rejects=[None, None, Some("段触及外部 I/O（\\input/\\write 族，缓存节点流不重放 VFS 读写）"), Some("被编辑段（必算）"), Some("段触及外部 I/O（\\input/\\write 族，缓存节点流不重放 VFS 读写）"), Some("段触及外部 I/O（\\input/\\write 族，缓存节点流不重放 VFS 读写）"), None, None, None, None, None, None, None, None, None, None, None]
typeset::incremental_tests::write_then_input_rereads_after_write_edit --- FAILED
...
failures:

failures:
    typeset::incremental_tests::input_file_change_invalidates_cached_segment
    typeset::incremental_tests::input_segment_reused_when_file_unchanged
    typeset::incremental_tests::let_aliased_input_uses_read_fingerprint
    typeset::incremental_tests::write_then_input_rereads_after_write_edit

test result: FAILED. 4 passed; 4 failed; 0 ignored; 0 measured; 412 filtered out; finished in 0.23s

error: test failed, to rerun pass `-p ntex-layout --lib`
```

### 首次实现：编译发现投机缓存第二构造点

```text
error[E0063]: missing field `vfs_reads` in initializer of `SegmentCache`
   --> crates/ntex-layout/src/typeset/speculate.rs:482:34
    |
482 |             self.cache[j] = Some(SegmentCache {
    |                                  ^^^^^^^^^^^^ missing `vfs_reads`

For more information about this error, try `rustc --explain E0063`.
error: could not compile `ntex-layout` (lib test) due to 1 previous error
```

### 补投机缓存字段：四把主锁转绿

```text

running 8 tests
.input_idx=2 edit_idx=3 stats=IncrementalStats { executed: 2, reused: 13, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 1, delta_realigns: 0 } input_reject=None
input_idx=2 edit_idx=3 stats=IncrementalStats { executed: 3, reused: 12, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 2, delta_realigns: 0 } input_reject=Some("段 \\input 读指纹漂移（文件内容或读取路径改变）")
..input_idx=5 edit_idx=3 stats=IncrementalStats { executed: 4, reused: 13, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 3, delta_realigns: 0 } input_reject=Some("段 \\input 读指纹漂移（文件内容或读取路径改变）")
input_idx=2 edit_idx=3 stats=IncrementalStats { executed: 4, reused: 11, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 3, delta_realigns: 0 } input_reject=Some("段 \\input 读指纹漂移（文件内容或读取路径改变）")
.....
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 412 filtered out; finished in 0.18s
```

### 初版反事实：关闭读指纹比较

```text

running 8 tests
.input_idx=2 edit_idx=3 stats=IncrementalStats { executed: 2, reused: 13, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 1, delta_realigns: 0 } input_reject=None

thread 'typeset::incremental_tests::input_file_change_invalidates_cached_segment' (2872371) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3854:9:
页树不一致；stats=IncrementalStats { executed: 2, reused: 13, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 1, delta_realigns: 0 }; rejects=[None, None, None, Some("被编辑段（必算）"), Some("主列表垂直上下文漂移（段首行间胶水按旧深度烘焙）"), None, None, None, None, None, None, None, None, None, None]
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
. 2/8
typeset::incremental_tests::input_file_change_invalidates_cached_segment --- FAILED

thread 'typeset::incremental_tests::write_then_input_rereads_after_write_edit' (2872438) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3854:9:
页树不一致；stats=IncrementalStats { executed: 3, reused: 14, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 3, delta_realigns: 0 }; rejects=[None, None, Some("段触及外部 I/O（\\input/\\write 族，缓存节点流不重放 VFS 读写）"), Some("被编辑段（必算）"), Some("段触及外部 I/O（\\input/\\write 族，缓存节点流不重放 VFS 读写）"), None, None, None, None, None, None, None, None, None, None, None, None]

thread 'typeset::incremental_tests::let_aliased_input_uses_read_fingerprint' (2872437) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3854:9:
页树不一致；stats=IncrementalStats { executed: 3, reused: 12, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 2, delta_realigns: 0 }; rejects=[Some("段 \\input 缺少非空 VFS 读指纹，须重算"), None, None, Some("被编辑段（必算）"), Some("主列表垂直上下文漂移（段首行间胶水按旧深度烘焙）"), None, None, None, None, None, None, None, None, None, None]
typeset::incremental_tests::write_then_input_rereads_after_write_edit --- FAILED
typeset::incremental_tests::let_aliased_input_uses_read_fingerprint --- FAILED
...
failures:

failures:
    typeset::incremental_tests::input_file_change_invalidates_cached_segment
    typeset::incremental_tests::let_aliased_input_uses_read_fingerprint
    typeset::incremental_tests::write_then_input_rereads_after_write_edit

test result: FAILED. 5 passed; 3 failed; 0 ignored; 0 measured; 412 filtered out; finished in 0.19s

error: test failed, to rerun pass `-p ntex-layout --lib`
```

### 对抗探针：尚未合并文件内容依赖

```text

running 2 tests

thread 'typeset::incremental_tests::input_contents_macro_dependency_invalidates' (2872983) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3903:9:
文件内宏依赖遗漏；rejects=[Some("被编辑段（必算）"), None, None]
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
typeset::incremental_tests::input_contents_macro_dependency_invalidates --- FAILED

thread 'typeset::incremental_tests::input_contents_write_is_not_reused' (2872984) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3908:13:
rejects=[None, None, Some("被编辑段（必算）")]
typeset::incremental_tests::input_contents_write_is_not_reused --- FAILED

failures:

failures:
    typeset::incremental_tests::input_contents_macro_dependency_invalidates
    typeset::incremental_tests::input_contents_write_is_not_reused

test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 420 filtered out; finished in 0.03s

error: test failed, to rerun pass `-p ntex-layout --lib`
```

### 合并文件依赖后：全部 input 锁转绿

```text

running 10 tests
...input_idx=2 edit_idx=3 stats=IncrementalStats { executed: 3, reused: 12, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 2, delta_realigns: 0 } input_reject=Some("段 \\input 读指纹漂移（文件内容或读取路径改变）")
.input_idx=2 edit_idx=3 stats=IncrementalStats { executed: 2, reused: 13, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 1, delta_realigns: 0 } input_reject=None
.input_idx=2 edit_idx=3 stats=IncrementalStats { executed: 4, reused: 11, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 3, delta_realigns: 0 } input_reject=Some("段 \\input 读指纹漂移（文件内容或读取路径改变）")
.input_idx=5 edit_idx=3 stats=IncrementalStats { executed: 4, reused: 13, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 3, delta_realigns: 0 } input_reject=Some("段 \\input 读指纹漂移（文件内容或读取路径改变）")
....
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 412 filtered out; finished in 0.23s
```

### 反事实：恢复 input 一律拒绝

```text

running 1 test

thread 'typeset::incremental_tests::input_segment_reused_when_file_unchanged' (2874082) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3862:13:
rejects=[None, None, Some("段触及外部 I/O（\\input/\\write 族，缓存节点流不重放 VFS 读写）"), Some("被编辑段（必算）"), Some("主列表垂直上下文漂移（段首行间胶水按旧深度烘焙）"), None, None, None, None, None, None, None, None, None, None]
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
typeset::incremental_tests::input_segment_reused_when_file_unchanged --- FAILED

failures:

failures:
    typeset::incremental_tests::input_segment_reused_when_file_unchanged

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 421 filtered out; finished in 0.06s

error: test failed, to rerun pass `-p ntex-layout --lib`
```

### 反事实：关闭 deps_touch_cs 原语值匹配

```text

running 1 test

thread 'typeset::incremental_tests::let_aliased_input_uses_read_fingerprint' (2874509) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3854:9:
页树不一致；stats=IncrementalStats { executed: 3, reused: 12, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 2, delta_realigns: 0 }; rejects=[Some("段 \\input 缺少非空 VFS 读指纹，须重算"), None, None, Some("被编辑段（必算）"), Some("主列表垂直上下文漂移（段首行间胶水按旧深度烘焙）"), None, None, None, None, None, None, None, None, None, None]
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
typeset::incremental_tests::let_aliased_input_uses_read_fingerprint --- FAILED

failures:

failures:
    typeset::incremental_tests::let_aliased_input_uses_read_fingerprint

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 421 filtered out; finished in 0.06s

error: test failed, to rerun pass `-p ntex-layout --lib`
```

### 最终实现反事实：关闭 read_matches 拒绝分支

```text

running 10 tests
...
thread 'typeset::incremental_tests::input_file_change_invalidates_cached_segment' (2874955) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3854:9:
页树不一致；stats=IncrementalStats { executed: 2, reused: 13, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 1, delta_realigns: 0 }; rejects=[None, None, None, Some("被编辑段（必算）"), Some("主列表垂直上下文漂移（段首行间胶水按旧深度烘焙）"), None, None, None, None, None, None, None, None, None, None]
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
input_idx=2 edit_idx=3 stats=IncrementalStats { executed: 2, reused: 13, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 1, delta_realigns: 0 } input_reject=None
. 4/10
typeset::incremental_tests::input_file_change_invalidates_cached_segment --- FAILED

thread 'typeset::incremental_tests::write_then_input_rereads_after_write_edit' (2875022) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3854:9:
页树不一致；stats=IncrementalStats { executed: 3, reused: 14, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 3, delta_realigns: 0 }; rejects=[None, None, Some("段触及外部 I/O（\\input/\\write 族，缓存节点流不重放 VFS 读写）"), Some("被编辑段（必算）"), Some("段触及外部 I/O（\\input/\\write 族，缓存节点流不重放 VFS 读写）"), None, None, None, None, None, None, None, None, None, None, None, None]

thread 'typeset::incremental_tests::let_aliased_input_uses_read_fingerprint' (2875021) panicked at crates/ntex-layout/src/typeset/incremental_tests.rs:3854:9:
页树不一致；stats=IncrementalStats { executed: 3, reused: 12, adopted: 0, spec_rejected: 0, restarts: 0, delta_captures: 2, delta_realigns: 0 }; rejects=[Some("段 \\input 缺少非空 VFS 读指纹，须重算"), None, None, Some("被编辑段（必算）"), Some("主列表垂直上下文漂移（段首行间胶水按旧深度烘焙）"), None, None, None, None, None, None, None, None, None, None]
typeset::incremental_tests::write_then_input_rereads_after_write_edit --- FAILED
typeset::incremental_tests::let_aliased_input_uses_read_fingerprint --- FAILED
...
failures:

failures:
    typeset::incremental_tests::input_file_change_invalidates_cached_segment
    typeset::incremental_tests::let_aliased_input_uses_read_fingerprint
    typeset::incremental_tests::write_then_input_rereads_after_write_edit

test result: FAILED. 7 passed; 3 failed; 0 ignored; 0 measured; 412 filtered out; finished in 0.29s

error: test failed, to rerun pass `-p ntex-layout --lib`
```

## 4. 主控接管补全的门禁与修复（2026-12-16）

实施方 Codex 在写完成战报前额度耗尽（`ERROR: Your workspace is out of credits`，exit 1），
未跑完门禁即中断。主控接管：独立复测全部门禁、独立 review（见 §5）、修两处遗留
（clippy 类型复杂度 + 两把锁断言加固）后提交。以下为复测原始输出摘要。

### 主控修复

1. **clippy `type_complexity`（阻塞门禁）**：`incr_fuzz.rs` 新增字段
   `vfs: Option<fn() -> Vec<(&'static str, String)>>` 触发 `-D clippy::type-complexity`。
   修法 = 提取 `type VfsFixture = fn() -> Vec<(&'static str, String)>;`，字段改
   `vfs: Option<VfsFixture>`（不抑制警告、不改行为）。
2. **`input_contents_case` 锁加固（review 非阻塞 #1/#2）**：硬编码段下标
   （`k = if writes {2} else {0}`、`last_rejects()[1]`）改为按内容定位；
   `input_contents_macro_dependency_invalidates` 补断言拒绝理由含
   「读依赖闭包触及变化槽」（此前只比页树）。

### gate-lib（修复后重跑）

```text
$ CARGO_TARGET_DIR=/tmp/ntex-cron-target cargo test -q -p ntex-core -p ntex-layout --lib
running 632 tests
test result: ok. 629 passed; 0 failed; 3 ignored; 0 measured; 0 filtered out; finished in 11.96s

running 422 tests
test result: ok. 418 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out; finished in 22.20s

LIB=0
```

（layout 418 = 基线 412 + 本刀 6 锁。）

### gate-fuzz-quick（修复后重跑）

```text
$ CARGO_TARGET_DIR=/tmp/ntex-cron-target cargo test -q -p ntex-layout --test incr_fuzz
running 14 tests
ii.i.i.i.i.i..
test result: ok. 7 passed; 0 failed; 7 ignored; 0 measured; 0 filtered out; finished in 7.17s

QUICK=0
```

### gate-fuzz-deep（七形状各 300 轮，含形状 G）

```text
$ CARGO_TARGET_DIR=/tmp/ntex-cron-target cargo test -q -p ntex-layout --test incr_fuzz -- --ignored --test-threads=1
running 7 tests
.......
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 168.55s
```

### gate-fuzz-g 三种子（形状 G deep 300 轮；实施方原始输出）

```text
incr fuzz G: seed=1311768467463790320 rounds=300 deep=true ... ok (16.14s)
incr fuzz G: seed=1147797409030816545 rounds=300 deep=true ... ok (16.34s)
incr fuzz G: seed=5644233218953922097 rounds=300 deep=true ... ok (15.81s)
```

### gate-clippy / gate-fmt（修复后重跑）

```text
$ CARGO_TARGET_DIR=/tmp/ntex-cron-target cargo clippy --workspace --exclude ntex-tauri --exclude ntex-studio --all-targets -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 5.01s
CLIPPY=0

$ cargo fmt --all -- --check
FMT=0
```

### gate-trip（本刀重建的 ntex-dvi；工作目录含 trip.tex/tripos.tex/trip.tfm，均带 `--no-plain`）

```text
$ ntex-dvi --no-plain --dump trip.fmt trip.tex
已写出 trip.fmt（2247214 字节，格式快照）
已写出 trip.dvi（177 字节，1 页，5 字体）            TRIP_EXIT=0

$ ntex-dvi --no-plain --fmt trip.fmt tripos.tex
已写出 tripos.dvi（750 字节，12 页，5 字体）          TRIPOS_EXIT=0

trip.dvi:   177 bytes sha256 3c4515d40506b71dd2ffab90734d37e13eedd2fe67ed641b879fcd8a790d040c
tripos.dvi: 750 bytes sha256 574045fbe51f4ec48f8de7878d5bd559e5a301b3ce5f5a5afe347222ffe9c150
SHA_BASELINES_MATCH
```

### gate-pkg（先以本刀产物覆盖 target/debug/ntex-dvi）

```text
$ /home/ubuntu/.venvs/pixtools/bin/python scripts/pkg-regression.py
PASS 13/13（判定口径：ntex-dvi 写出 DVI 且 0 错）
负例 footmisc PASS（报错含包名+反查指引=True，未产 DVI=True）
PKG_EXIT=0
```

（脚本改写的 `docs/pkg-regression-baseline.md` 仅 HEAD/mtime 元数据变化，已 `git checkout --` 复原，不带入本刀提交。）

## 5. 独立 review 结论

- **审查通道**：Codex CLI（gpt-6-astra）额度耗尽不可用
  （`ERROR: Your workspace is out of credits`，只读试跑复现）；改用 CodeBuddy
  （hy4flash-free）只读审查 + 主控逐项走读。
- **结论：可继续**，无阻塞项。已实际核查：`SegmentDeps` 四字段合并完备、两条复用路径
  共闸无第三绕过、投机路径 `vfs_reads: None` 语义、`RefCell` 无重入、读日志不被
  verdict 污染、`Err` 视为不匹配、`None` 缺失语义、D/F 旧断言未弱化。
- **非阻塞建议处置**：#1 补 `input_contents_case` 拒绝理由断言、#2 段下标改内容定位
  → 已采纳落地并重跑绿；#3（跨轮写后读预存缺口，本刀前后行为一致、不修不加剧）、
  #4（每次复用判定重读文件，正确性所需可接受）、#6（`\include` 未注册原语，白名单无害）
  → 仅记录；#5（KNOWN-SIMPLIFICATIONS 是否补一行）→ 该边界旧注释已存在，非新增简化，不补。
- **实施方未跑完门禁**：clippy 首跑暴露 `type_complexity`（阻塞）已被主控修复；
  deep 全量七形状与 TRIP/宏包门禁均由主控补跑（输出见 §4）。deep 在类型别名与
  测试断言加固前运行；此后生产代码零改动，lib/quick/clippy/fmt 已在最终树重跑。
