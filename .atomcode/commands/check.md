# Check — 编译检查

运行 `cargo check --workspace` 快速检查编译错误，无需完整构建。

## 用法
```
/check
```

## 说明
- 比 `cargo build` 快得多，只做类型检查和借用检查
- 不生成二进制文件
- 适用于快速验证代码是否正确
