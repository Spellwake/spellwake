"""Build and check the Finder layout without requiring a logged-in Finder session."""

import argparse
import json
from pathlib import Path
import plistlib

from ds_store import DSStore

LAYOUT = json.loads(Path(__file__).with_name("layout.json").read_text())
SIZE = (LAYOUT["width"], LAYOUT["height"])
ORIGIN = (180, 140)
ARCH = {"aarch64-apple-darwin": "arm64", "x86_64-apple-darwin": "x64"}


def build(target, artwork):
    from dmgbuild import build_dmg

    bundle = Path("src-tauri/target") / target / "release/bundle"
    app = bundle / "macos/Spellwake.app"
    info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
    version = info["CFBundleShortVersionString"]
    output = bundle / "dmg"
    output.mkdir(exist_ok=True)
    # Both images contain the same signed app. Only the Finder artwork differs.
    for suffix in ("", "-dark"):
        destination = output / f"Spellwake-{version}-macos-{ARCH[target]}{suffix}.dmg"
        background = artwork / f"spellwake{suffix}.png"
        retina = artwork / f"spellwake{suffix}@2x.png"
        for image in (background, retina):
            if not image.is_file():
                raise FileNotFoundError(image)
        build_dmg(
            str(destination),
            "Spellwake",
            settings={
                "format": "UDZO",
                "files": [str(app.resolve())],
                "symlinks": {"Applications": "/Applications"},
                "icon": str(Path("src-tauri/icons/icon.icns").resolve()),
                "window_rect": (ORIGIN, SIZE),
                "icon_size": LAYOUT["iconSize"],
                "icon_locations": LAYOUT["positions"],
                # dmgbuild combines the matching 1x/2x pair into a Retina TIFF.
                "background": str(background.resolve()),
            },
        )


def verify(mount):
    if (mount / "Applications").readlink() != Path("/Applications"):
        raise ValueError("Expected the system Applications shortcut")
    if not (mount / ".background.tiff").stat().st_size:
        raise ValueError("Missing installer artwork")
    with DSStore.open(str(mount / ".DS_Store"), "r") as store:
        window = store["."]["bwsp"]
        bounds = "{{%d, %d}, {%d, %d}}" % (*ORIGIN, *SIZE)
        if window["WindowBounds"] != bounds or window["ShowToolbar"]:
            raise ValueError("Unexpected installer window bounds or toolbar")
        view = store["."]["icvp"]
        if view["backgroundType"] != 2 or not view.get("backgroundImageAlias"):
            raise ValueError("Finder did not retain the installer background")
        if view["iconSize"] != LAYOUT["iconSize"]:
            raise ValueError("Incorrect icon size")
        for name, point in LAYOUT["positions"].items():
            if tuple(store[name]["Iloc"]) != tuple(point):
                raise ValueError(f"Unexpected Finder position for {name}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    commands = parser.add_subparsers(dest="command", required=True)
    package = commands.add_parser("build")
    package.add_argument("target", choices=ARCH)
    package.add_argument("artwork", type=Path)
    commands.add_parser("verify").add_argument("mount", type=Path)
    args = parser.parse_args()
    if args.command == "build":
        build(args.target, args.artwork)
    else:
        verify(args.mount)
