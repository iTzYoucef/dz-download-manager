"""Collects the license texts of every library built into the app: python tools/licenses.py OUT.txt"""
import json, pathlib, subprocess, sys

meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-gnu"]))
texts, listing, bare = {}, [], []
for p in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
    if p["source"] is None:
        continue
    name = f'{p["name"]} {p["version"]}'
    listing.append(f'{name}  |  {p["license"] or p["license_file"]}  |  {p["repository"] or ""}')
    root = pathlib.Path(p["manifest_path"]).parent
    found = [f for f in root.rglob("*") if f.is_file() and f.suffix.lower() in ("", ".txt", ".md")
             and f.name.lower().startswith(("license", "licence", "copying", "notice", "unlicense", "copyright"))]
    if not found:
        bare.append(name)
    for f in found:
        texts.setdefault(f.read_text("utf-8", "replace").replace("\r\n", "\n").strip(), set()).add(name)
line = "\n" + "=" * 78 + "\n"
out = ["Dz Download Manager is built with the libraries below. Each keeps its own license.\n", *listing]
if bare:
    out.append("\nThese packages ship no license file; their license is the one named above: " + ", ".join(bare))
body = "\n".join(out) + "".join(f"{line}{', '.join(sorted(n))}{line}\n{t}\n" for t, n in texts.items())
pathlib.Path(sys.argv[1]).write_text(body, "utf-8")
print(len(listing), "libraries,", len(texts), "texts,", len(bare), "without a file")
