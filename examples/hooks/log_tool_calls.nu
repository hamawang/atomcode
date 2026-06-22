#!/usr/bin/env nu
# Hook: 工具调用日志记录 (Nushell)
# Trigger: post_tool_execution
# 记录所有工具调用到日志文件

# 读取 stdin 的 JSON 输入
let input_data = (input | str trim)

# 解析关键信息（需要 jq，如果没有则跳过）
if (which jq | is-not-empty) {
    let data = ($input_data | from json)
    let result_ctx = ($data | get --optional result_context)

    if ($result_ctx | is-not-empty) {
        let tool_name = ($result_ctx | get --optional tool_name | default "unknown")
        let tool_args = ($result_ctx | get --optional tool_args | default "")
        let success = ($result_ctx | get --optional success | default false)
        let duration = ($result_ctx | get --optional duration_ms | default "")

        # 记录到日志文件
        let log_dir = $"($env.HOME)/.atomcode/hooks-logs"
        mkdir $log_dir
        let log_file = $"($log_dir)/tool-calls.log"

        let timestamp = (date now | format date "%Y-%m-%d %H:%M:%S")
        # Build log line using concatenation to avoid interpolation issues with parentheses
        let log_line = ("[" + $timestamp + "] " + $tool_name + " (dur=" + $duration + "ms, success=" + ($success | into string) + ")")
        $log_line | save --append $log_file
    }
}

# 返回 ok 表示 hook 执行成功
print "ok"
