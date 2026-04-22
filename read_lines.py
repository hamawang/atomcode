with open(r'D:\atomcode_Guowenchao\crates\atomcode-core\src\tool\bash.rs', 'r', encoding='utf-8') as f:
    lines = f.readlines()
    # Find lines with "safe ="
    for i, l in enumerate(lines, 1):
        if 'safe' in l.lower() and ('=' in l):
            print(f'{i}: {l}', end='')
        # Show rm logic area (around lines 620-700)
    print("\n--- rm logic area (620-700) ---")
    for i, l in enumerate(lines[619:700], 620):
        print(f'{i}: {l}', end='')