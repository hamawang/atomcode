#!/usr/bin/env nu
# Hook: 代码质量检查 (Nushell)
# Trigger: post_tool_execution
# 当编辑文件后检查代码质量，给出建议

# 读取 stdin 的 JSON 输入
let input_data = (input | str trim)

if (which jq | is-not-empty) {
    let data = ($input_data | from json)
    let result_ctx = ($data | get --optional result_context)

    if ($result_ctx | is-not-empty) {
        let tool_name = ($result_ctx | get --optional tool_name | default "")
        let success = ($result_ctx | get --optional success | default false)

        # 只在编辑工具成功后触发
        if ($tool_name == "edit_file") and $success {
            let tool_args = ($result_ctx | get --optional tool_args | default "")
            let file_path = (try {
                $tool_args | from json | get file_path
            } catch {
                ""
            })

            if ($file_path | is-not-empty) {
                # 检查文件扩展名
                if ($file_path | str ends-with ".rs") {
                    print $"warning: Consider running 'cargo clippy' on ($file_path)"
                } else if ($file_path | str ends-with ".py") {
                    print $"warning: Consider running 'pylint ($file_path)'"
                } else if ($file_path | str ends-with ".ts") or ($file_path | str ends-with ".tsx") {
                    print $"warning: Consider running 'eslint ($file_path)'"
                }
            }
        }
    }
}

print "ok"
