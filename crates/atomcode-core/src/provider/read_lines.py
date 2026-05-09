import sys
f=open(r'D:\atomcode.pr1\crates\atomcode-core\src\provider\gemini.rs','r',encoding='utf-8')
lines=f.readlines()
start = int(sys.argv[1]) if len(sys.argv)>1 else 88
end = int(sys.argv[2]) if len(sys.argv)>2 else 135
for i in range(start, min(end, len(lines))):
    print('%04d: %s'%(i+1,lines[i]),end='')
f.close()
