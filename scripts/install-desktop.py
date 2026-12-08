#!/usr/bin/env python3
"""Prepare or install a desktop launcher for the locally built Beavers."""

import argparse
import os
from pathlib import Path
import shutil


APP_ID = "org.beavers.Beavers"
ROOT = Path(__file__).resolve().parent.parent


def desktop_value(value):
    return str(value).replace("\\", "\\\\").replace("\n", "\\n").replace("\r", "\\r")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/beavers")
    parser.add_argument("--prepare-only", action="store_true", help="stage files in target/desktop")
    args = parser.parse_args()
    binary = args.binary.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        parser.error(f"Build the executable first: cargo build --release ({binary} is missing or not executable)")

    data_home = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share"))
    destination = ROOT / "target/desktop" if args.prepare_only else data_home
    applications = destination / "applications"
    icons = destination / "icons/hicolor/512x512/apps"
    applications.mkdir(parents=True, exist_ok=True)
    icons.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(ROOT / "ui/icons/logger.png", icons / f"{APP_ID}.png")
    # Wayland taskbars may resolve the application ID as a themed icon rather
    # than using the window icon. Replace the legacy radio icon at that name.
    scalable = destination / "icons/hicolor/scalable/apps"
    scalable.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(ROOT / "ui/icons/logger.svg", scalable / f"{APP_ID}.svg")
    # Exec has its own quoting rules, applied before desktop-entry escaping.
    executable = str(binary).replace("%", "%%")
    for char in ("\\", '"', "`", "$"):
        executable = executable.replace(char, "\\" + char)
    quoted_executable = desktop_value(f'"{executable}"')
    launcher = applications / f"{APP_ID}.desktop"
    launcher.write_text(
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Name=Beavers\n"
        "Comment=Ham radio logging\n"
        f"Exec={quoted_executable}\n"
        f"Icon={APP_ID}\n"
        f"StartupWMClass={APP_ID}\n"
        "Terminal=false\n"
        "StartupNotify=false\n"
        "Categories=Network;HamRadio;\n",
        encoding="utf-8",
    )
    print(f"{'Prepared' if args.prepare_only else 'Installed'} {launcher}")


if __name__ == "__main__":
    main()
