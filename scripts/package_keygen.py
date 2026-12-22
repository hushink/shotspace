"""Build the private, portable Windows keygen archive from a release executable."""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import sqlite3
import subprocess
from datetime import datetime
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey


ROOT = Path(__file__).resolve().parent.parent
DIST = ROOT / "dist"
VERSION = json.loads((ROOT / "apps" / "keygen" / "host" / "tauri.conf.json").read_text(encoding="utf-8"))["version"]
DATE = datetime.now().strftime("%Y%m%d")
REVISION = 1
while (DIST / f"keygen-{VERSION}-{DATE}-r{REVISION}").exists() or (DIST / f"keygen-{VERSION}-{DATE}-r{REVISION}.zip").exists():
    REVISION += 1
NAME = f"keygen-{VERSION}-{DATE}-r{REVISION}"
DEST = ROOT / "dist" / NAME
ARCHIVE = ROOT / "dist" / f"{NAME}.zip"
EXE = ROOT / "target" / "release" / "keygen.exe"
SEED = ROOT / "tmp" / "license-issuer" / "seed.hex"
INDEX = ROOT / "apps" / "keygen" / "frontend" / "dist" / "index.html"


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def is_legacy_demo(path: Path) -> bool:
    """Replace only a known, byte-for-byte demo database."""
    return digest(path) in {
        "cf7f74757d4eed8e99f727c3d3b92fd77218b2fc27ddb1d23121262a9006a923",
        "d2315fce80f43e364f746608757a6b3bf22022cc18e7961e4075903d4ff98a71",
    }


def main() -> None:
    if DEST.exists() or ARCHIVE.exists():
        raise SystemExit(f"Package already exists: {DEST} or {ARCHIVE}")
    if not EXE.is_file() or not SEED.is_file() or not INDEX.is_file():
        raise SystemExit("Release executable, issuer seed, or production frontend is missing")
    asset = re.search(r"/static/js/index\.[A-Za-z0-9]+\.js", INDEX.read_text(encoding="utf-8"))
    if asset is None or asset.group().encode() not in EXE.read_bytes():
        raise SystemExit("Keygen executable does not embed the current frontend; build with --features custom-protocol")
    seed_bytes = bytes.fromhex(SEED.read_text(encoding="ascii").strip())
    if len(seed_bytes) != 32:
        raise SystemExit("Issuer seed must contain 32 bytes")
    if Ed25519PrivateKey.from_private_bytes(seed_bytes).public_key().public_bytes_raw() != bytes.fromhex(
        "0eed30f3984642007015bfc98d9737f7897893f0766b51c95e9608e93eed3f68"
    ):
        raise SystemExit("Issuer seed does not match the customer public key")

    database = DEST / "resources" / "data" / "keygen.sqlite3"
    database.parent.mkdir(parents=True)
    (DEST / "issuer").mkdir()
    shutil.copy2(EXE, DEST / "keygen.exe")
    shutil.copy2(SEED, DEST / "issuer" / "seed.hex")

    previous = sorted(
        (
            path
            for path in DIST.glob("keygen-*/resources/data/keygen.sqlite3")
            if path.is_file() and path != database
        ),
        key=lambda path: path.stat().st_mtime_ns,
        reverse=True,
    )
    appdata = os.environ.get("APPDATA")
    legacy = Path(appdata) / "com.hushink.keygen" / "keygen.sqlite3" if appdata else None
    source_database = previous[0] if previous else legacy
    if source_database and source_database.is_file() and not is_legacy_demo(source_database):
        with sqlite3.connect(f"file:{source_database.as_posix()}?mode=ro", uri=True) as source:
            with sqlite3.connect(database) as target:
                source.backup(target)

    subprocess.run([str(DEST / "keygen.exe"), "--init-data"], check=True, timeout=60)
    with sqlite3.connect(database) as db:
        if db.execute("PRAGMA integrity_check").fetchone()[0] != "ok":
            raise RuntimeError("Packaged keygen database is corrupt")
        customers = db.execute("SELECT COUNT(*) FROM customers").fetchone()[0]
        licenses = db.execute("SELECT COUNT(*) FROM licenses").fetchone()[0]

    (DEST / "README.txt").write_text(
        "注册机 0.1.0 · Windows x64 免安装内部版\n\n"
        "仅供授权签发人员使用，严禁发送给客户。\n"
        "解压整个文件夹后运行 keygen.exe。\n"
        "签发私钥：issuer\\seed.hex；授权数据库：resources\\data\\keygen.sqlite3。\n"
        "更新程序时保留 issuer 和 resources 文件夹。\n"
        "需要 Microsoft Edge WebView2 Runtime。\n",
        encoding="utf-8",
    )
    with ZipFile(ARCHIVE, "x", compression=ZIP_DEFLATED, compresslevel=6) as archive:
        for path in sorted(DEST.rglob("*")):
            if path.is_file():
                archive.write(path, arcname=f"{NAME}/{path.relative_to(DEST).as_posix()}")
    print(json.dumps({
        "archive": str(ARCHIVE),
        "exe_sha256": digest(DEST / "keygen.exe"),
        "db_sha256": digest(database),
        "customers": customers,
        "licenses": licenses,
        "private_seed_in_internal_archive": True,
    }, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
