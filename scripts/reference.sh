#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
case "$#" in
0) file=reference/observations.txt; echo "Frozen observations only";;
1) "$1" > "$tmp/run"; file="$tmp/run"; echo "External measurements";;
*) exit 2;;
esac
python3 - "$file" <<'PY'
from pathlib import Path
import sys
lines=Path(sys.argv[1]).read_text().splitlines()
if lines[0]!='pending 0 1': raise ValueError(lines[0])
data=[list(map(int,line.split())) for line in lines[1:]]
if [r[0] for r in data]!=[4095,4096,4097,8192,8193,16384,8192,8191,4096,4095,0]:
    raise ValueError("checkpoints")
for n,under,total,peak,active,all_bytes,s,c in data:
    if not (under==0 and 0<=peak<=total<=1024*peak and 0<active<=all_bytes and min(s,c)>0):
        raise ValueError(n)
print('C++ summary: checkpoints',len(data),'final sum',data[-1][2],'final peak',data[-1][3])
PY
cmp reference/observations.txt "$file"
