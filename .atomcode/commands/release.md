# Release — 发布流程

执行完整发布流程：更新版本号 → 提交 → 打 tag。

## 用法
```
/release <版本号>
```

## 示例
```
/release 4.23.0
```

## 流程
1. 更新 workspace Cargo.toml 的版本号
2. 更新各 crate 的 `version.workspace = true` 引用
3. 更新 CHANGELOG（如有）
4. 提交变更：`git commit -m "chore: bump version to v{version}"`
5. 打 tag：`git tag atomcode-v{version}`
6. 推送：`git push && git push --tags`

## 注意
- 版本号格式：`X.Y.Z`（不带 v 前缀，tag 会自动加 v）
- tag 格式必须为 `atomcode-v*` 才会触发 GitHub Actions 发布
