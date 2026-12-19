"""Exercise a real device-bound license through the client activation store."""

from __future__ import annotations

import base64
import hashlib
import json
import os
import secrets
import subprocess
import sys
import winreg
from datetime import date, timedelta
from pathlib import Path

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey


ROOT = Path(__file__).resolve().parent.parent
SEED = ROOT / "tmp" / "license-issuer" / "seed.hex"


def machine_code() -> str:
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Cryptography") as key:
        machine_guid, _ = winreg.QueryValueEx(key, "MachineGuid")
    digest = hashlib.sha256(f"shotspace:{machine_guid.strip().lower()}".encode()).digest()
    groups = [digest[:16].hex().upper()[index:index + 4] for index in range(0, 32, 4)]
    return "SS-" + "-".join(groups)


def issue(key: Ed25519PrivateKey, device: str) -> str:
    claims = {
        "version": 2,
        "plan": "pro",
        "windows": 2,
        "expires_on": (date.today() + timedelta(days=29)).isoformat(),
        "nonce": secrets.randbits(64),
        "device": device,
    }
    payload = json.dumps(claims, separators=(",", ":")).encode()
    signature = key.sign(payload)
    encode = lambda value: base64.urlsafe_b64encode(value).rstrip(b"=").decode("ascii")
    return f"SS2.{encode(payload)}.{encode(signature)}"


def main() -> None:
    key = Ed25519PrivateKey.from_private_bytes(bytes.fromhex(SEED.read_text(encoding="ascii").strip()))
    device = machine_code()
    wrong_device = "SS-" + "-".join(["0000"] * 8)
    if wrong_device == device:
        wrong_device = "SS-" + "-".join(["FFFF"] * 8)
    env = os.environ.copy()
    env["SHOTSPACE_ACTUAL_BOUND_LICENSE_TEST_CODE"] = issue(key, device)
    env["SHOTSPACE_ACTUAL_WRONG_DEVICE_TEST_CODE"] = issue(key, wrong_device)
    command = ["cargo", "+1.100.1", "test", "-p", "shotspace", "--lib", "actual_device_bound", "--offline", "--", "--nocapture"]
    result = subprocess.run(command, cwd=ROOT, env=env, check=False)
    sys.exit(result.returncode)


if __name__ == "__main__":
    main()
