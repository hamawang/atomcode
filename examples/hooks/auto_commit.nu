#!/usr/bin/env nu
# Hook: 自动 Git 提交 (Nushell)
# Trigger: post_turn
# 每 N 轮对话后自动提交代码变更

# 读取输入
let input_data = (input | str trim)

if (which jq | is-not-empty) {
    let turn_number = (try {
        $input_data | from json | get hook_context.turn_number
    } catch {
        0
    })

    # 每 5 轮自动提交
    if ($turn_number mod 5 == 0) {
        # 检查是否有变更
        let has_changes = (try {
            not (^git diff --quiet)
        } catch {
            false
        })

        if $has_changes {
            # 自动提交
            ^git add -A
            let commit_ok = (try {
                ^git commit -m $"Auto-commit at turn ($turn_number) [atomcode]"
                true
            } catch {
                false
            })

            if not $commit_ok {
                print "warning: Auto-commit failed"
            }
        }
    }
}

print "ok"
