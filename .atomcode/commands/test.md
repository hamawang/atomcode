# Test — 运行测试

运行工作区所有测试，确认改动未引入回归。

## 用法
```
/test [可选: 过滤参数]
```

## 示例
```
/test                  # 运行全部测试
/test atomcode-core    # 只运行 core crate 的测试
/test -- integration   # 运行集成测试
```
