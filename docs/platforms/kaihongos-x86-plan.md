# KaihongOS x86 适配计划

> 基于 AtomCode v4.25.7 | 计划制定日期: 2026-06-30

---

## 项目现状

该项目**已具备 HarmonyOS/OpenHarmony ARM64 的部分支持**：

| 文件 | 现有的 OHOS 支持 |
|---|---|
| `self_update.rs` | `cfg(any(target_os = "ohos", target_env = "ohos"))` → `"ohos-arm64"` |
| `tool/bash.rs` | `cfg(target_env = "ohos")` 使用 `sh` 替代 `bash` |
| `tuix/commands.rs` | `cfg!(target_env = "ohos")` 登录流程中省略可点击 URL |
| `latest.json` | 已发布 `ohos-arm64` 条目 |
| `npm` 包 | 已声明 `ohos-arm64` |
| README | 已列出 "HarmonyOS PC" 为支持平台 |

**但目前仅支持 ARM64 — `ohos-x64` 在代码库中任何地方都不存在。**

KaihongOS x86 使用与现有 ARM64 版本相同的 `*-linux-ohos` 目标三元组
（`x86_64-unknown-linux-ohos`，`target_env = "ohos"`），
因此大部分 OHOS 条件编译逻辑可复用。

---

## 第 1 阶段：目标检测与分发清单

### 1.1 `self_update.rs` — 将 `ohos-x64` 加入目标检测

**文件**：`crates/atomcode-core/src/self_update.rs`  
**行号**：≈ L120–126

当前逻辑：

```rust
#[cfg(any(target_os = "ohos", target_env = "ohos"))]
{
    return match std::env::consts::ARCH {
        "aarch64" | "arm64" => Some("ohos-arm64"),
        _ => None,   // ← x86_64 走这里，返回 None —— 自更新失效
    };
}
```

变更：添加 `"x86_64" => Some("ohos-x64")` 分支。

### 1.2 `latest.json` — 发布时添加 `ohos-x64` 条目

**文件**：`latest.json`  
在 CI 构建新版本时，为 x86 二进制文件添加一个 `"ohos-x64": { ... }` 键。

### 1.3 npm 包 — 添加 `ohos-x64` 平台映射

**文件**：
- `packages/npm/bin/atomcode.js` — 添加 `x64: "@atomgit.com/atomcode-ohos-x64"`
- `packages/npm/scripts/build_npm_package.sh` — 添加 `"ohos-x64:ohos:x64"` 条目和 npm 可选依赖
- 错误信息需同时列举 `ohos (arm64/x64)` 架构

---

## 第 2 阶段：构建基础设施

### 2.1 `.cargo/config.toml` — 添加 OHOS x86 链接器配置

**文件**：`.cargo/config.toml`

添加：

```toml
[target.x86_64-unknown-linux-ohos]
linker = "x86_64-linux-ohos-gcc"
```

> 注意：相比 musl 静态链接，OHOS 二进制文件应采用动态链接，链接到系统的 musl libc
>（`/lib/ld-musl-x86_64.so.1`）。

### 2.2 CI 工作流 — 添加 OHOS 构建 Job

**文件**：`.github/workflows/build.yml`

建议创建独立 job `build-ohos`：

```yaml
build-ohos:
  runs-on: ubuntu-latest
  steps:
    - uses: actions/checkout@v4
    - uses: dtolnay/rust-toolchain@stable
    - name: Add OHOS targets
      run: |
        rustup target add x86_64-unknown-linux-ohos
        rustup target add aarch64-unknown-linux-ohos
    - name: Install cross-compilation tools
      run: |
        # 下载 x86_64 / aarch64 OHOS 交叉编译器
        # ...
    - name: Build x86_64
      run: cargo build --release --target x86_64-unknown-linux-ohos
    - name: Build ARM64
      run: cargo build --release --target aarch64-unknown-linux-ohos
    - name: Upload x86_64
      run: # 上传 ohos-x64 二进制
    - name: Upload ARM64
      run: # 上传 ohos-arm64 二进制
```

---

## 第 3 阶段：运行时平台适配

### 3.1 浏览器打开 — 修复 OHOS（同时修复 x86 和 ARM64）

三个 `open_browser` 函数目前按 `target_os = "linux"` / `"macos"` / `"windows"` 分发。
由于 OHOS 的 `target_os = "ohos"`，它匹配不到上述任一条件，落入无操作分支。

**需要修改的文件**：

| 文件 | 行号 |
|---|---|
| `crates/atomcode-core/src/auth/oauth.rs` | ≈L561–592 |
| `crates/atomcode-core/src/mcp/oauth.rs` | ≈L751–769 |
| `crates/atomcode-capabilities/src/mcp/oauth.rs` | ≈L753–771 |

**变更**：在每个文件中添加 `#[cfg(target_env = "ohos")]` 分支，使用 HarmonyOS 意图启动器
（`aa open` / `Ability` 调用）或回退到 `xdg-open`（如果可用）。

备选方案：对于 OHOS，浏览器打开可以使用 `cmd /c start <url>` 或类似的 shell 调用。

### 3.2 系统通知 — 添加 OHOS 分支

**文件**：`crates/atomcode-core/src/notify.rs`（≈L445–516）

`spawn_system_notification` 目前按 `macos` / `linux`（notify-send）/ `windows`（PowerShell）分发。
OHOS 无 `notify-send` 也无 `powershell`。

**变更**：添加 `#[cfg(target_env = "ohos")]` 分支。选项（按优先级）：
1. 通过 OHOS C API (`Notification.request()`) 发送通知
2. 使用 `anotify` shell 工具（如果可用）
3. 回退到终端铃声（`\x07`）
4. 静默跳过（最差情况，总比 panic 好）

### 3.3 敏感路径 — 添加 OHOS 保护前缀

**文件**：
- `crates/atomcode-core/src/tool/mod.rs`（≈L536–570）
- `crates/atomcode-capabilities/src/tools/sensitive_path.rs`

OHOS 不使用标准 FHS。关键路径差异：

| Linux | OHOS |
|---|---|
| `/etc` | `/system/etc` |
| `/usr` | `/system/usr` |
| `/bin` | `/system/bin` |
| `/root` | 不存在 |
| `/var` | `/data`（部分替代） |
| `/home` | `/data/home` |

**变更**：添加 OHOS 特定 `SYSTEM_PROTECTED_PREFIXES` 守护路径：
```rust
#[cfg(target_env = "ohos")]
const SYSTEM_PROTECTED_PREFIXES: &[&str] = &[
    "/system",
    "/chipset",
    "/vendor",
    "/data",
];
```

### 3.4 运行 bash 命令 — 验证 TIOCNOTTY

**文件**：`crates/atomcode-core/src/tool/bash.rs`（≈L820–823）

```rust
#[cfg(target_os = "macos")]
const TIOCNOTTY: u64 = 0x20007471;
#[cfg(not(target_os = "macos"))]
const TIOCNOTTY: u64 = 0x5422;  // Linux 值
```

OHOS 使用 Linux 兼容的 ioctl 编号，因此 `0x5422` 应保持正确。需要在 OHOS x86 上
验证 `setsid()` + `TIOCNOTTY` 行为是否与 ARM64 一致。

### 3.5 平台规则（系统提示）

**文件**：`crates/atomcode-core/src/config/mod.rs`（≈L41–49）

`platform_rules()` 目前根据 `cfg!(target_os)` 分发（windows / macos / 其他 → linux）。
OHOS 编译时 `target_os = "ohos"`，但运行时 `std::env::consts::OS` 返回 `"linux"`。

**变更**：添加特定于 OHOS 的规则，包括：
- OHOS 使用 `sh`（mksh），而非 `bash`
- 软件包管理通过 `bm`（bundlizer）和 `ohpm`，而非 `apt`/`brew`/`winget`
- 文件系统布局无标准 `/tmp`
- 检查工具：`which`（部分可用）或 `type`

---

## 第 4 阶段：测试与验证

| 测试领域 | 方法 |
|---|---|
| 编译检查 | `cargo check --target x86_64-unknown-linux-ohos` 对所有 crate 操作 |
| 全量构建 | `cargo build --release --target x86_64-unknown-linux-ohos` |
| 自更新检测 | 在 OHOS x86 上运行 `detect_target()` → 期望 `Some("ohos-x64")` |
| npm 包 | `npm pack` + 验证平台映射表 |
| CI | 在 GitHub Actions 上运行 OHOS x86 job（可能需要自托管运行器） |
| OAuth 登录 | 验证浏览器打开 + 回调流程 |
| Bash 工具 | 验证 `sh -c` 命令执行和进程组清理 |
| 通知 | 验证系统通知（如果实现） |

---

## 第 5 阶段：文档与发布

- 更新 `README.md` / `README.zh-CN.md` 平台徽章，加入 `ohos-x64`
- 更新 npm `package.json` 版本号
- 创建新 Git 标签
- 添加 `latest.json` 中的 `ohos-x64` 条目
- 发布二进制文件至 AtomGit Release

---

## 需修改文件总结

| # | 文件 | 变更性质 | 影响范围 |
|---|---|---|---|
| 1 | `crates/atomcode-core/src/self_update.rs` | 微小（+1 行） | 自更新 |
| 2 | `.cargo/config.toml` | 微小（+3 行） | 构建 |
| 3 | `.github/workflows/build.yml` | 中等（新 CI job） | 持续集成 |
| 4 | `latest.json` | 微小（发布时） | 分发 |
| 5 | `packages/npm/bin/atomcode.js` | 微小（+1 行） | npm 包 |
| 6 | `packages/npm/scripts/build_npm_package.sh` | 微小（+1 行） | npm 构建 |
| 7 | `crates/atomcode-core/src/auth/oauth.rs` | 中等（新 OHOS 分支） | OAuth 登录 |
| 8 | `crates/atomcode-core/src/mcp/oauth.rs` | 中等（新 OHOS 分支） | MCP OAuth |
| 9 | `crates/atomcode-capabilities/src/mcp/oauth.rs` | 中等（新 OHOS 分支） | 能力层 MCP |
| 10 | `crates/atomcode-core/src/notify.rs` | 中等（新 OHOS 分支） | 系统通知 |
| 11 | `crates/atomcode-core/src/tool/mod.rs` | 小（OHOS 敏感路径） | 文件安全 |
| 12 | `crates/atomcode-capabilities/src/tools/sensitive_path.rs` | 小（OHOS 敏感路径） | 能力层安全 |
| 13 | `crates/atomcode-core/src/config/mod.rs` | 小（新 OHOS 平台规则） | Agent 提示 |
| 14 | `README.md` / `README.zh-CN.md` | 微小（徽章/文本更新） | 文档 |

---

## 改造总工作量估算

- **微小变更**（+1~5 行）：约 8 处
- **小变更**（+10~30 行）：约 3 处
- **中等变更**（+30~80 行）：约 4 处

总体工作量约 **10–15 个文件修改**，大部分修改量小且集中在点状条件编译分支上。
大部分基础设施（OHOS cfg 分支、`target_env = "ohos"` 检查、`sh` 替代方案）
已由 ARM64 OHOS 工作建立。第 3 阶段（浏览器打开 + 通知）是需要新平台知识的
唯一较大投入。
