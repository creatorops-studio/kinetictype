#!/usr/bin/env python3
"""Reproduce the token-saving benchmark for kinetictype.

Token estimate: tokens ~= characters / 4 (the standard approximation
the sibling tools use). The "old way" is a hand-written Remotion
component that produces the same clip (benches/remotion-code.tsx);
the "new way" is the JSON timeline spec plus the one CLI command.

Usage: python3 scripts/gen_bench_dump.py [spec.json]
Default spec: examples/title-card.json
"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

def tokens(chars: int) -> int:
    return chars // 4

def main() -> None:
    spec_path = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "examples" / "title-card.json"
    spec_text = spec_path.read_text()
    remotion = (ROOT / "benches" / "remotion-code.tsx").read_text()
    command = "kinetictype render spec.json --output out.mp4"
    spec_tok = tokens(len(spec_text))
    remotion_tok = tokens(len(remotion))
    cmd_tok = tokens(len(command))
    new_way = spec_tok + cmd_tok
    ratio = remotion_tok / new_way if new_way else 0.0
    print(f"spec:      {len(spec_text):6d} chars -> {spec_tok:5d} tokens ({spec_path.name})")
    print(f"command:   {len(command):6d} chars -> {cmd_tok:5d} tokens")
    print(f"new way:   {'':6s}    -> {new_way:5d} tokens")
    print(f"Remotion:  {len(remotion):6d} chars -> {remotion_tok:5d} tokens (benches/remotion-code.tsx)")
    print(f"saving:    {ratio:.1f}x fewer tokens")

if __name__ == "__main__":
    main()
