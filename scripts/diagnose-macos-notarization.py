"""Recheck a signed CI bundle with Apple's native client after Tauri packaging fails."""

import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile


def notarize(arguments, auth):
    result = subprocess.run(
        ["xcrun", "notarytool", *arguments, *auth, "--output-format", "json"],
        capture_output=True, timeout=420,
    )
    print(f"notarytool {arguments[0]} exit {result.returncode}", flush=True)
    if result.returncode < 0:
        print("Native signal:", signal.Signals(-result.returncode).name)
    if result.returncode:
        # Native errors can contain request URLs or authentication arguments.
        # Emit only recognized categories and numeric HTTP statuses.
        diagnostic = (result.stdout + result.stderr).decode(errors="replace").lower()
        for marker in ("forbidden", "unauthorized", "agreement", "invalid credentials",
                       "timed out", "network", "access denied", "permission", "keychain"):
            if marker in diagnostic:
                print("Apple diagnostic category:", marker)
        for code in sorted(set(re.findall(r"\b(?:400|401|403|404|409|429|500|502|503|504)\b", diagnostic))):
            print("Apple diagnostic HTTP status:", code)
        return None
    return json.loads(result.stdout)


def diagnose(bundle_directory):
    subprocess.run(["xcodebuild", "-version"], check=True)
    subprocess.run(["xcrun", "notarytool", "--version"], check=True)
    auth = ["--key", os.environ["APPLE_API_KEY_PATH"], "--key-id",
            os.environ["APPLE_API_KEY"], "--issuer", os.environ["APPLE_API_ISSUER"]]
    if notarize(["history"], auth) is None:
        return False
    app = Path(bundle_directory) / "Spellwake.app"
    if not app.is_dir():
        print("No packaged Spellwake app is available.")
        return False
    subprocess.run(["codesign", "--verify", "--deep", "--strict", str(app)], check=True)
    print("Code signature verified.", flush=True)
    with tempfile.TemporaryDirectory() as directory:
        archive = Path(directory) / "Spellwake.zip"
        subprocess.run(["ditto", "-c", "-k", "--keepParent", "--sequesterRsrc",
                        str(app), str(archive)], check=True)
        submission = notarize(["submit", str(archive), "--no-wait"], auth)
    if submission is None:
        return False
    submission_id = submission.get("id", "")
    if not re.fullmatch(r"[0-9a-fA-F-]{36}", submission_id):
        print("Apple returned no usable submission ID.")
        return False
    status = notarize(["wait", submission_id, "--timeout", "5m"], auth)
    if status is None:
        return False
    state = status.get("status")
    print("Native notarization result:", state if state in {"Accepted", "Invalid", "In Progress", "Rejected"} else "unknown")
    return state == "Accepted"


if __name__ == "__main__":
    try:
        sys.exit(0 if diagnose(sys.argv[1]) else 1)
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        # A subprocess exception may contain the credential arguments.
        print("Native diagnostic stopped:", type(error).__name__)
        sys.exit(1)
