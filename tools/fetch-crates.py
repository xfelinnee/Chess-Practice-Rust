"""Unpack the libraries listed in Cargo.lock into .toolchain/cargo.

Only needed on drives formatted as exFAT: cargo can't unpack some crates there
because exFAT can't store file dates before 1980. Everything is checked against
the SHA-256 sums in Cargo.lock before it is unpacked.

    python -I tools/fetch-crates.py
"""
import hashlib, io, re, tarfile, urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

root = Path(__file__).resolve().parent.parent
registry = root / ".toolchain/cargo/registry"
index = next((registry / "index").glob("index.crates.io-*")).name
cache, src = registry / "cache" / index, registry / "src" / index
cache.mkdir(parents=True, exist_ok=True)

lock = (root / "Cargo.lock").read_text(encoding="utf-8")
crates = re.findall(r'name = "([\w-]+)"\nversion = "([^"]+)"\nsource = "registry[^\n]*\nchecksum = "(\w{64})"', lock)


def get(crate):
    name, version, want = crate
    full = f"{name}-{version}"
    out = src / full
    if (out / ".cargo-ok").exists() and (out / ".cargo-ok").stat().st_size:
        return 0
    file = cache / f"{full}.crate"
    data = file.read_bytes() if file.exists() else b""
    if hashlib.sha256(data).hexdigest() != want:
        with urllib.request.urlopen(f"https://static.crates.io/crates/{name}/{full}.crate", timeout=60) as r:
            data = r.read()
        if hashlib.sha256(data).hexdigest() != want:
            raise SystemExit(f"checksum mismatch: {full}")
        file.write_bytes(data)
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as tar:
        for m in tar:
            parts = Path(m.name).parts
            if not m.isfile() or parts[0] != full or ".." in parts:
                continue
            target = src / m.name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(tar.extractfile(m).read())
    (out / ".cargo-ok").write_text('{"v":1}')
    return 1


with ThreadPoolExecutor(8) as pool:
    print(f"{sum(pool.map(get, crates))} unpacked, {len(crates)} crates in Cargo.lock")
