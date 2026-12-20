#!/bin/sh
# Downloads the official Stockfish release for this machine and puts it next to
# the debug and release builds, where the application looks for it. Needs the
# GitHub CLI, signed in. Run it again after `cargo clean`.
set -eu
cd "$(dirname "$0")/.."

# Keep in step with the version CI tests against (.github/workflows/ci.yml).
tag=sf_19

case "$(uname -m)" in
    x86_64 | amd64) arch=x86-64 ;;
    arm64 | aarch64) arch=arm64 ;;
    *) echo "unsupported processor: $(uname -m)" >&2; exit 1 ;;
esac

suffix=
ext=tar.gz
case "$(uname -s)" in
    Linux) name=stockfish-linux-$arch-universal ;;
    Darwin) name=stockfish-macos-universal ;;
    MINGW* | MSYS* | CYGWIN*)
        name=stockfish-windows-$arch-universal
        suffix=.exe
        ext=zip
        ;;
    *) echo "unsupported system: $(uname -s)" >&2; exit 1 ;;
esac

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT

echo "Downloading Stockfish ($tag, $name)..."
gh release download "$tag" -R official-stockfish/Stockfish -p "$name.$ext" -D "$dir"
if [ "$ext" = zip ]; then
    7z x -y "$dir/$name.$ext" -o"$dir" > /dev/null
else
    tar -xzf "$dir/$name.$ext" -C "$dir"
fi

for profile in debug release; do
    out=${CARGO_TARGET_DIR:-target}/$profile
    mkdir -p "$out"
    cp "$dir/stockfish/$name$suffix" "$out/stockfish$suffix"
    chmod +x "$out/stockfish$suffix"
    echo "Installed $out/stockfish$suffix"
done
