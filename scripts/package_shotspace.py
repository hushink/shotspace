"""Build a portable Shotspace archive from the release executable and live data."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import sqlite3
from datetime import datetime
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile


ROOT = Path(__file__).resolve().parent.parent
DIST = ROOT / "dist"
VERSION = json.loads((ROOT / "apps" / "shotspace" / "host" / "tauri.conf.json").read_text(encoding="utf-8"))["version"]
DATE = datetime.now().strftime("%Y%m%d")
REVISION = 1
while (DIST / f"shotspace-{VERSION}-{DATE}-r{REVISION}").exists() or (DIST / f"shotspace-{VERSION}-{DATE}-r{REVISION}.zip").exists():
    REVISION += 1
NAME = f"shotspace-{VERSION}-{DATE}-r{REVISION}"
DEST = DIST / NAME
ARCHIVE = DIST / f"{NAME}.zip"
SOURCE_RESOURCES = ROOT / "apps" / "shotspace" / "host" / "resources"
SOURCE_EXE = ROOT / "target" / "release" / "shotspace.exe"
FRONTEND_INDEX = ROOT / "apps" / "shotspace" / "frontend" / "dist" / "index.html"


def digest(path: Path) -> str:
    hasher = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            hasher.update(chunk)
    return hasher.hexdigest()


def referenced_images(db: sqlite3.Connection) -> set[str]:
    names: set[str] = set()
    for table in ("global_map_templates", "map_templates"):
        for (raw,) in db.execute(f"SELECT recognition_items_json FROM {table}"):
            for item in json.loads(raw):
                name = item.get("config", {}).get("method", {}).get("templateImage")
                if name:
                    names.add(name)
    return names


def main() -> None:
    parser = argparse.ArgumentParser(description="Package Shotspace with a consistent live database snapshot")
    parser.add_argument("--resources-source", type=Path, default=SOURCE_RESOURCES)
    args = parser.parse_args()
    source_resources = args.resources_source.resolve()
    source_db = source_resources / "data" / "shotspace.sqlite3"
    if DEST.exists() or ARCHIVE.exists():
        raise SystemExit(f"Package already exists: {DEST} or {ARCHIVE}")
    if not SOURCE_EXE.is_file() or not source_db.is_file():
        raise SystemExit("Release executable or source database is missing")
    if not FRONTEND_INDEX.is_file():
        raise SystemExit("Production frontend has not been built")
    index_html = FRONTEND_INDEX.read_text(encoding="utf-8")
    asset = re.search(r"/static/js/index\.[A-Za-z0-9]+\.js", index_html)
    if asset is None or asset.group().encode() not in SOURCE_EXE.read_bytes():
        raise SystemExit("Release executable does not embed the current frontend; build with custom-protocol")

    resources = DEST / "resources"
    data = resources / "data"
    data.mkdir(parents=True)
    shutil.copy2(SOURCE_EXE, DEST / "shotspace.exe")
    shutil.copytree(source_resources / "ocr", resources / "ocr")
    shutil.copytree(source_resources / "template-images", resources / "template-images")
    source_backups = source_resources / "data" / "backups"
    if source_backups.is_dir():
        shutil.copytree(source_backups, data / "backups")

    source = sqlite3.connect(f"file:{source_db.as_posix()}?mode=ro", uri=True)
    live_copy = data / "shotspace.sqlite3"
    target = sqlite3.connect(live_copy)
    try:
        source.backup(target)
        if target.execute("PRAGMA integrity_check").fetchone()[0] != "ok":
            raise RuntimeError("Packaged database integrity check failed")
        plans = target.execute("SELECT COUNT(*) FROM plans").fetchone()[0]
        routes = target.execute("SELECT COUNT(*) FROM routes").fetchone()[0]
        stages = target.execute("SELECT COUNT(*) FROM stages").fetchone()[0]
        templates = target.execute("SELECT COUNT(*) FROM global_map_templates").fetchone()[0]
        missing = sorted(
            name for name in referenced_images(target)
            if not (resources / "template-images" / name).is_file()
        )
        if missing:
            raise RuntimeError(f"Template images are missing: {missing}")
    finally:
        target.close()
        source.close()
    shutil.copy2(live_copy, resources / "shotspace.sqlite3")

    (DEST / "README.txt").write_text(
        """传奇助手 1.4.0 · Windows x64 免安装版

使用方法
1. 解压整个文件夹，保持 shotspace.exe 和 resources 文件夹在同一目录。
2. 以管理员身份运行 shotspace.exe；普通权限启动时会弹出提示。

数据位置
- 当前方案库：resources\\data\\shotspace.sqlite3
- 初始方案库副本：resources\\shotspace.sqlite3
- 地图模板图片：resources\\template-images
- 历次启动备份：resources\\data\\backups
- 更新程序时，请保留整个 resources 文件夹，尤其是 data 子目录。

已包含打包时的方案、进图路线、地图模板和模板图片。
首次启动请在授权页输入设备对应的授权码。
升级时会保留当前设备尚未过期的激活状态；复制到其他设备需要重新授权。
按授权码指定的开始、结束日期生效，开始日前不可使用。
窗口默认大小为 1000×720 逻辑像素；屏幕空间不足时会自动缩小。

运行环境：Windows x64；Microsoft Edge WebView2 Runtime 120 或更新版本。
""",
        encoding="utf-8",
    )

    with ZipFile(ARCHIVE, "x", compression=ZIP_DEFLATED, compresslevel=6) as archive:
        for path in sorted(DEST.rglob("*")):
            if path.is_file():
                archive.write(path, arcname=f"{NAME}/{path.relative_to(DEST).as_posix()}")

    print(json.dumps({
        "archive": str(ARCHIVE),
        "source_db": str(source_db),
        "archive_bytes": ARCHIVE.stat().st_size,
        "exe_sha256": digest(DEST / "shotspace.exe"),
        "db_sha256": digest(live_copy),
        "plans": plans,
        "routes": routes,
        "stages": stages,
        "map_templates": templates,
        "template_images": len(list((resources / "template-images").glob("*"))),
    }, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
