#!/usr/bin/env bash
# Refresh all GitHub and website images using only the packaged app's demo data.
# Usage: scripts/render-readme.sh [path/to/QingYu.app]
# Needs Pillow (PYTHON selects the interpreter) and the Windows app, which renders its own
# window on macOS: (cd windows && cargo build -p qingyu-app).
set -euo pipefail
cd "$(dirname "$0")/.."
app="${1:-dist/QingYu.app}/Contents/MacOS/QingYuApp"
win="${QINGYU_WINDOWS:-windows/target/debug/QingYu}"
python="${PYTHON:-python3}"
test -x "$app" || { echo "Build QingYu.app first with ./scripts/build-app.sh release" >&2; exit 1; }
test -x "$win" || { echo "Build the Windows app first: (cd windows && cargo build -p qingyu-app)" >&2; exit 1; }
"$python" -c 'from PIL import features; assert features.check("webp")' \
    || { echo "Set PYTHON to a Python with Pillow" >&2; exit 1; }
# An older app would ignore this option and start normally.
grep -aq -- --render-homepage "$app" || { echo "Rebuild QingYu.app from this checkout" >&2; exit 1; }
mkdir -p .build
out="$(mktemp -d "$PWD/.build/readme.XXXXXXXX")"
trap 'rm -rf "$out"' EXIT
mkdir -p "$out/assets/home" "$out/assets/pages" "$out/assets/window"

# One language after the other at low priority, so that the computer stays usable meanwhile.
for lang in en zh-Hans ja; do
    dir="$out/$lang"
    suffix="-$lang"
    if [[ $lang == zh-Hans ]]; then suffix=""; fi
    mkdir -p "$dir/home"
    nice "$win" --render-previews "$dir/win" --language "$lang"
    nice "$win" --render-previews "$dir/win-dark" --language "$lang" --dark
    cp "$dir/win/theme.png" "$dir/home/windows.png"
    cp "$dir/win-dark/theme.png" "$dir/home/windows-dark.png"
    nice "$app" --render-homepage "$dir/home" --language "$lang"
    rm "$dir/home/windows.png" "$dir/home/windows-dark.png"
    nice "$python" - "$dir/home" "$out/assets" "$suffix" <<'PY'
import sys
from pathlib import Path
from PIL import Image, ImageDraw
source, target, suffix = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]


def fit(image, width):
    return image if image.width <= width else image.resize((width, round(image.height * width / image.width)), Image.LANCZOS)


def window(image, dark):
    """Rounded, with a thin edge, or it would melt into a page of the same colour."""
    size, scale = image.size, 4
    mask, edge = Image.new("L", (size[0] * scale // 2, size[1] * scale // 2)), Image.new("L", (size[0] * scale // 2, size[1] * scale // 2))
    box = (0, 0, mask.width - 1, mask.height - 1)
    ImageDraw.Draw(mask).rounded_rectangle(box, 40, fill=255)
    ImageDraw.Draw(edge).rounded_rectangle(box, 40, outline=70 if dark else 40, width=4)
    image = image.convert("RGBA")
    image.paste((255, 255, 255) if dark else (43, 38, 54), (0, 0), edge.resize(size, Image.LANCZOS))
    image.putalpha(mask.resize(size, Image.LANCZOS))
    return image


# Link previews need a PNG.
social = source / "social.png"
fit(Image.open(social).convert("RGB"), 1280).save(target / f"hero-banner{suffix}.png", optimize=True)
social.unlink()
for path in sorted(source.glob("*.png")):
    Image.open(path).save(target / "home" / f"{path.stem}{suffix}.webp", quality=90, method=6, exact=False)
for path in sorted(source.glob("pages/*.png")):
    window(fit(Image.open(path), 1600), path.stem.endswith("-dark")).save(target / "pages" / f"{path.stem}{suffix}.webp", quality=88, method=6)
for path in sorted(source.glob("tints/*.png")):
    window(fit(Image.open(path), 1600), path.stem.endswith("-dark")).save(target / "window" / f"{path.stem}{suffix}.webp", quality=82, method=6)
for folder in sorted(source.glob("live*")):
    frames = [fit(Image.open(path).convert("RGBA"), 1600) for path in sorted(folder.glob("*.png"))]
    # The last frames turn into the first one, so the loop has no jump.
    blend = 5
    for i in range(blend):
        frames[i - blend] = Image.blend(frames[i - blend], frames[0], (i + 1) / (blend + 1))
    frames[0].save(target / "home" / f"{folder.name}{suffix}.webp", save_all=True, append_images=frames[1:],
                   duration=1000 // 15, loop=0, quality=75, method=4, alpha_quality=80)
PY
done
mkdir -p docs/assets/home docs/assets/pages docs/assets/site/window
cp "$out/assets/home/"*.webp docs/assets/home/
cp "$out/assets/pages/"*.webp docs/assets/pages/
cp "$out/assets/window/"*.webp docs/assets/site/window/
cp "$out/assets/"*.png docs/assets/
