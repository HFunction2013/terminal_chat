#!/usr/bin/env python3
"""Verify every `#[register_hook]` function is exported by cli-core / srv-core."""
import pathlib
import re
import struct
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = pathlib.Path("target/debug")

def source_hooks(crate: str):
    names = set()
    pat = re.compile(
        r"#\[register_hook[^\]]*\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?fn\s+(\w+)",
        re.M,
    )
    for path in (ROOT / "crates" / crate / "src").rglob("*.rs"):
        names.update(pat.findall(path.read_text(encoding="utf-8")))
    return sorted(names)

def pe_exports(data: bytes):
    if data[:2] != b"MZ":
        return set()
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe:pe+4] != b"PE\0\0":
        return set()
    coff = pe + 4
    nsect = struct.unpack_from("<H", data, coff + 2)[0]
    opt_size = struct.unpack_from("<H", data, coff + 16)[0]
    opt = coff + 20
    magic = struct.unpack_from("<H", data, opt)[0]
    dd = opt + (112 if magic == 0x20B else 96)
    exp_rva, exp_size = struct.unpack_from("<II", data, dd)
    if not exp_rva:
        return set()
    sections = []
    soff = opt + opt_size
    for i in range(nsect):
        off = soff + i * 40
        vsize, vaddr, rsize, rptr = struct.unpack_from("<IIII", data, off + 8)
        sections.append((vaddr, max(vsize, rsize), rptr))
    def rva_to_off(rva):
        for vaddr, size, rptr in sections:
            if vaddr <= rva < vaddr + size:
                return rptr + (rva - vaddr)
        raise ValueError(f"unmapped RVA {rva:#x}")
    e = rva_to_off(exp_rva)
    nnames = struct.unpack_from("<I", data, e + 24)[0]
    names_rva = struct.unpack_from("<I", data, e + 32)[0]
    noff = rva_to_off(names_rva)
    names = set()
    for i in range(nnames):
        nrva = struct.unpack_from("<I", data, noff + i * 4)[0]
        start = rva_to_off(nrva)
        end = data.index(b"\0", start)
        names.add(data[start:end].decode("ascii", "replace"))
    return names

def library_exports(crate: str):
    candidates = [
        TARGET / f"lib{crate.replace('-', '_')}.so",
        TARGET / f"lib{crate.replace('-', '_')}.dylib",
        TARGET / f"{crate.replace('-', '_')}.dll",
    ]
    lib = next((p for p in candidates if p.exists()), None)
    if lib is None:
        raise SystemExit(f"missing built library for {crate}; run cargo build first")
    if lib.suffix == ".dll":
        return pe_exports(lib.read_bytes())
    flag = "-gU" if lib.suffix == ".dylib" else "-D"
    out = subprocess.check_output(["nm", flag, "--defined-only", str(lib)], text=True)
    names = {line.split()[-1] for line in out.splitlines() if line.strip()}
    if lib.suffix == ".dylib":
        # Mach-O C symbols carry a leading underscore in nm output.
        names = {n[1:] if n.startswith("_") else n for n in names}
    return names

def main():
    ok = True
    for crate, lib in [("cli-core", "cli-core"), ("srv-core", "srv-core")]:
        hooks = source_hooks(crate)
        exports = library_exports(lib)
        missing = [h for h in hooks if h not in exports]
        if missing:
            ok = False
            print(f"{crate}: missing exports: {missing}")
        else:
            print(f"{crate}: {len(hooks)} registered hooks exported")
    return 0 if ok else 1

if __name__ == "__main__":
    sys.exit(main())
