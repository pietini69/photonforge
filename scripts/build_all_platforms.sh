#!/usr/bin/env bash
set -euo pipefail

# PhotonForge v2 All-Platforms Packaging Script (macOS, Windows, Linux)
PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$PROJECT_DIR"

VERSION=$(grep '^version =' Cargo.toml | head -n1 | cut -d '"' -f 2)
DIST_DIR="$PROJECT_DIR/dist"
mkdir -p "$DIST_DIR"

echo "=========================================="
echo " Building PhotonForge v2 (v${VERSION}) for all platforms"
echo " (macOS Universal 2, Windows x64, Linux x86_64)"
echo "=========================================="

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"

# 1. macOS Universal
echo "==> 1/3 Building macOS Universal..."
./scripts/build_dmg.sh universal
if [ -f "$DIST_DIR/PhotonForge-${VERSION}-universal.dmg" ]; then
    cp "$DIST_DIR/PhotonForge-${VERSION}-universal.dmg" "$DIST_DIR/PhotonForge-v2-${VERSION}-universal.dmg"
    cp "$DIST_DIR/PhotonForge-${VERSION}-macos-universal.zip" "$DIST_DIR/PhotonForge-v2-${VERSION}-macos-universal.zip"
fi

# 2. Windows x86_64
echo "==> 2/3 Building Windows x86_64..."
cargo xwin build --release --target x86_64-pc-windows-msvc
mkdir -p "$DIST_DIR/win_tmp"
cp "$PROJECT_DIR/target/x86_64-pc-windows-msvc/release/photon_forge_v2.exe" "$DIST_DIR/win_tmp/"
cat << EOF > "$DIST_DIR/win_tmp/README.txt"
PhotonForge v2 (v${VERSION}) for Windows (x86_64)
=================================================

Next-Generation Astrophotography, Smart Telescope Control and Realistic Celestial Planetarium.

Features:
- ZWO Seestar S50 / S30 / DwarfLab / ASCOM Alpaca direct control
- Real-time CAD Planetarium & 70+ Deep Sky Objects
- Image Processing Studio: PixInsight XISF & FITS support, Auto-STF, ABE, SCNR, Stacking

Requirements:
- Windows 10 / 11 (64-bit)
- OpenGL 3.3+ / DirectX compatible GPU

Running:
- Double-click photon_forge_v2.exe to launch.
- Standalone portable binary, no installation required.
EOF
(cd "$DIST_DIR/win_tmp" && zip -r "../PhotonForge-v2-${VERSION}-windows-x64.zip" photon_forge_v2.exe README.txt)
rm -rf "$DIST_DIR/win_tmp"

# 3. Linux x86_64
echo "==> 3/3 Building Linux x86_64..."
cargo zigbuild --release --target x86_64-unknown-linux-gnu
mkdir -p "$DIST_DIR/linux_tmp"
cp "$PROJECT_DIR/target/x86_64-unknown-linux-gnu/release/photon_forge_v2" "$DIST_DIR/linux_tmp/"
chmod +x "$DIST_DIR/linux_tmp/photon_forge_v2"
cp "$PROJECT_DIR/assets/icon_256.png" "$DIST_DIR/linux_tmp/photonforge.png"
cat << EOF > "$DIST_DIR/linux_tmp/photonforge.desktop"
[Desktop Entry]
Name=PhotonForge v2
Comment=Next-Generation Astrophotography, Smart Telescope Control and Planetarium
Exec=photon_forge_v2
Icon=photonforge
Terminal=false
Type=Application
Categories=Graphics;Photography;Science;Astronomy;
EOF
cat << EOF > "$DIST_DIR/linux_tmp/README.txt"
PhotonForge v2 (v${VERSION}) for Linux (x86_64)
===============================================

Next-Generation Astrophotography, Smart Telescope Control and Planetarium.

Requirements:
- Linux 64-bit (glibc 2.31+; compatible with Ubuntu 20.04+, Debian 11+, Fedora, Arch)
- Wayland or X11 desktop environment
- OpenGL 3.3+ support (Mesa / proprietary drivers)

Running:
- Make executable: chmod +x photon_forge_v2
- Launch: ./photon_forge_v2
EOF
tar -czvf "$DIST_DIR/PhotonForge-v2-${VERSION}-linux-x86_64.tar.gz" -C "$DIST_DIR/linux_tmp" photon_forge_v2 photonforge.png photonforge.desktop README.txt
rm -rf "$DIST_DIR/linux_tmp"

echo "=========================================="
echo " Packaging complete for macOS, Windows and Linux!"
echo " Assets in $DIST_DIR:"
ls -lh "$DIST_DIR"/PhotonForge*
echo "=========================================="
