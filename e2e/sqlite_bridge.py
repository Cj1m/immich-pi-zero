#!/usr/bin/env python3
"""SQLite stand-in for the Postgres helpers in upstream Immich e2e utils.ts.

The upstream suite truncates Postgres and inserts faces through `pg`. This
server stores the same table names in `{data}/immich.db`. The patched harness
calls this script instead of talking to port 5435.
"""

from __future__ import annotations

import json
import os
import sqlite3
import sys
import uuid
from datetime import datetime, timezone
from pathlib import Path

import bcrypt

DEFAULT_TABLES = [
    "stack",
    "library",
    "shared_link",
    "person",
    "person_group",
    "cluster_group",
    "album",
    "asset",
    "asset_face",
    "activity",
    "api_key",
    "session",
    "user",
    "system_metadata",
    "tag",
    "integrity_report",
]

KEEP_METADATA = (
    "reverse-geocoding-state",
    "system-flags",
    "admin-onboarding",
)


def db_path() -> Path:
    explicit = os.environ.get("IMMICH_E2E_DB")
    if explicit:
        return Path(explicit)
    data = os.environ.get("IMMICH_DATA_DIR", "data")
    return Path(data) / "immich.db"


def data_dir() -> Path:
    return Path(os.environ.get("IMMICH_DATA_DIR", "data"))


def connect() -> sqlite3.Connection:
    path = db_path()
    if not path.is_file():
        raise SystemExit(f"sqlite database not found: {path}")
    conn = sqlite3.connect(path, timeout=30)
    conn.execute("PRAGMA foreign_keys = ON")
    conn.execute("PRAGMA busy_timeout = 30000")
    return conn


def now_iso() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z"


def new_id() -> str:
    return str(uuid.uuid4())


def table_exists(conn: sqlite3.Connection, name: str) -> bool:
    row = conn.execute(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?",
        (name,),
    ).fetchone()
    return row is not None


def wipe_files() -> None:
    root = data_dir()
    for name in ("objects", "thumbs", "spool", "tmp", "encoded-video", "upload", "library"):
        path = root / name
        if path.exists():
            for child in path.rglob("*"):
                if child.is_file() or child.is_symlink():
                    child.unlink()
            for child in sorted(path.rglob("*"), reverse=True):
                if child.is_dir():
                    child.rmdir()
        path.mkdir(parents=True, exist_ok=True)


def recreate_admin(conn: sqlite3.Connection) -> None:
    email = os.environ.get("IMMICH_ADMIN_EMAIL", "admin@immich.cloud").strip().lower()
    name = os.environ.get("IMMICH_ADMIN_NAME", "Immich Admin")
    password = os.environ.get("IMMICH_ADMIN_PASSWORD", "password")
    password_hash = bcrypt.hashpw(password.encode(), bcrypt.gensalt(rounds=10)).decode()
    now = now_iso()
    user_id = new_id()
    conn.execute(
        """
        INSERT INTO user (
            id, email, password, pinCode, createdAt, profileImagePath, isAdmin,
            shouldChangePassword, avatarColor, deletedAt, oauthId, updatedAt,
            storageLabel, name, quotaSizeInBytes, quotaUsageInBytes, status,
            profileChangedAt, updateId, clusterGroupId
        ) VALUES (
            ?, ?, ?, NULL, ?, '', 1,
            0, NULL, NULL, NULL, ?,
            'admin', ?, NULL, 0, 'active',
            ?, ?, NULL
        )
        """,
        (user_id, email, password_hash, now, now, name, now, new_id()),
    )


def reset(tables: list[str] | None) -> None:
    tables = tables or list(DEFAULT_TABLES)
    conn = connect()
    try:
        wipe_users = "user" in tables
        for table in tables:
            if table == "system_metadata":
                continue
            if table_exists(conn, table):
                conn.execute(f'DELETE FROM "{table}"')
        if "system_metadata" in tables and table_exists(conn, "system_metadata"):
            placeholders = ", ".join("?" for _ in KEEP_METADATA)
            conn.execute(
                f'DELETE FROM "system_metadata" WHERE "key" NOT IN ({placeholders})',
                KEEP_METADATA,
            )
            conn.execute(
                """
                INSERT OR IGNORE INTO system_metadata (key, value)
                VALUES ('admin-onboarding', '{"isOnboarded":true}')
                """
            )
        if wipe_users:
            recreate_admin(conn)
            wipe_files()
        conn.commit()
    finally:
        conn.close()


def create_face(asset_id: str, person_group_id: str) -> None:
    conn = connect()
    try:
        row = conn.execute(
            """
            SELECT ownerId, COALESCE(width, 1), COALESCE(height, 1), visibility, deletedAt
            FROM asset WHERE id = ?
            """,
            (asset_id,),
        ).fetchone()
        if row is None:
            raise SystemExit(f"asset not found: {asset_id}")
        owner_id, width, height, visibility, deleted_at = row
        now = now_iso()
        conn.execute(
            """
            INSERT INTO asset_face (
                id, assetId, personGroupId, imageWidth, imageHeight,
                boundingBoxX1, boundingBoxY1, boundingBoxX2, boundingBoxY2,
                sourceType, deletedAt, updatedAt, updateId, isVisible,
                ownerId, assetVisibility, assetDeletedAt
            ) VALUES (?, ?, ?, ?, ?, 0, 0, ?, ?, 'machine-learning', NULL, ?, ?, 1, ?, ?, ?)
            """,
            (
                new_id(),
                asset_id,
                person_group_id,
                width,
                height,
                width,
                height,
                now,
                new_id(),
                owner_id,
                visibility,
                deleted_at,
            ),
        )
        conn.commit()
    finally:
        conn.close()


def set_person_thumbnail(person_group_id: str) -> None:
    conn = connect()
    try:
        conn.execute(
            'UPDATE person SET thumbnailPath = ? WHERE personGroupId = ?',
            ("/my/awesome/thumbnail.jpg", person_group_id),
        )
        conn.commit()
    finally:
        conn.close()


def ping() -> None:
    conn = connect()
    conn.execute("SELECT 1")
    conn.close()


def main() -> None:
    if len(sys.argv) < 2:
        raise SystemExit("usage: sqlite_bridge.py <ping|reset|create-face|set-thumbnail> ...")
    command = sys.argv[1]
    if command == "ping":
        ping()
        return
    if command == "reset":
        tables = json.loads(sys.argv[2]) if len(sys.argv) > 2 else None
        reset(tables)
        return
    if command == "create-face":
        create_face(sys.argv[2], sys.argv[3])
        return
    if command == "set-thumbnail":
        set_person_thumbnail(sys.argv[2])
        return
    raise SystemExit(f"unknown command: {command}")


if __name__ == "__main__":
    main()
