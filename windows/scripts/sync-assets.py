#!/usr/bin/env python3
"""Sync localization tables and bundle the transparent Windows icon artwork.

Usage:
  python3 windows/scripts/sync-assets.py          # regenerate i18n JSON + Windows ICO (if sips/PIL available)
  python3 windows/scripts/sync-assets.py --check  # verify shared assets and embedded icons
"""
import argparse
import json
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RESOURCES = ROOT / "Sources" / "QingYuApp" / "Resources"
ICON_SIZES = (16, 20, 24, 32, 48, 64, 128, 256)
I18N_OUT = ROOT / "windows" / "assets" / "i18n"
ICON_OUT = ROOT / "windows" / "assets" / "icons"
# Name in shared/ and windows/assets/, and the Swift type that holds the same text.
SHARED_JSON = {"rewrite-presets": "RewritePresetsData", "translate-tone": "TranslateToneData"}

UNESCAPE = {"n": "\n", "r": "\r", "t": "\t", '"': '"', "\\": "\\"}


def parse_strings(text: str) -> dict:
    """Parse Apple UTF-8 .strings files without requiring macOS plutil."""
    # Strip /* ... */ and // ... comments outside string literals.
    i, n = 0, len(text)
    tokens = []
    while i < n:
        ch = text[i]
        if ch.isspace():
            i += 1
        elif ch == "/" and i + 1 < n and text[i + 1] == "*":
            end = text.find("*/", i + 2)
            if end == -1:
                raise ValueError("Unterminated block comment in .strings")
            i = end + 2
        elif ch == "/" and i + 1 < n and text[i + 1] == "/":
            end = text.find("\n", i + 2)
            i = n if end == -1 else end + 1
        elif ch == '"':
            i += 1
            buf = []
            while i < n:
                c = text[i]
                if c == "\\" and i + 1 < n:
                    nxt = text[i + 1]
                    if nxt in UNESCAPE:
                        buf.append(UNESCAPE[nxt])
                        i += 2
                    elif nxt in ("U", "u") and i + 5 < n and re.fullmatch(r"[0-9a-fA-F]{4}", text[i + 2 : i + 6]):
                        buf.append(chr(int(text[i + 2 : i + 6], 16)))
                        i += 6
                    else:
                        buf.append(nxt)
                        i += 2
                elif c == '"':
                    i += 1
                    break
                else:
                    buf.append(c)
                    i += 1
            tokens.append("".join(buf))
        elif ch in ("=", ";"):
            tokens.append(ch)
            i += 1
        else:
            raise ValueError(f"Unexpected char {ch!r} at offset {i}")

    result = {}
    idx = 0
    while idx < len(tokens):
        if idx + 3 >= len(tokens) or tokens[idx + 1] != "=" or tokens[idx + 3] != ";":
            raise ValueError(f"Malformed entry near token {tokens[idx:idx+4]!r}")
        result[tokens[idx]] = tokens[idx + 2]
        idx += 4
    return result


def load_strings(path: Path) -> dict:
    raw = path.read_text(encoding="utf-8")
    parsed = parse_strings(raw)
    if shutil.which("plutil"):
        proc = subprocess.run(
            ["plutil", "-convert", "json", "-o", "-", str(path)],
            check=True,
            capture_output=True,
            text=True,
        )
        ref = json.loads(proc.stdout)
        if parsed != ref:
            diff_keys = sorted(set(parsed) ^ set(ref) | {k for k in parsed if parsed.get(k) != ref.get(k)})
            raise AssertionError(f"Parser mismatch vs plutil on {path.name}: {diff_keys[:5]}")
    return dict(sorted(parsed.items()))


def build_ico_from_pngs(png_by_size: dict, out_ico: Path) -> None:
    """Write a standard PNG-compressed multi-resolution Windows .ico file."""
    sizes = sorted(png_by_size.keys())
    header = struct.pack("<HHH", 0, 1, len(sizes))
    entries = []
    blobs = []
    offset = 6 + 16 * len(sizes)
    for size in sizes:
        data = png_by_size[size]
        w_byte = 0 if size >= 256 else size
        h_byte = 0 if size >= 256 else size
        entries.append(struct.pack("<BBBBHHII", w_byte, h_byte, 0, 0, 1, 32, len(data), offset))
        blobs.append(data)
        offset += len(data)
    out_ico.write_bytes(header + b"".join(entries) + b"".join(blobs))


def resize_png(src: Path, size: int, dst: Path) -> None:
    if shutil.which("sips"):
        subprocess.run(["sips", "-z", str(size), str(size), str(src), "--out", str(dst)],
                       check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        return
    try:
        from PIL import Image
        with Image.open(src) as im:
            im.convert("RGBA").resize((size, size), Image.Resampling.LANCZOS).save(dst, "PNG")
        return
    except ImportError:
        pass
    raise RuntimeError("Neither macOS sips nor Python Pillow is available to resize icons.")


def icon_sources() -> dict:
    # Windows uses a free-standing phoenix. The small artwork has thicker voice bars.
    return {32: ICON_OUT / "tray-32.png", 256: ICON_OUT / "icon-256.png"}


def sync_icons() -> None:
    sources = icon_sources()
    pngs = {size: src.read_bytes() for size, src in sources.items()}
    with tempfile.TemporaryDirectory() as tmp:
        for size in ICON_SIZES:
            if size in pngs:
                continue
            output = Path(tmp) / f"icon_{size}.png"
            resize_png(sources[32 if size < 32 else 256], size, output)
            pngs[size] = output.read_bytes()
    build_ico_from_pngs(pngs, ICON_OUT / "qingyu.ico")
    print(f"Synced icons -> {ICON_OUT}")


def check_icons() -> None:
    """Check all layers and the two original PNGs without needing an image library."""
    data = (ICON_OUT / "qingyu.ico").read_bytes()
    if data[:6] != struct.pack("<HHH", 0, 1, len(ICON_SIZES)):
        raise ValueError("invalid ICO directory")
    sources = icon_sources()
    for i, size in enumerate(ICON_SIZES):
        w, h, _, _, _, _, length, start = struct.unpack_from("<BBBBHHII", data, 6 + 16 * i)
        png = data[start:start + length]
        if ((w or 256, h or 256) != (size, size) or len(png) != length
                or not png.startswith(b"\x89PNG\r\n\x1a\n")
                or png[16:24] != struct.pack(">II", size, size)):
            raise ValueError(f"invalid {size}px ICO layer")
        if size in sources and png != sources[size].read_bytes():
            raise ValueError(f"ICO does not match {sources[size].name}")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true", help="Verify shared assets and Windows icons")
    parser.add_argument("--skip-icons", action="store_true", help="Skip regenerating .ico")
    args = parser.parse_args()

    I18N_OUT.mkdir(parents=True, exist_ok=True)
    for lang in ("en", "ja"):
        src = RESOURCES / f"{lang}.lproj" / "Localizable.strings"
        dst = I18N_OUT / f"{lang}.json"
        table = load_strings(src)
        rendered = json.dumps(table, ensure_ascii=False, indent=2) + "\n"
        if args.check:
            if not dst.is_file() or dst.read_text(encoding="utf-8") != rendered:
                print(f"OUT OF SYNC: {dst} does not match {src}", file=sys.stderr)
                return 1
            print(f"OK: {dst.name} ({len(table)} entries)")
        else:
            dst.write_text(rendered, encoding="utf-8")
            print(f"Wrote {dst} ({len(table)} entries)")

    for name, swift_type in SHARED_JSON.items():
        src = ROOT / "shared" / f"{name}.json"
        if not src.is_file():
            print(f"MISSING SOURCE: {src}", file=sys.stderr)
            return 1
        rendered = json.dumps(json.loads(src.read_text(encoding="utf-8")), ensure_ascii=False, indent=2) + "\n"
        swift = (
            f"// Generated from shared/{name}.json via windows/scripts/sync-assets.py.\n"
            "// Do not edit by hand.\n"
            "import Foundation\n\n"
            f"enum {swift_type} {{\n"
            '    static let json = #"""\n' + rendered + '"""#\n'
            "}\n"
        )
        for dst, text in ((ROOT / "windows" / "assets" / f"{name}.json", rendered),
                          (ROOT / "Sources" / "QingYuCore" / f"{swift_type}.swift", swift)):
            if not args.check:
                dst.write_text(text, encoding="utf-8")
                print(f"Wrote {dst}")
            elif not dst.is_file() or dst.read_text(encoding="utf-8") != text:
                print(f"OUT OF SYNC: {dst} does not match {src}", file=sys.stderr)
                return 1
        if args.check:
            print(f"OK: {name} synced")

    if args.check:
        try:
            check_icons()
        except (OSError, ValueError, struct.error) as error:
            print(f"ICON ERROR: {error}", file=sys.stderr)
            return 1
        print("OK: Windows ICO layers match tray and app artwork")
        return 0

    if not args.skip_icons:
        sync_icons()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
