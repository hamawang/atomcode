#!/bin/sh
# AtomCode installer — curl | sh
#
#   curl -fsSL https://atomgit.com/atomgit_atomcode/atomcode-release/raw/main/install.sh | sh
#
# Env overrides:
#   ATOMCODE_VERSION   release tag to install (default: v4.15.1)
#   ATOMCODE_PREFIX    install dir (default: /usr/local/bin, falls back to ~/.local/bin)
#   ATOMCODE_BINONLY   set to 1 to skip source build fallback
set -eu

VERSION="${ATOMCODE_VERSION:-v4.18.1}"
REPO_BASE="https://atomgit.com/atomgit_atomcode/atomcode-release/releases/download"
BINONLY="${ATOMCODE_BINONLY:-}"

# --- detect platform ---
uname_s=$(uname -s)
uname_m=$(uname -m)

case "$uname_s" in
    Darwin)  os="darwin" ;;
    Linux)
        os="linux"
        # Detect HarmonyOS Desktop — /etc/os-release 里有 harmony/hwaohm/huawei 等标识
        if [ "$uname_m" = "aarch64" ] || [ "$uname_m" = "arm64" ]; then
            if grep -qiE "ID=harmony|harmonyos|openharmony|hwaohm" /etc/os-release 2>/dev/null || \
               [ -f /etc/harmonyos-release ] 2>/dev/null; then
                os="ohos"
            fi
        fi
        ;;
    *)
        echo "Unsupported OS: $uname_s (Windows users: download the zip from the release page)"
        exit 1
        ;;
esac

case "$uname_m" in
    arm64|aarch64) arch="arm64" ;;
    x86_64|amd64)  arch="x64"   ;;
    *) echo "Unsupported arch: $uname_m"; exit 1 ;;
esac

BIN_NAME="atomcode-${VERSION}-${os}-${arch}"
URL="${REPO_BASE}/${VERSION}/${BIN_NAME}"

# --- pick install dir ---
if [ -n "${ATOMCODE_PREFIX:-}" ]; then
    PREFIX="$ATOMCODE_PREFIX"
elif [ -w /usr/local/bin ] 2>/dev/null; then
    PREFIX="/usr/local/bin"
elif [ "$(id -u)" -eq 0 ]; then
    PREFIX="/usr/local/bin"
else
    PREFIX="$HOME/.local/bin"
fi
mkdir -p "$PREFIX"

# --- try download, fall back to source build ---
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
DEST="$TMP/atomcode"
DOWNLOADED=""

try_download() {
    echo "==> Downloading $BIN_NAME"
    echo "    from $URL"
    if command -v curl >/dev/null 2>&1; then
        if curl -fL --progress-bar -o "$DEST" "$URL" 2>&1; then
            DOWNLOADED=1
        fi
    elif command -v wget >/dev/null 2>&1; then
        if wget --show-progress -O "$DEST" "$URL" 2>/dev/null; then
            DOWNLOADED=1
        fi
    else
        echo "Error: need curl or wget."
        return 1
    fi
}

# Attempt download
if [ -z "$BINONLY" ]; then
    try_download
fi

# Verify binary or fall back to source
if [ -n "$DOWNLOADED" ]; then
    # Sanity check: must be a real binary, not an HTML 404 page
    if head -c 4 "$DEST" | grep -q "<" 2>/dev/null; then
        echo "==> Binary not available for $os-$arch, falling back to source build..."
        DOWNLOADED=""
    fi
fi

if [ -z "$DOWNLOADED" ]; then
    # --- source build fallback ---
    echo "==> Building AtomCode from source (requires Rust toolchain)..."

    if ! command -v cargo >/dev/null 2>&1; then
        echo ""
        echo "Rust toolchain not found."
        if [ "$uname_s" = "Linux" ] && [ "$arch" = "arm64" ]; then
            echo "For HarmonyOS PC, install Rust via:"
            echo "  /bin/sh -c \"\$(curl -fsSL https://gitcode.com/OpenHarmonyPCDeveloper/rust/releases/download/v1.89.0/install.sh)\""
        fi
        echo "Or install Rust via: https://rustup.rs"
        exit 1
    fi

    SOURCE_DIR="$TMP/atomcode-src"
    git clone --depth=1 --branch "$VERSION" https://atomgit.com/atomgit_atomcode/atomcode.git "$SOURCE_DIR" 2>/dev/null || {
        # Tag may not exist as git tag, try master/main
        git clone --depth=1 https://atomgit.com/atomgit_atomcode/atomcode.git "$SOURCE_DIR"
    }

    cd "$SOURCE_DIR"

    # ARM64 on Linux: try oh-clang (HarmonyOS toolchain) if standard gcc fails
    if [ "$os" = "linux" ] && [ "$arch" = "arm64" ]; then
        CARGO_TARGET="aarch64-unknown-linux-gnu"
        if command -v aarch64-linux-gnu-gcc >/dev/null 2>&1; then
            export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc
        elif [ -f /opt/ohos/clang-arm64/bin/aarch64-linux-ohos-gcc ]; then
            export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=/opt/ohos/clang-arm64/bin/aarch64-linux-ohos-gcc
        fi
    fi

    cargo build --release
    cp target/release/atomcode "$DEST"
fi

chmod +x "$DEST"

# --- install ---
TARGET="$PREFIX/atomcode"
if [ -e "$TARGET" ] && [ ! -w "$TARGET" ]; then
    echo "==> Installing to $TARGET (sudo required)"
    sudo mv "$DEST" "$TARGET"
elif [ ! -w "$PREFIX" ]; then
    echo "==> Installing to $TARGET (sudo required)"
    sudo mv "$DEST" "$TARGET"
else
    echo "==> Installing to $TARGET"
    mv "$DEST" "$TARGET"
fi

# --- done ---
echo ""
echo "Installed: $TARGET"
"$TARGET" --version 2>/dev/null || true

case ":$PATH:" in
    *":$PREFIX:"*) ;;
    *)
        # Auto-append PATH export to shell rc file
        LINE="export PATH=\"$PREFIX:\$PATH\""
        RC=""
        if [ -n "${ZSH_VERSION:-}" ] || [ "$(basename "${SHELL:-}")" = "zsh" ]; then
            RC="$HOME/.zshrc"
        elif [ -n "${BASH_VERSION:-}" ] || [ "$(basename "${SHELL:-}")" = "bash" ]; then
            RC="$HOME/.bashrc"
        fi

        if [ -n "$RC" ]; then
            if [ -f "$RC" ] && grep -qF "$PREFIX" "$RC" 2>/dev/null; then
                # Already present, skip
                :
            else
                echo "" >> "$RC"
                echo "# Added by AtomCode installer" >> "$RC"
                echo "$LINE" >> "$RC"
                echo ""
                echo "Added $PREFIX to PATH in $RC"
            fi
            echo ""
            echo "To start using atomcode right now, run:"
            echo ""
            echo "    source $RC"
            echo ""
        else
            echo ""
            echo "Note: $PREFIX is not in your PATH. Add this line to your shell rc:"
            echo "    $LINE"
        fi
        ;;
esac
