import sys

def analyze_brackets(filepath, start_line, end_line):
    with open(filepath, 'r', encoding='utf-8') as f:
        lines = f.readlines()
    
    stack = []
    open_count = 0
    close_count = 0
    for i in range(start_line, min(end_line, len(lines))):
        line = lines[i]
        # Count braces in this line (excluding comments and strings)
        for j, ch in enumerate(line):
            if ch == '{':
                open_count += 1
                # Store (line_num, pos, char)
                stack.append((i+1, j, '{'))
            elif ch == '}':
                close_count += 1
                if stack and stack[-1][2] == '{':
                    stack.pop()
    
    # Net open brackets
    net = open_count - close_count
    print(f"Lines {start_line+1}-{end_line}: open={open_count}, close={close_count}, net={net}")
    if net > 0 and stack:
        print(f"  Unclosed bracket at line {stack[0][0]}, col {stack[0][1]}")
    
    return stack

# Test 1: format_messages function (lines 78-198)
print("=== format_messages ===")
result1 = analyze_brackets(r'D:\atomcode.pr1\crates\atomcode-core\src\provider\gemini.rs', 77, 198)

# Test 2: stream_chat function (lines 354-591)
print("\n=== stream_chat (full) ===")
result2 = analyze_brackets(r'D:\atomcode.pr1\crates\atomcode-core\src\provider\gemini.rs', 353, 592)

# Test 3: specific region for candidate loop
print("\n=== for candidate in candidates (lines 435-445) ===")
result3 = analyze_brackets(r'D:\atomcode.pr1\crates\atomcode-core\src\provider\gemini.rs', 435, 445)

# Test 4: lines around the suspected missing close
print("\n=== lines 478-490 ===")
result4 = analyze_brackets(r'D:\atomcode.pr1\crates\atomcode-core\src\provider\gemini.rs', 478, 490)

# Test 5: lines 548-560
print("\n=== lines 548-560 ===")
result5 = analyze_brackets(r'D:\atomcode.pr1\crates\atomcode-core\src\provider\gemini.rs', 548, 560)

# Count total opens/closes for stream_chat
print("\n=== Detailed stream_chat bracket analysis ===")
with open(r'D:\atomcode.pr1\crates\atomcode-core\src\provider\gemini.rs', 'r', encoding='utf-8') as f:
    lines = f.readlines()

for i in range(436, 560):
    line = lines[i]
    if '{' in line or '}' in line:
        opens = line.count('{')
        closes = line.count('}')
        print(f"  {i+1:04d}: {opens} open(s), {closes} close(s): {line.rstrip()}")
