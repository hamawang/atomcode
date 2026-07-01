# 共创大赛 — 标准操作流程 (SOP)

> 版本: 1.0 | 最后验证: 2026-07-01 | 仓库: atomgit_atomcode/atomcode

## 流程图

```
发现 Bug → 本地复现 → 写 Issue 文档 → 代码修复 → 编译验证
    ↓           ↓           ↓            ↓          ↓
 代码审查   截图留证   issue.md    git branch   cargo check
    ↓                      ↓            ↓          ↓
 提 Issue (#N)         提 MR (!M)     git push    ✅ 零错误
    ↓                      ↓
 linked_merge_requests API 关联
```

---

## 第一步：Bug 发现与复现

### 1.1 发现途径

- 浏览源码，追踪特定代码路径（如 `ATOMCODE_PLAIN=1` → `force_plain`）
- 查看已有 Issue/MR，寻找遗漏的边界情况
- 实际运行二进制，观察异常输出

### 1.2 复现

```bash
# 编译并运行
cargo build --release -p atomcode
ATOMCODE_PLAIN=1 ./target/release/atomcode

# 截图保存
# 放到 issues/NNN-short-name/screenshots/
```

---

## 第二步：编写 Issue 文档

### 2.1 本地目录结构

```
issues/
├── 001-short-name/          # 本地索引递增，与远端 #N 对应
│   ├── issue.md             # Issue 描述（提交用）
│   └── screenshots/         # 截图
├── 002-another-bug/
│   ├── issue.md
│   └── screenshots/
└── 003-next-bug/
```

**本地索引规则：**
- 使用递增数字（001, 002, 003...）
- 短横线连接的英文描述
- 远端 IID 在创建后记录（写入 `run-record.json`）

### 2.2 Issue 文档模板

每个 `issue.md` 必须包含：

```markdown
## 问题描述
（一段话说清楚）

## 复现环境
- 平台: Linux / macOS / Windows
- 版本: v4.x.x
- 终端: xterm-256color / Kitty / ...
- Provider: deepseek-v4-flash / ...

## 复现命令
```bash
ATOMCODE_PLAIN=1 atomcode
```

## 实际输出
（原始终端输出，含 ANSI 序列逐字节解码表）

## 预期输出
（干净的输出）

## N步调用链追踪
（从入口到 bug 点的完整代码路径，每步标注文件:行号）

## 修复
（精确 diff + 理由说明）

## 验证方法
（修复后的验证命令 + 预期输出）
```

**关键要素（不可缺失）：**
1. ✅ 终端原始输出
2. ✅ ANSI 序列逐字节解码（如适用）
3. ✅ N步调用链（标注文件:行号）
4. ✅ 修复 diff
5. ✅ 验证方法

---

## 第三步：代码修复

### 3.1 分支命名

```
前缀      用途
fix/      Bug 修复
feat/     新功能
docs/     仅文档
refactor/ 重构
chore/    构建/CI/工具
```

示例: `fix/plain-mode-ansi-leak`

### 3.2 基于 main 创建分支

```bash
git checkout main
git pull origin main
git checkout -b fix/my-branch
```

### 3.3 应用修复 + 编译验证

```bash
# 修改代码...
cargo check  # 或 cargo check -p atomcode
# 必须零错误！
```

### 3.4 提交推送

```bash
git add <files>
git commit -m "fix: <简洁描述>

<详细说明>

1 file, +M/-N

Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>"
git push origin fix/my-branch
```

---

## 第四步：创建 Issue

### 4.1 准备 Token

```bash
# 检查 Token 有效期（必须用 xujiashuai 的 Bearer token）
cd /opt/atomgit/myrepo/gitcode-auto-script
python3 login/token_refresh.py --check

# 如过期，重新登录
nix-shell -p python312Packages.pycryptodome --run "python3 login/gitcode_login.py --agent agent-xjs"
```

### 4.2 调用 API 创建 Issue

```python
# ⚠️ 关键：body 不要带 labels 字段！否则 403
body = {
    'title': '[共创大赛][Bug] 标题',
    'description': '<issue.md 内容>',
    'project_id': 'atomgit_atomcode%2Fatomcode',
    'confidential': False,
    # 无 labels!
}

POST https://web-api.gitcode.com/issuepr/api/v1/issue/atomgit_atomcode%2Fatomcode/issues
Headers: Authorization: Bearer <token>
```

---

## 第五步：创建 MR 并关联 Issue

### 5.1 跨 Fork MR 创建

```python
# ⚠️ 关键：POST 到 FORK API，设 target_project_id 为上游
body = {
    'source_branch': 'fix/my-branch',
    'target_branch': 'main',
    'target_project_id': 9709354,  # 上游 atomgit_atomcode/atomcode
    'title': '[共创大赛] fix: 标题',
    'description': 'Closes #929\n\n描述...',
}

POST https://web-api.gitcode.com/api/v1/projects/9864464/merge_requests
#                              fork ID (xujiashuai/atomcode) ─┘
```

### 5.2 双向关联 Issue ↔ MR

```python
# 1. 从 MR 列表获取 internal id（非 iid！）
GET .../api/v1/projects/9709354/merge_requests?search=关键词
mr_id = response['content'][0]['id']  # internal id，如 8809140

# 2. 调用 linked_merge_requests API
POST .../issuepr/api/v1/issue/atomgit_atomcode%2Fatomcode/issues/iid/{issue_iid}/merge_request/{mr_id}/linked_merge_requests
Body: {}
```

---

## API 速查表

### 端点汇总

| 操作 | 方法 | URL 模板 |
|------|------|----------|
| 查找项目 ID | GET | `web-api.gitcode.com/api/v1/projects/{ns}%2F{repo}` |
| 创建 Issue | POST | `web-api.gitcode.com/issuepr/api/v1/issue/{ns}%2F{repo}/issues` |
| 读 Issue 列表 | GET | `web-api.gitcode.com/issuepr/api/v1/issue/{ns}%2F{repo}/issues?state=opened` |
| 读 Issue 详情 | GET | `web-api.gitcode.com/issuepr/api/v1/issue/{ns}%2F{repo}/issues/{iid}` |
| 创建 MR (跨 fork) | POST | `web-api.gitcode.com/api/v1/projects/{FORK_ID}/merge_requests` |
| 读 MR 列表 | GET | `web-api.gitcode.com/api/v1/projects/{UPSTREAM_ID}/merge_requests?state=all&search=` |
| 关联 Issue↔MR | POST | `web-api.gitcode.com/issuepr/api/v1/issue/{ns}%2F{repo}/issues/iid/{iid}/merge_request/{mr_id}/linked_merge_requests` |
| 上传截图 | POST | `gitcode.com/{ns}/{repo}/uploads/image_file` |
| 图片 CDN | GET | `raw.gitcode.com/user-images/assets/{project_id}/{uuid}/{file}` |

### 项目 ID

| 仓库 | ID | 用途 |
|------|----|------|
| atomgit_atomcode/atomcode | **9709354** | 上游（Issue/MR 目标） |
| xujiashuai/atomcode | **9864464** | Fork（MR 创建的 POST 目标） |

### 认证

| API | 需要 | Token 来源 |
|-----|------|-----------|
| issuepr (Issue CRUD) | `Bearer` (OAuth) | `login/tokens.json` (agent-xjs) |
| 主 API (MR CRUD) | `Bearer` (OAuth) | 同上 |
| 上传截图 | `Bearer` (OAuth) | 同上 |

---

## 关键陷阱（踩坑记录）

| # | 陷阱 | 错误表现 | 正确做法 |
|---|------|----------|----------|
| 1 | Issue body 带 `labels` 字段 | HTTP 403 "您没有此操作权限" | **去掉 labels 字段** |
| 2 | 跨 fork MR POST 到上游 API | HTTP 403 "无权操作" | **POST 到 fork API + target_project_id** |
| 3 | MR 关联用 iid | 404 Not Found | **从列表查 internal `id`** |
| 4 | 用 PAT token 调 issuepr | HTTP 401 | **用 OAuth Bearer token** |
| 5 | 用 GitLab `/api/v4/` 路径 | HTTP 404 NOT_PATH | **用 `/api/v1/` 或 `/issuepr/api/v1/`** |
| 6 | 图片用 `gitcode.com/.../uploads/` URL | SPA 返回 HTML | **用 `raw.gitcode.com/user-images/assets/` CDN** |
| 7 | flat endpoint 传 `project_id` 参数 | 被静默忽略 | **用嵌套路径 `/projects/{id}/...`** |
| 8 | WAF 拦截 (HTTP 418) | CloudWAF 拦截 | **加 Origin + Referer + Cookie headers** |

---

## 完成检查清单

每完成一轮 Issue/MR，确认：

- [ ] `issues/NNN-name/issue.md` 存在且包含 5 要素
- [ ] 截图在 `screenshots/` 目录
- [ ] 代码分支已推送
- [ ] `cargo check` 零错误
- [ ] Issue 在远端创建成功（记录 IID）
- [ ] MR 在远端创建成功（记录 IID）
- [ ] Issue ↔ MR 双向关联成功
- [ ] 本地 `run-record.json` 已保存

---

## 本轮实战记录

| # | 本地目录 | 远端 Issue | 远端 MR | 分支 | 状态 |
|---|----------|-----------|---------|------|------|
| 1 | `001-osc11-leak` | #920 | !533 | `fix/plain-mode-ansi-leak` | ✅ 已合并 |
| 2 | `002-self-update-eprintln` | #921 | !533 | `fix/plain-mode-ansi-leak` | ✅ 已合并 |
| 3 | `003-pending-upgrade-eprintln` | #929 | !537 | `fix/pending-upgrade-plain-println` | 🆕 已提交 |
