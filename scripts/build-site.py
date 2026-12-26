#!/usr/bin/env python3
"""Writes the website, docs/**/index.html, from scripts/site/page.html and scripts/site/words.json.

Run it after changing either of them, or the version that README.md offers for download. `--check` only says whether they are up to date.
`--fonts DIR` cuts the letters the pages use out of the Noto and Source fonts in DIR (needs fontTools and brotli).
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DOCS = ROOT / "docs"
SITE = "https://cloveric.github.io/tarovoice/"
REPO = "https://github.com/cloveric/tarovoice"
PEARLS = ["dawn", "sea", "jade", "peach", "violet", "amber", "moon", "smoke"]
# language, folder, end of picture names, TaroBird's own page
PAGES = [("zh-CN", "zh-CN/", "", "zh/"), ("en", "", "-en", ""), ("ja", "ja/", "-ja", "ja/")]
NAMES = {"zh-CN": "中文", "en": "English", "ja": "日本語"}


def load() -> tuple[str, dict]:
    here = ROOT / "scripts/site"
    return (here / "page.html").read_text(encoding="utf-8"), json.loads((here / "words.json").read_text(encoding="utf-8"))


def pages() -> dict[Path, str]:
    template, words = load()
    # The release that README.md offers for download, so that both always name the same one.
    version = re.search(r"releases/download/v([\d.]+)/", (ROOT / "README.md").read_text(encoding="utf-8")).group(1)
    files = f"{REPO}/releases/download/v{version}"
    done = {}
    for i, (lang, path, end, bird) in enumerate(PAGES):
        up = "../" if path else ""
        said = {name: value[i] for name, value in words.items()} | {
            "lang": lang, "short": lang[:2], "path": path, "up": up, "-lang": end, "site": SITE, "repo": REPO, "bird": bird,
            "version": version, "dmg": f"{files}/QingYu-v{version}-arm64.dmg", "exe": f"{files}/QingYu-v{version}-win-x64-setup.exe",
            "zip": f"{files}/QingYu-v{version}-win-x64.zip", "sums": f"{files}/SHA256SUMS.txt",
            "notes": f"{REPO}/releases/tag/v{version}", "guide": f"{REPO}/blob/main/docs/LOCAL_ASR.md",
            "alt": '<i class="on-mac">⌥</i><i class="on-win">Alt</i>',
            "languages": "\n    ".join(f'<a href="{up or "./"}{to}" lang="{other}" hreflang="{other}">{NAMES[other]}</a>'
                                       for other, to, _, _ in PAGES if other != lang),
        }
        said["pearls"] = "\n      ".join(
            f'<button type="button" value="{pearl}" aria-pressed="{str(pearl == "dawn").lower()}">'
            f'<picture><source media="(prefers-color-scheme: dark)" srcset="{up}assets/site/pearl/{pearl}-dark.webp">'
            f'<img src="{up}assets/site/pearl/{pearl}.webp" width="192" height="224" alt=""></picture>{said["pearl." + pearl]}</button>' for pearl in PEARLS)
        text = template
        while "{{" in text:
            text = re.sub(r"\{\{([\w.-]+)\}\}", lambda found: said[found[1]], text)
        done[DOCS / path / "index.html"] = text
    return done


def cut_fonts(source: Path) -> None:
    from fontTools.subset import Options, Subsetter
    from fontTools.ttLib import TTFont
    from fontTools.varLib.instancer import instantiateVariableFont

    _, words = load()
    fonts = {"zh": ("NotoSansSC", "NotoSerifSC"), "en": ("SourceSans3", "SourceSerif4"), "ja": ("NotoSansJP", "NotoSerifJP")}
    used = {}
    for key, value in words.items():
        for i, (lang, *_) in enumerate(PAGES):
            if key in ("written.keys.translate", "written.keys.both"):
                lang = words["keys.translate.lang"][i]
            used.setdefault((key.split(".")[0], lang[:2]), set()).update(re.sub(r"<[^>]*>", "", value[i]))
    for lang, names in fonts.items():
        for voice, name, weight in zip(("spoken", "written"), names, (300, 500)):
            letters = used[voice, lang]
            font = TTFont(source / f"{name}.ttf")
            axes = {"wght": weight} | ({"opsz": 40} if "opsz" in {axis.axisTag for axis in font["fvar"].axes} else {})
            font = instantiateVariableFont(font, axes)
            options = Options(flavor="woff2", layout_features=["kern", "liga", "palt", "halt", "locl", "ccmp", "mark"], name_IDs=[0, 1, 2, 3, 4, 5, 6, 13, 14])
            cutter = Subsetter(options)
            cutter.populate(unicodes={ord(c) for c in letters} | set(range(0x20, 0x7F)))
            cutter.subset(font)
            # The licence keeps the name "Source" for the originals.
            for record in font["name"].names:
                if record.nameID in (1, 3, 4, 6):
                    record.string = f"TaroVoice-{voice}-{lang}"
            font.flavor = "woff2"
            to = DOCS / f"assets/site/{voice}-{lang}.woff2"
            font.save(to)
            print(to.name, len(letters), to.stat().st_size)


def main() -> int:
    if "--fonts" in sys.argv:
        cut_fonts(Path(sys.argv[sys.argv.index("--fonts") + 1]))
    old = []
    for to, text in pages().items():
        if not to.exists() or to.read_text(encoding="utf-8") != text:
            old.append(str(to.relative_to(ROOT)))
            if "--check" not in sys.argv:
                to.parent.mkdir(parents=True, exist_ok=True)
                to.write_text(text, encoding="utf-8")
    if "--check" in sys.argv and old:
        print("Out of date, run scripts/build-site.py:", ", ".join(old))
        return 1
    print("OK" if not old else "Wrote " + ", ".join(old))
    return 0


if __name__ == "__main__":
    sys.exit(main())
