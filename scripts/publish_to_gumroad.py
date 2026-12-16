#!/usr/bin/env python3
"""
publish_to_gumroad.py
Creates or updates the official PhotonForge v2.1.0 multi-platform product on Gumroad with:
- macOS Universal 2 (.dmg)
- Windows x64 (.zip)
- Linux x86_64 (.tar.gz)
- Cover image & 1000x1000 square thumbnail
"""

import os
import sys
import json
import datetime
import subprocess
import argparse

PROJECT_DIR = "/Volumes/Dataa/Ohjelmointi/ProjektitRust/photon_forge_v2"
DIST_DIR = os.path.join(PROJECT_DIR, "dist")
ASSETS_DIR = os.path.join(DIST_DIR, "gumroad_assets")
TRACKER_FILE = "/Volumes/Dataa/EtsyTuotteet/gumroad_published.json"

VERSION = "2.1.0"
PRODUCT_NAME = "PhotonForge v2 – Next-Generation Astrophotography, Smart Telescope Control & Planetarium (macOS, Windows, Linux)"
CUSTOM_PERMALINK = "photonforge"
CURRENCY = "eur"
PRICE = "0"  # Pay What You Want (0€+)
SUGGESTED_PRICE = "5"  # Coffee-cup suggested price (5€)

TAGS = [
    "astrophotography",
    "seestar",
    "zwo seestar",
    "dwarf 3",
    "dwarflab",
    "smart telescope",
    "ascom",
    "fits",
    "xisf",
    "image stacking",
    "drizzle",
    "astronomy",
    "planetarium",
    "macos",
    "windows",
    "linux"
]

SUMMARY = "Next-Generation 32-bit astrophotography processing with Seti Astro Cosmic Clarity AI & SyQon AI bridges, 2x/3x/4x Super-Resolution Drizzle stacking, direct Smart Telescope control (ZWO Seestar, DwarfLab, ASCOM Alpaca), and interactive CAD Planetarium for macOS, Windows and Linux."

DESCRIPTION_HTML = f"""
<h2>🔭 Meet PhotonForge v{VERSION}: Next-Generation Astrophotography &amp; Smart Telescope Suite</h2>
<p>
<strong>PhotonForge v2</strong> is a completely reimagined, ultra-high-performance 32-bit astrophotography processing studio, interactive CAD planetarium, and direct <strong>Smart Telescope &amp; Mount</strong> desktop command station written in 100% native <strong>Rust</strong>. Built for deep-sky astrophotographers, visual astronomers, and smart telescope owners (ZWO Seestar, DwarfLab, ASCOM Alpaca), PhotonForge v2 brings pro-grade processing, realistic sky simulation, and autonomous sequencing into one cohesive, beautiful application — with <strong>no subscriptions and no bloat</strong>.
</p>
<p>
<strong>Free / Pay What You Want (0 €+):</strong> Download and use PhotonForge completely free, or support independent development with the price of a cup of coffee (3 € – 5 €)!<br>
<strong>All 3 Desktop Platforms Included:</strong> macOS (Universal 2 for Apple Silicon &amp; Intel), Windows 10/11 (64-bit), and Linux (x86_64).
</p>

<hr>

<h3>⚡ What’s New in PhotonForge v{VERSION}</h3>
<ul>
  <li><strong>💫 Seti Astro Cosmic Clarity AI Bridge:</strong> Seamless external CLI integration for user-installed <a href="https://www.setiastro.com">Seti Astro Cosmic Clarity Suite</a> — run <strong>Sharpen AI</strong> (stellar &amp; non-stellar PSF), <strong>Denoise AI</strong>, <strong>Super-Resolution (2x/3x/4x)</strong>, <strong>DarkStar</strong> (starless + stars-only separation), and <strong>Satellite Trail Removal</strong> directly inside PhotonForge with live progress &amp; GPU/MPS acceleration. <em>(Requires your own Cosmic Clarity installation from setiastro.com; no third-party binaries or model weights are bundled.)</em></li>
  <li><strong>✨ Complete UI Glyph &amp; Status Bar Polish:</strong> Eliminated all missing-glyph boxes (<code>□</code>) across the interface with proper font fallback and clean status bar layout on all screen widths.</li>
  <li><strong>🔍 2x, 3x &amp; 4x Super-Resolution Drizzle Stacking:</strong> Reconstruct fine stellar detail, rounder stars, and higher resolution from sub-pixel dithered frames with sub-pixel bilinear interpolation and dynamic memory-safe streaming bands (up to 16× pixel count).</li>
  <li><strong>🎨 Streamlined Image Processing Studio:</strong> Complete non-destructive workflow with 1-click Auto-STF display stretch, Background Neutralization, SCNR Green Noise Reduction, Wavelet &amp; Unsharp Mask Sharpening, PCHIP Tone Curves, and SyQon AI integration.</li>
  <li><strong>🌌 Interactive CAD Planetarium &amp; Sky Atlas:</strong> Real-time stereographic celestial dome with level horizon projection, 70+ Deep Sky Objects (Messier, NGC, IC), live category filtering (Galaxies, Nebulae, Clusters), search bar with instant jump, and tonight's altitude curve.</li>
  <li><strong>🎮 Smart Telescope Mission Control:</strong> Direct Wi-Fi ASCOM Alpaca REST &amp; UDP discovery for ZWO Seestar (S50/S30/Pro), DwarfLab, and ASCOM mounts with virtual joystick, GoTo framing reticle, auto-focus, and dual-band LP filter toggle.</li>
</ul>

<hr>

<h3>📦 What’s Included in Your Download</h3>
<p>When you download PhotonForge v2, you receive immediate access to all three platform builds:</p>
<ol>
  <li><strong>macOS Universal 2 Installer (<code>PhotonForge-{VERSION}-universal.dmg</code>):</strong> Native performance on all Macs — Apple Silicon (M1/M2/M3/M4) and Intel (x86_64). Code-signed with Apple Developer certificate.</li>
  <li><strong>Windows 64-bit Standalone (<code>PhotonForge-v2-{VERSION}-windows-x64.zip</code>):</strong> Portable standalone executable for Windows 10 &amp; Windows 11. No installation bloat required.</li>
  <li><strong>Linux 64-bit Package (<code>PhotonForge-v2-{VERSION}-linux-x86_64.tar.gz</code>):</strong> Native 64-bit ELF binary, system icon, and <code>.desktop</code> launcher for Ubuntu, Debian, Fedora, Arch, and Linux Mint.</li>
</ol>

<hr>

<h3>🛠️ Installation Instructions</h3>

<h4>🍎 macOS:</h4>
<p>
1. Open <code>PhotonForge-{VERSION}-universal.dmg</code> and drag <strong>PhotonForge v2</strong> into your <em>Applications</em> folder.<br>
2. <strong>First Launch (Gatekeeper Security):</strong> Right-click (or Control-click) <code>PhotonForge v2.app</code> in Applications and select <strong>Open</strong>, or allow it in <strong>System Settings → Privacy &amp; Security → Open Anyway</strong>.
</p>

<h4>🪟 Windows:</h4>
<p>
1. Extract <code>PhotonForge-v2-{VERSION}-windows-x64.zip</code> into any folder and double-click <code>photon_forge_v2.exe</code>.<br>
2. If Windows SmartScreen appears on first launch, click <strong>"More info" → "Run anyway"</strong>.
</p>

<h4>🐧 Linux:</h4>
<p>
1. Extract <code>PhotonForge-v2-{VERSION}-linux-x86_64.tar.gz</code> and run <code>./photon_forge_v2</code>.
</p>

<hr>

<p><em>PhotonForge v{VERSION}. Developed by Niko Pietinen. Open-source (GPLv3) with free updates included.</em></p>
""".strip()


def find_existing_product_id():
    """Find existing product ID for custom_permalink 'photonforge' if present."""
    if os.path.exists(TRACKER_FILE):
        try:
            with open(TRACKER_FILE, "r") as tf:
                tracker = json.load(tf)
            if "PhotonForge" in tracker and "id" in tracker["PhotonForge"]:
                return tracker["PhotonForge"]["id"]
        except Exception:
            pass
    return "UAiZV5f49XhwOx7J0icL8Q=="


def main():
    parser = argparse.ArgumentParser(description=f"Publish or update PhotonForge v{VERSION} on Gumroad")
    parser.add_argument("--draft", action="store_true", help="Create as draft without publishing immediately")
    parser.add_argument("--dry-run", action="store_true", help="Print command without executing")
    parser.add_argument("--price", default=PRICE, help="Price in EUR (default: 0 for PWYW)")
    parser.add_argument("--suggested-price", default=SUGGESTED_PRICE, help="Suggested PWYW price in EUR (default: 5)")
    args = parser.parse_args()

    mac_dmg = os.path.join(DIST_DIR, f"PhotonForge-{VERSION}-universal.dmg")
    win_zip = os.path.join(DIST_DIR, f"PhotonForge-v2-{VERSION}-windows-x64.zip")
    lin_tar = os.path.join(DIST_DIR, f"PhotonForge-v2-{VERSION}-linux-x86_64.tar.gz")

    cover_img = os.path.join(ASSETS_DIR, "01_PhotonForge_Hero_Cover.jpg")
    thumb_img = os.path.join(ASSETS_DIR, "gumroad_thumb_square.jpg")

    for f in [mac_dmg, win_zip, lin_tar, cover_img, thumb_img]:
        if not os.path.exists(f):
            print(f"Error: Required file not found: {f}", file=sys.stderr)
            sys.exit(1)

    existing_id = find_existing_product_id()

    if existing_id:
        print(f"==> Found existing Gumroad product ID: {existing_id}. Updating with PhotonForge v{VERSION}...")
        cmd = [
            "gumroad", "products", "update", existing_id,
            "--name", PRODUCT_NAME,
            "--description", DESCRIPTION_HTML,
            "--custom-summary", SUMMARY,
            "--price", args.price,
            "--currency", CURRENCY,
            "--pay-what-you-want",
            "--suggested-price", args.suggested_price,
            "--cover-image", cover_img,
            "--thumbnail", thumb_img,
            "--file", mac_dmg,
            "--file-name", f"PhotonForge-v2-{VERSION}-macOS-Universal.dmg",
            "--file-description", f"macOS Universal 2 Installer (Apple Silicon M1-M4 & Intel 64-bit). macOS 11.0+",
            "--file", win_zip,
            "--file-name", f"PhotonForge-v2-{VERSION}-Windows-x64.zip",
            "--file-description", "Windows 10 & 11 (64-bit) Portable Standalone Executable",
            "--file", lin_tar,
            "--file-name", f"PhotonForge-v2-{VERSION}-Linux-x86_64.tar.gz",
            "--file-description", "Linux 64-bit Native Binary, Desktop Launcher & App Icon",
            "--json",
            "--non-interactive",
        ]
        for t in TAGS:
            cmd.extend(["--tag", t])
    else:
        print(f"==> Creating new PhotonForge v{VERSION} product on Gumroad...")
        cmd = [
            "gumroad", "products", "create",
            "--name", PRODUCT_NAME,
            "--price", args.price,
            "--currency", CURRENCY,
            "--custom-permalink", CUSTOM_PERMALINK,
            "--custom-summary", SUMMARY,
            "--description", DESCRIPTION_HTML,
            "--cover-image", cover_img,
            "--thumbnail", thumb_img,
            "--pay-what-you-want",
            "--suggested-price", args.suggested_price,
            "--file", mac_dmg,
            "--file-name", f"PhotonForge-v2-{VERSION}-macOS-Universal.dmg",
            "--file-description", f"macOS Universal 2 Installer (Apple Silicon M1-M4 & Intel 64-bit). macOS 11.0+",
            "--file", win_zip,
            "--file-name", f"PhotonForge-v2-{VERSION}-Windows-x64.zip",
            "--file-description", "Windows 10 & 11 (64-bit) Portable Standalone Executable",
            "--file", lin_tar,
            "--file-name", f"PhotonForge-v2-{VERSION}-Linux-x86_64.tar.gz",
            "--file-description", "Linux 64-bit Native Binary, Desktop Launcher & App Icon",
            "--json",
            "--non-interactive",
        ]
        for t in TAGS:
            cmd.extend(["--tag", t])

    if args.dry_run:
        print("Dry run mode. Command that would be executed:")
        print(" ".join(cmd[:15]) + " ... [files and description omitted for brevity]")
        return

    res = subprocess.run(cmd, capture_output=True, text=True)
    if res.returncode == 0:
        try:
            out_json = json.loads(res.stdout)
            prod_id = out_json.get("product", {}).get("id") or out_json.get("id") or existing_id
            prod_url = out_json.get("product", {}).get("short_url") or out_json.get("short_url") or "https://nikopietinen.gumroad.com/l/photonforge"
            if prod_id and not args.draft:
                subprocess.run(["gumroad", "products", "publish", prod_id], capture_output=True)
            custom_domain_url = "https://shop.pietiniart.com/l/photonforge"
            print(f"==> SUCCESS: PhotonForge v{VERSION} LIVE on Gumroad! ID={prod_id} URL={custom_domain_url} ({prod_url})")
            if os.path.exists(TRACKER_FILE):
                with open(TRACKER_FILE, "r") as tf:
                    tracker = json.load(tf)
                entry = {
                    "id": prod_id,
                    "url": prod_url,
                    "custom_domain_url": custom_domain_url,
                    "title": PRODUCT_NAME,
                    "version": VERSION,
                    "time": datetime.datetime.now().isoformat()
                }
                tracker[f"PhotonForge_v{VERSION.replace('.', '_')}"] = entry
                tracker["PhotonForge"] = entry
                with open(TRACKER_FILE, "w") as tf:
                    json.dump(tracker, tf, indent=2)
        except Exception as e:
            print("STDOUT:", res.stdout)
            print("Tracker update warning:", e)
    else:
        print("STDOUT:", res.stdout)
        if res.stderr:
            print("STDERR:", res.stderr)
        print(f"==> FAILED with code {res.returncode}")
        sys.exit(res.returncode)


if __name__ == "__main__":
    main()
