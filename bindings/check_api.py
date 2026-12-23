"""Check direct ABI references. Behavioral tests run separately in each language."""
from pathlib import Path
import re

root = Path(__file__).resolve().parent
expected = set((root.parent / "abi/v1.symbols").read_text().splitlines())
for language, pattern in (("go", "*.go"), ("rust", "src/*.rs"), ("python", "ratty.py"), ("js", "ratty.mjs")):
    source = "\n".join(p.read_text() for p in (root / language).glob(pattern) if "test" not in p.name)
    source = re.sub(r"(?m)^\s*(?://|# ).*$", "", source)
    found = set(re.findall(r"\bratty_(?:abi_version|v1_\w+)\b", source))
    if found != expected:
        raise SystemExit(f"{language} ABI drift {sorted(found ^ expected)}")
    print(f"{language} references {len(found)}/{len(expected)} ABI symbols")
