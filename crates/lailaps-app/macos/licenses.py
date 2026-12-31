"""Prints the license texts of everything compiled into the Mac app (they must travel with the download)."""

import json
import subprocess
from pathlib import Path

NAMES = ("license", "licence", "copying", "notice", "unlicense")

meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", "aarch64-apple-darwin"]
))  # fmt: skip
texts: dict[str, list[str]] = {}
missing = []
for pkg in sorted(meta["packages"], key=lambda p: p["name"]):
    if pkg["source"] is None:  # our own crates
        continue
    root = Path(pkg["manifest_path"]).parent
    # One and two levels down: C libraries that a crate brings along (llama.cpp, OpenSSL, SQLCipher).
    files = [f for pattern in ("*", "*/*", "*/*/*") for f in root.glob(pattern) if f.is_file() and f.name.lower().startswith(NAMES)]
    label = f"{pkg['name']} {pkg['version']} ({pkg['license'] or 'see text'}) https://crates.io/crates/{pkg['name']}"
    if not files:
        missing.append(label)
    for f in files:
        users = texts.setdefault(f.read_text(encoding="utf-8", errors="replace").strip(), [])
        if label not in users:
            users.append(label)
texts[Path("assets/licenses/onnxruntime.txt").read_text(encoding="utf-8").strip()] = [
    "ONNX Runtime (MIT), its own dependencies: https://github.com/microsoft/onnxruntime/blob/main/ThirdPartyNotices.txt"
]
assert len(texts) > 50, "cargo metadata found almost no licenses"

print("Lailaps contains the following software. The source of each package is at the address next to its name.\n")
print("Packages that ship no license text of their own:\n" + "\n".join(missing))
for text, users in texts.items():
    print("\n" + "=" * 80 + "\n" + "\n".join(users) + "\n" + "-" * 80 + "\n" + text)
