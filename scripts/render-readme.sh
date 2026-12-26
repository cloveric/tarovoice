#!/usr/bin/env bash
# Refresh all GitHub and website screenshots using only the packaged app's demo data.
# Usage: scripts/render-readme.sh [--home-only] [path/to/QingYu.app]
# The homepage images also need Pillow (PYTHON selects the interpreter) and the Windows app,
# which renders its own window on macOS: (cd windows && cargo build -p qingyu-app).
set -euo pipefail
cd "$(dirname "$0")/.."
home_only=false
if [[ "${1:-}" == --home-only ]]; then home_only=true; shift; fi
app="${1:-dist/QingYu.app}/Contents/MacOS/QingYuApp"
win="${QINGYU_WINDOWS:-windows/target/debug/QingYu}"
python="${PYTHON:-python3}"
test -x "$app" || { echo "Build QingYu.app first with ./scripts/build-app.sh release" >&2; exit 1; }
test -x "$win" || { echo "Build the Windows app first: (cd windows && cargo build -p qingyu-app)" >&2; exit 1; }
"$python" -c 'from PIL import features; assert features.check("webp")' \
    || { echo "Set PYTHON to a Python with Pillow" >&2; exit 1; }
# An older app would ignore this option and start normally.
grep -aq -- --render-homepage "$app" || { echo "Rebuild QingYu.app from this checkout" >&2; exit 1; }
mkdir -p .build docs/assets/home
out="$(mktemp -d "$PWD/.build/readme.XXXXXXXX")"
trap 'rm -rf "$out"' EXIT
mkdir -p "$out/assets/home"
render() {
    local lang="$1" dir suffix name
    dir="$out/$lang"
    suffix="-$lang"
    if [[ $lang == zh-Hans ]]; then suffix=""; fi

    mkdir -p "$dir/home"
    "$win" --render-previews "$dir/win" --language "$lang"
    "$win" --render-previews "$dir/win-dark" --language "$lang" --dark
    cp "$dir/win/engines_polish.png" "$dir/home/windows.png"
    cp "$dir/win-dark/engines_polish.png" "$dir/home/windows-dark.png"
    "$app" --render-homepage "$dir/home" --language "$lang"
    rm "$dir/home/windows.png" "$dir/home/windows-dark.png"
    "$python" - "$dir/home" "$out/assets/home" "$suffix" <<'PY'
import sys
from pathlib import Path
from PIL import Image
source, target, suffix = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
for path in sorted(source.glob("*.png")):
    Image.open(path).save(target / f"{path.stem}{suffix}.webp", quality=90, method=6, exact=False)
PY
    if $home_only; then return; fi

    "$app" --render-previews "$dir" --language "$lang" --only panels-light,panels-dark,edit,engines-xasr,v03-home-light,v03-lexicon-light,v03-engines-light,v03-hud-light,v03-hud-dark,welcome-local,lexicon-learning,shortcuts-added,small-theme
    cp "$dir/home/hero-banner.png" "$out/assets/hero-banner$suffix.png"
    for name in panels-light panels-dark edit engines-xasr; do
        cp "$dir/$name.png" "$out/assets/$name$suffix.png"
    done
    for name in home-light lexicon-light engines-light hud-light hud-dark; do
        cp "$dir/v03-$name.png" "$out/assets/$name$suffix.png"
    done
    cp "$dir/welcome-local.png" "$out/assets/onboarding-light$suffix.png"
    cp "$dir/lexicon-learning.png" "$out/assets/learning$suffix.png"
    cp "$dir/small-theme.png" "$out/assets/theme$suffix.png"
    # The page without the sidebar.
    "$python" -c 'import sys; from PIL import Image; Image.open(sys.argv[1]).crop((492, 20, 2432, 1204)).save(sys.argv[2])' \
        "$dir/shortcuts-added.png" "$out/assets/shortcuts$suffix.png"
}
jobs=()
for lang in en zh-Hans ja; do render "$lang" & jobs+=($!); done
for job in "${jobs[@]}"; do wait "$job"; done
cp "$out/assets/home/"*.webp docs/assets/home/
if ! $home_only; then cp "$out/assets/"*.png docs/assets/; fi
