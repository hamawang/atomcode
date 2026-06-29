import sys
with open('D:\\DEV\\tool\\atomcode\\atomcode\\mcp_web_test.py', 'r', encoding='utf-8') as f:
    content = f.read()

idx = content.find('MOCK_SERVER_CODE = r')
if idx >= 0:
    end = content.rfind('"""')
    if end > idx:
        inner = content[idx+len('MOCK_SERVER_CODE = r'):end]
        print(f'Inner len: {len(inner)}')
        # Check for sequences that would break raw string
        for q in ['"""', "'''"]:
            cnt = inner.count(q)
            print(f'{q} count: {cnt}')
    else:
        print('No closing """ found')
else:
    print('No MOCK_SERVER_CODE found')

# Check the actual problematic line
lines = content.split('\n')
for i in range(347, 352):
    line = lines[i] if i < len(lines) else 'EOF'
    print(f'Line {i+1}: {repr(line)[:200]}')
