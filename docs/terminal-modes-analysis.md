# AtomCode 终端启动模式分析

> 版本: v4.25.7 | 日期: 2026-06-30 | 作者: Jesse

## 一、概述

AtomCode 目前有两种终端渲染模式，通过环境变量和 TTY 探测自动选择，**没有 CLI 参数**可以手动切换。

| 模式 | 触发条件 | 体验 |
|------|----------|------|
| **RetainedRenderer**（默认） | stdout 是 TTY | 全屏 TUI，raw mode，固定底部栏 |
| **PlainRenderer** | 管道/重定向/CI，或 `ATOMCODE_PLAIN=1` | 流式文本输出，cooked mode |

PlainRenderer 本应是"类 Claude Code 行内模式"的候选，但当前存在多个问题，导致交互体验远不如 Claude Code。

---

## 二、两种渲染模式详解

### 2.1 RetainedRenderer — 全屏 TUI 模式

**文件:** `crates/atomcode-tuix/src/render/retained.rs`

- 运行在主屏幕（**不使用** alternate screen `\x1b[?1049h`）
- 启动时清空可视区域，用 DECSTBM 分出一个固定底部栏
- Raw mode，逐键读取输入
- 支持 spinner 动画、slash 菜单调色板、模态弹窗
- 视觉上占据整个终端

### 2.2 PlainRenderer — 流式文本模式

**文件:** `crates/atomcode-tuix/src/render/plain.rs`

- 纯流式文本输出，`writeln!` 直接打印到 stdout
- 不接管终端，不 raw mode，不用光标定位
- 输入是行缓冲（cooked mode，`stdin.lock().lines()`）
- 支持有限的 SGR 颜色和 spinner（`\r` 覆盖当前行）
- **设计定位是管道/CI/dump 终端，不是交互模式**

---

## 三、渲染器选择逻辑

**文件:** `crates/atomcode-tuix/src/lib.rs`，line 183-319

```
判断矩阵（代码注释中的 Phase 6 routing matrix）:

  ATOMCODE_PLAIN=1   → PlainRenderer（用户显式 opt-in）
  ATOMCODE_RETAIN=1  → RetainedRenderer（覆盖非 TTY 探测）
  tty                → RetainedRenderer（append-only，主屏幕）
  non-tty            → PlainRenderer
```

### 3.1 环境变量

| 变量 | 作用 | 代码位置 |
|------|------|----------|
| `ATOMCODE_PLAIN=1` | **强制 PlainRenderer**，即使 stdout 是 TTY | `lib.rs:202-204` |
| `ATOMCODE_RETAIN=1` | 强制 RetainedRenderer，当 `is_terminal()` 误报 false 时 | `lib.rs:206-208` |
| `ATOMCODE_ASCII=1` | 强制 ASCII-only 渲染，禁用 Unicode 字符 | `terminal.rs:68` |
| `ATOMCODE_UNICODE=1` | 强制 Unicode 渲染（Windows legacy console 用） | `terminal.rs:69` |

注意：**`ATOMCODE_PLAIN` 优先级高于 `ATOMCODE_RETAIN`**。两者同时设置时 Plain 胜出。

### 3.2 force_plain 路径的 caps 变更

`lib.rs:245-248`：

```rust
if force_plain {
    caps.raw_mode = false;         // 关闭 raw mode
    caps.bracketed_paste = false;  // 关闭括号粘贴
    caps.tty = false;              // 标记为非 TTY
    // ⚠️ 注意: caps.colors 和 caps.spinner 没有被清除！
}
```

---

## 四、问题分析

### 问题 1：终端 OSC 11 探测响应泄漏（🔴 严重）

**现象：**

```
ATOMCODE_PLAIN=1 atomcode
^[]11;rgb:0000/0000/0000^G^[[?61;1;21;22;28cAtomCode  deepseek-v4-flash  ~
```

`^[]11;rgb:0000/0000/0000^G` 是 OSC 11 响应（终端背景色），`^[[?61;1;21;22;28c` 是 DA1 响应（终端类型标识）。

**根因链路：**

```
lib.rs:183  caps = TerminalCaps::probe()
lib.rs:202  force_plain = true
lib.rs:245  caps.raw_mode = false   // ← raw mode 关闭
lib.rs:246  caps.bracketed_paste = false
lib.rs:247  caps.tty = false
            // ⚠️ caps.colors 保持为 true（probe 阶段探测到的值）

lib.rs:280  if caps.colors {        // ← colors 仍是 true，进入此分支
lib.rs:281      crate::terminal_bg::detect_light(...)  // ← 发送 OSC 11 + DA1 查询
```

`detect_light()` 在 `terminal_bg.rs:9-11` 的注释明确写了前提条件：

```rust
/// Must be called with raw mode active — otherwise the response is
/// line-buffered by the kernel and never reaches us within the timeout.
```

**实际情况：** `force_plain` 已经把 raw mode 关了，但 `caps.colors` 没被清除，`detect_light()` 依然被调用。它向 stdout 发送 `ESC ]11;?BEL` + `ESC [c`，然后尝试通过 `libc::poll` + `libc::read` 从 stdin 读取响应。由于 raw mode 已关闭：

1. 内核行缓冲（line discipline）拦截了终端响应
2. `poll()` 超时（400ms first-byte / 800ms hard deadline），函数返回 `None`
3. 残留在内核缓冲区中的响应字节在后续某个时刻被 flush 出来
4. 显示为 `^[]11;rgb:...^G^[[?...c` 乱码

**影响文件：**
- `crates/atomcode-tuix/src/lib.rs:245-248` — force_plain 路径未清除 `caps.colors`
- `crates/atomcode-tuix/src/lib.rs:280` — 未对 force_plain 做 skip
- `crates/atomcode-tuix/src/terminal_bg.rs:9-11` — 注释声明的前置条件未被调用方遵守

---

### 问题 2：自更新抢占 stderr（🔴 严重）

**现象：**

```
✨ New version available: v4.25.7
   Downloading 100% (27.4 / 27.4 MB)      
✓ Verifying sha256
✓ Upgrading to v4.25.7...
```

**根因：**

自更新发生在 **TUI 启动之前**，用 `eprintln!` 直接打印进度到 stderr。

`main.rs:835-875` 的启动流程：

```
main()
  ├── apply_pending_upgrade()        // line 838 — 应用预暂存的更新
  │   ├── eprintln!("✓ Upgrading...")   // line 840
  │   └── re_exec_self()               // line 844 — re-exec 到新版本
  │
  ├── sync_stage_and_apply_if_newer()  // line 869 — 同步检查+下载+应用
  │   ├── eprintln!("✨ New version...")  // line 276
  │   ├── eprint!("Downloading...")       // line 285-291
  │   ├── eprintln!("✓ Verifying...")     // line 296
  │   └── eprintln!("✓ Upgrading...")     // line 319
  │
  └── run()                           // line 894 — TUI 才在这里启动
      └── atomcode_tuix::run()        // line 169 in lib.rs
```

**影响：** 自更新的所有进度信息直接写到 stderr，和后面 PlainRenderer 的 stdout 输出混在一起。在 RetainedRenderer 模式下这不明显（因为 raw mode + 清屏会在 TUI 启动后立即覆盖），但在 PlainRenderer 模式下，stderr 和 stdout 指向同一个终端，用户看到混乱的交错输出。

**涉及文件：**
- `crates/atomcode-cli/src/main.rs:260-347` — `sync_stage_and_apply_if_newer()`
- `crates/atomcode-cli/src/main.rs:835-875` — 启动自更新引导代码
- `crates/atomcode-cli/src/main.rs:197-230` — `should_try_sync_upgrade()` 判断逻辑

---

### 问题 3：输入系统无 readline 能力（🟡 中等）

**现象：**

在 `ATOMCODE_PLAIN=1` 模式下，用户输入时：
- ❌ 不能使用方向键移动光标
- ❌ 不能使用上下键浏览历史
- ❌ 不能 Tab 补全
- ❌ 退格键的行为取决于终端设置，不保证正确

**根因：**

**文件:** `crates/atomcode-tuix/src/lib.rs:350-373`

PlainRenderer 的输入线程是简单的行缓冲读取：

```rust
pipe_reader = Some(std::thread::spawn(move || {
    use std::io::BufRead;
    let stdin = std::io::stdin();
    let lock = stdin.lock();
    for line in lock.lines().map_while(Result::ok) {
        // 把整行包装成 Paste 事件，然后发送 Enter
        if input_tx.send(input::InputEvent::Paste(line)).is_err() {
            return;
        }
        let enter = crossterm::event::KeyEvent {
            code: crossterm::event::KeyCode::Enter,
            modifiers: crossterm::event::KeyModifiers::NONE,
            kind: crossterm::event::KeyEventKind::Press,
            state: crossterm::event::KeyEventState::NONE,
        };
        if input_tx.send(input::InputEvent::Key(enter)).is_err() {
            return;
        }
    }
    let _ = input_tx.send(input::InputEvent::Eof);
}));
```

这意味着：
- 整行读取，cooked mode 下 kernel 提供基本的退格支持
- 但没有任何行编辑库（如 rustyline）的增强功能
- 输入在按 Enter 之前对这个进程不可见

---

### 问题 4：PlainRenderer 设计定位不是交互模式（🟡 中等）

**根因说明：**

`lib.rs:199-201` 官方注释：

```rust
// The trade-off when force_plain is on: no pinned input box, no
// live spinner, no slash-menu palette — but text + commands +
// agent flow all work, which is the floor.
```

PlainRenderer 是被设计为 **最低保障方案**（"the floor"），服务于：
- 管道输入（`echo "fix this" | atomcode`）
- CI/CD 日志
- dump 终端（`TERM=dumb`）
- `ATOMCODE_PLAIN=1` 用户显式降级

它从未被设计为 "Claude Code 风格的行内交互模式"。对比 Claude Code：

| 特性 | Claude Code | AtomCode PlainRenderer |
|------|-------------|------------------------|
| 行编辑（光标/历史） | ✅ readline | ❌ cooked mode line buffer |
| 流式输出 | ✅ 逐 token 流式 | ✅ 逐 UiLine 流式 |
| SGR 颜色 | ✅ | ✅ 部分支持 |
| Spinner | ✅ 覆盖当前行 | ✅ `\r` 覆盖（有限支持） |
| Slash 命令 | ✅ | ❌ 无菜单调色板 |
| 实时工具调用展示 | ✅ | ⚠️ 静态行（无动画） |
| 权限提示 | ✅ | ⚠️ 简化文本形式 |
| 多行输入 | ✅ `\` 续行 | ✅ `\` 续行 |
| MCP 连接状态 | ✅ | ✅ 流式输出 |
| 终端接管 | ❌ 不接管 | ❌ 不接管 |

---

## 五、复现步骤

### 环境要求

- Linux/macOS 终端
- AtomCode v4.25.x
- 终端支持 OSC 11（大多数现代终端都支持：Kitty、WezTerm、Alacritty、Windows Terminal、iTerm2 等）

### 复现问题 1（OSC 11 泄漏）

```bash
# 1. 确保 stdout 是 TTY
tty

# 2. 用 ATOMCODE_PLAIN=1 启动
ATOMCODE_PLAIN=1 atomcode

# 3. 观察输出
# 预期：看到类似 ^[]11;rgb:xxxx/xxxx/xxxx^G^[[?...c 的乱码
# 乱码出现在 "AtomCode" welcome 行之前或穿插其中
```

### 复现问题 2（自更新抢占）

```bash
# 1. 安装一个旧版本（假设 v4.25.5）
# 2. 确保网络可用
# 3. 启动
ATOMCODE_PLAIN=1 atomcode

# 预期：启动时看到自更新进度信息：
#   ✨ New version available: v4.25.7
#      Downloading 100% (27.4 / 27.4 MB)
#   ✓ Verifying sha256
#   ✓ Upgrading to v4.25.7...
# 然后 re-exec 到新版本
```

### 复现问题 3（无 readline）

```bash
# 1. 启动 PlainRenderer
ATOMCODE_PLAIN=1 atomcode

# 2. 输入一些文字，尝试：
#    - 按方向键 ← →   （预期：移动光标，实际：输出 ^[[D ^[[C）
#    - 按 ↑ ↓         （预期：浏览历史，实际：输出 ^[[A ^[[B）
#    - 按 Ctrl+W       （预期：删除前一个词，实际：可能不生效）
```

---

## 六、修复建议

### 修复 1：跳过 force_plain 路径的终端探测

**文件:** `crates/atomcode-tuix/src/lib.rs`

**方案 A（最小改动）：** 在 `detect_light()` 调用前增加 `!force_plain` 条件

```rust
// line 280，修改前：
if caps.colors {

// 修改后：
if caps.colors && !force_plain {
```

**方案 B（更彻底）：** 在 force_plain 路径清除 `caps.colors` 和 `caps.spinner`

```rust
// line 245，在 force_plain 块内增加：
if force_plain {
    caps.raw_mode = false;
    caps.bracketed_paste = false;
    caps.tty = false;
    caps.colors = false;   // 新增：OSC 11 需要 raw mode
    caps.spinner = false;  // 新增：spinner 换行在 cooked mode 下也有问题
}
```

推荐方案 A，因为方案 B 会让 PlainRenderer 连颜色都丢掉，退化太多。方案 A 保持颜色能力但跳过有副作用的 OSC 11 探测。

### 修复 2：自更新输出纳入渲染器

**文件:** `crates/atomcode-cli/src/main.rs`

有两个可选策略：

**策略 A（最小改动）：** 在 PlainRenderer 模式下跳过同步自更新检查

```rust
// main.rs:868，修改 should_try_sync_upgrade() 或此处调用：
// 当 ATOMCODE_PLAIN 设置时，跳过同步自更新
// 异步自更新（后台）不受影响
```

**策略 B（更优）：** 将所有自更新进度信息通过 UiLine 发送给渲染器

```rust
// 将 UpgradeEvent 的渲染从 eprintln! 改为通过 channel 发送给 PlainRenderer
// 这样进度信息会以 UiLine 形式流式输出，和 TUI 输出格式一致
```

短期推荐策略 A，策略 B 是更完整的长远方案。

### 修复 3：引入 readline 支持

**文件:** `crates/atomcode-tuix/src/lib.rs`，line 350-373

```rust
// 当前：简单的 stdin.lock().lines()
// 改进：使用 rustyline 或类似库，提供：
//   - 方向键光标移动
//   - 历史记录浏览（从 History 结构读取）
//   - Tab 补全
//   - Ctrl+W 删除前一个词
```

这是三个修复中工作量最大的，建议作为独立 PR。

### 修复 4：重新定位 PlainRenderer

这是设计层面的考量。如果要让 AtomCode 真正支持类似 Claude Code 的行内交互模式，需要：

1. 将 PlainRenderer 从 "CI 保底方案" 升级为 "Inline 交互模式"
2. 增加 CLI flag（如 `--inline`）作为 `ATOMCODE_PLAIN=1` 的显式入口
3. 设计 Inline 模式下的输入体验（readline + 流式输出 + 简化的工具调用展示）
4. 考虑和 RetainedRenderer 共享事件循环，只切换渲染策略

---

## 七、关键代码索引

| 文件 | 行号 | 内容 |
|------|------|------|
| `crates/atomcode-cli/src/main.rs` | 197-230 | `should_try_sync_upgrade()` 判断逻辑 |
| `crates/atomcode-cli/src/main.rs` | 260-347 | `sync_stage_and_apply_if_newer()` 同步自更新 |
| `crates/atomcode-cli/src/main.rs` | 835-875 | 启动自更新引导 |
| `crates/atomcode-tuix/src/lib.rs` | 183-259 | TUI 初始化，渲染器选择 |
| `crates/atomcode-tuix/src/lib.rs` | 245-248 | force_plain 路径 caps 变更（问题根因） |
| `crates/atomcode-tuix/src/lib.rs` | 280-284 | OSC 11 探测调用（问题根因） |
| `crates/atomcode-tuix/src/lib.rs` | 350-373 | PlainRenderer 输入线程（无 readline） |
| `crates/atomcode-tuix/src/lib.rs` | 315-336 | 渲染器创建（Retained vs Plain 分支） |
| `crates/atomcode-tuix/src/terminal_bg.rs` | 1-40 | OSC 11 探测接口 |
| `crates/atomcode-tuix/src/terminal_bg.rs` | 43-106 | `detect_light_unix()` 实现 |
| `crates/atomcode-tuix/src/render/plain.rs` | 1-726 | PlainRenderer 完整实现 |
| `crates/atomcode-tuix/src/render/mod.rs` | 33-149 | `UiLine` 枚举定义 |
| `crates/atomcode-tuix/src/render/retained.rs` | 1-4000+ | RetainedRenderer 完整实现 |
| `crates/atomcode-tuix/src/terminal.rs` | 1-116 | `TerminalCaps` 结构定义和探测 |

---

## 八、附录：与 vim / Claude Code 的终端模式对比

### 8.1 终端进入方式的三种范式

| 范式 | 代表 | 实现方式 | AtomCode 对应 |
|------|------|----------|---------------|
| **Alternate Screen** | vim, htop, lazygit | `\x1b[?1049h` 切换到备用屏幕，退出时 `\x1b[?1049l` 恢复 | ❌ v4.23.2 后已删除（旧的 AnsiRenderer） |
| **Primary Screen + 固定 Footer** | AtomCode RetainedRenderer | DECSTBM 分屏，append-only cell-diff 渲染 | ✅ 默认 TTY 模式 |
| **Cooked Mode 行内** | Claude Code, gh CLI | 不接管终端，流式打印，readline 输入 | ⚠️ PlainRenderer（CI 保底，非交互设计） |

### 8.2 AtomCode 的演进历史

- **Phase 1-5:** 使用 Alternate Screen 的 `AnsiRenderer`
- **Phase 6 (v4.23.2+):** 切换到主屏幕的 `RetainedRenderer`，删除 `AnsiRenderer`
- **当前:** 仅 RetainedRenderer（全屏 TUI）+ PlainRenderer（管道保底）
- **未来可能:** Inline 模式（Claude Code 风格的交互）

---

## 九、自更新机制完整流程

```
atomcode 启动
  │
  ├─ is_running_as_backup()?  ──yes──► 跳过所有自更新（.bak 备份二进制）
  │
  ├─ is_dev_mode()?  ──yes──► 跳过自更新（--dev flag）
  │
  ├─ apply_pending_upgrade()
  │   └── pending.json 存在？
  │       ├── 是 → 替换二进制 → re_exec_self() → 永不返回
  │       └── 否 → 继续
  │
  ├─ should_try_sync_upgrade()?
  │   ├── 否（-p / --prompt / login / logout / mcp 等子命令）
  │   │   └── 跳过
  │   └── 是
  │       └── sync_stage_and_apply_if_newer()
  │           ├── prepare_deferred_upgrade()  // 获取 manifest + 下载 + 验证
  │           │   ├── eprintln!("✨ New version...")
  │           │   ├── eprint!("Downloading...")
  │           │   └── eprintln!("✓ Verifying...")
  │           ├── apply_pending_upgrade()     // 快进到上面的 apply 路径
  │           └── re_exec_self() → 永不返回
  │
  └── run()  // TUI/PalineRenderer 启动
```

`should_try_sync_upgrade()` 返回 `false` 的条件：
- `-p` / `--prompt` / `--prompt-file`（headless 模式）
- 子命令：`login` / `logout` / `status` / `upgrade` / `rollback` / `uninstall` / `mcp`
- 运行在备份二进制中
- dev 模式

注意：**`ATOMCODE_PLAIN=1` 不在跳过列表中。**
