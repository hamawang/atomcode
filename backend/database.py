"""
SQLite 数据库层 — 会话与消息持久化
"""
import sqlite3
import uuid
from datetime import datetime
from typing import Optional

_db_path: str = ""


def init_db(db_path: str) -> None:
    """初始化数据库: 建表 + 启用 WAL + 迁移"""
    global _db_path
    _db_path = db_path
    conn = _get_conn()
    try:
        conn.execute("PRAGMA journal_mode=WAL")
        conn.execute("PRAGMA foreign_keys=ON")
        conn.executescript("""
            CREATE TABLE IF NOT EXISTS workspaces (
                id         TEXT PRIMARY KEY,
                name       TEXT NOT NULL,
                path       TEXT NOT NULL UNIQUE,
                is_active  INTEGER DEFAULT 0,
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );

            CREATE TABLE IF NOT EXISTS conversations (
                id           TEXT PRIMARY KEY,
                title        TEXT DEFAULT 'New Chat',
                status       TEXT DEFAULT 'completed',
                workspace_id TEXT REFERENCES workspaces(id) ON DELETE SET NULL,
                created_at   TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at   TEXT NOT NULL DEFAULT (datetime('now'))
            );

            CREATE TABLE IF NOT EXISTS messages (
                id              TEXT PRIMARY KEY,
                conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
                role            TEXT NOT NULL,
                content         TEXT NOT NULL,
                reasoning       TEXT,
                model_used      TEXT,
                tokens_used     INTEGER DEFAULT 0,
                created_at      TEXT NOT NULL DEFAULT (datetime('now'))
            );

            CREATE INDEX IF NOT EXISTS ix_messages_conv
                ON messages(conversation_id, created_at);
        """)
        _migrate_db(conn)
        conn.commit()
    finally:
        conn.close()


def _migrate_db(conn: sqlite3.Connection) -> None:
    """数据库迁移：为旧表添加新字段"""
    cursor = conn.execute("PRAGMA table_info(messages)")
    columns = {row[1] for row in cursor.fetchall()}
    if 'reasoning' not in columns:
        conn.execute("ALTER TABLE messages ADD COLUMN reasoning TEXT")

    cursor = conn.execute("PRAGMA table_info(conversations)")
    columns = {row[1] for row in cursor.fetchall()}
    if 'status' not in columns:
        conn.execute("ALTER TABLE conversations ADD COLUMN status TEXT DEFAULT 'completed'")
    if 'workspace_id' not in columns:
        conn.execute("ALTER TABLE conversations ADD COLUMN workspace_id TEXT REFERENCES workspaces(id) ON DELETE SET NULL")


def _get_conn() -> sqlite3.Connection:
    """获取数据库连接 (row_factory=Row)"""
    conn = sqlite3.connect(_db_path)
    conn.row_factory = sqlite3.Row
    conn.execute("PRAGMA foreign_keys=ON")
    return conn


def _now() -> str:
    return datetime.utcnow().strftime("%Y-%m-%d %H:%M:%S")


def _new_id() -> str:
    return uuid.uuid4().hex


# ── 会话 CRUD ──


def create_conversation(title: str = "New Chat", workspace_id: Optional[str] = None) -> dict:
    """创建新会话 (workspace_id 为 None 表示普通对话；否则归属指定工作目录)"""
    cid = _new_id()
    now = _now()
    conn = _get_conn()
    try:
        conn.execute(
            "INSERT INTO conversations (id, title, status, workspace_id, created_at, updated_at) VALUES (?, ?, 'completed', ?, ?, ?)",
            (cid, title, workspace_id, now, now),
        )
        conn.commit()
        return {
            "id": cid,
            "title": title,
            "status": "completed",
            "workspace_id": workspace_id,
            "created_at": now,
            "updated_at": now,
        }
    finally:
        conn.close()


def list_conversations(limit: int = 50, offset: int = 0) -> list[dict]:
    """获取会话列表 (按更新时间倒序)，附带最后一条消息预览和状态"""
    conn = _get_conn()
    try:
        rows = conn.execute("""
            SELECT c.id, c.title, c.status, c.workspace_id, c.created_at, c.updated_at,
                   (SELECT m.content FROM messages m
                    WHERE m.conversation_id = c.id
                    ORDER BY m.created_at DESC LIMIT 1) AS preview
            FROM conversations c
            ORDER BY c.updated_at DESC
            LIMIT ? OFFSET ?
        """, (limit, offset)).fetchall()
        return [dict(r) for r in rows]
    finally:
        conn.close()


def get_conversation(cid: str) -> Optional[dict]:
    """获取单个会话"""
    conn = _get_conn()
    try:
        row = conn.execute(
            "SELECT id, title, status, workspace_id, created_at, updated_at FROM conversations WHERE id = ?",
            (cid,),
        ).fetchone()
        return dict(row) if row else None
    finally:
        conn.close()


def update_conversation_status(cid: str, status: str) -> None:
    """更新会话状态"""
    now = _now()
    conn = _get_conn()
    try:
        conn.execute(
            "UPDATE conversations SET status = ?, updated_at = ? WHERE id = ?",
            (status, now, cid),
        )
        conn.commit()
    finally:
        conn.close()


def update_conversation_title(cid: str, title: str) -> Optional[dict]:
    """更新会话标题"""
    now = _now()
    conn = _get_conn()
    try:
        cur = conn.execute(
            "UPDATE conversations SET title = ?, updated_at = ? WHERE id = ?",
            (title, now, cid),
        )
        conn.commit()
        if cur.rowcount == 0:
            return None
        return {"id": cid, "title": title, "updated_at": now}
    finally:
        conn.close()


def delete_conversation(cid: str) -> bool:
    """删除会话 (级联删除消息)"""
    conn = _get_conn()
    try:
        cur = conn.execute("DELETE FROM conversations WHERE id = ?", (cid,))
        conn.commit()
        return cur.rowcount > 0
    finally:
        conn.close()


def touch_conversation(cid: str) -> None:
    """更新会话的 updated_at"""
    now = _now()
    conn = _get_conn()
    try:
        conn.execute(
            "UPDATE conversations SET updated_at = ? WHERE id = ?",
            (now, cid),
        )
        conn.commit()
    finally:
        conn.close()


# ── 消息 CRUD ──


def add_message(
    conversation_id: str,
    role: str,
    content: str,
    reasoning: Optional[str] = None,
    model_used: Optional[str] = None,
    tokens_used: int = 0,
) -> dict:
    """添加消息"""
    mid = _new_id()
    now = _now()
    conn = _get_conn()
    try:
        conn.execute(
            "INSERT INTO messages (id, conversation_id, role, content, reasoning, model_used, tokens_used, created_at) "
            "VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            (mid, conversation_id, role, content, reasoning, model_used, tokens_used, now),
        )
        conn.commit()
        return {
            "id": mid,
            "conversation_id": conversation_id,
            "role": role,
            "content": content,
            "reasoning": reasoning,
            "model_used": model_used,
            "tokens_used": tokens_used,
            "created_at": now,
        }
    finally:
        conn.close()


def get_messages(
    conversation_id: str, limit: int = 50, offset: int = 0
) -> list[dict]:
    """获取会话消息 (按时间正序)"""
    conn = _get_conn()
    try:
        rows = conn.execute(
            "SELECT id, conversation_id, role, content, reasoning, model_used, tokens_used, created_at "
            "FROM messages WHERE conversation_id = ? ORDER BY created_at ASC LIMIT ? OFFSET ?",
            (conversation_id, limit, offset),
        ).fetchall()
        return [dict(r) for r in rows]
    finally:
        conn.close()


def get_recent_messages(conversation_id: str, limit: int = 20) -> list[dict]:
    """获取最近 N 条消息 (按时间正序返回，用于构建 LLM 上下文)"""
    conn = _get_conn()
    try:
        rows = conn.execute(
            "SELECT role, content FROM messages WHERE conversation_id = ? "
            "ORDER BY created_at DESC LIMIT ?",
            (conversation_id, limit),
        ).fetchall()
        return [dict(r) for r in reversed(rows)]
    finally:
        conn.close()


# ── 工作区 CRUD ──


def list_workspaces() -> list[dict]:
    """获取所有工作区列表（当前激活项在前；其余按最近使用 updated_at 倒序）"""
    conn = _get_conn()
    try:
        rows = conn.execute(
            "SELECT id, name, path, is_active, created_at, updated_at FROM workspaces ORDER BY is_active DESC, updated_at DESC"
        ).fetchall()
        return [dict(r) for r in rows]
    finally:
        conn.close()


def get_active_workspace() -> Optional[dict]:
    """获取当前激活的工作区"""
    conn = _get_conn()
    try:
        row = conn.execute(
            "SELECT id, name, path, is_active, created_at, updated_at FROM workspaces WHERE is_active = 1 LIMIT 1"
        ).fetchone()
        return dict(row) if row else None
    finally:
        conn.close()


def create_workspace(name: str, path: str) -> dict:
    """创建新工作区"""
    wid = _new_id()
    now = _now()
    conn = _get_conn()
    try:
        active = get_active_workspace()
        is_active = 0 if active else 1
        conn.execute(
            "INSERT INTO workspaces (id, name, path, is_active, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)",
            (wid, name, path, is_active, now, now),
        )
        conn.commit()
        return {
            "id": wid,
            "name": name,
            "path": path,
            "is_active": is_active,
            "created_at": now,
            "updated_at": now,
        }
    finally:
        conn.close()


def activate_workspace(wid: str) -> Optional[dict]:
    """激活指定工作区，取消其他工作区激活状态"""
    now = _now()
    conn = _get_conn()
    try:
        conn.execute("UPDATE workspaces SET is_active = 0")
        cur = conn.execute(
            "UPDATE workspaces SET is_active = 1, updated_at = ? WHERE id = ?",
            (now, wid),
        )
        conn.commit()
        if cur.rowcount == 0:
            return None
        row = conn.execute(
            "SELECT id, name, path, is_active, created_at, updated_at FROM workspaces WHERE id = ?",
            (wid,),
        ).fetchone()
        return dict(row) if row else None
    finally:
        conn.close()


def replace_workspace(name: str, path: str) -> dict:
    """清空并替换：取消所有工作区激活状态，激活指定目录
    - path 已存在：复用记录并激活
    - path 不存在：创建新记录并激活
    """
    now = _now()
    conn = _get_conn()
    try:
        conn.execute("UPDATE workspaces SET is_active = 0")
        row = conn.execute(
            "SELECT id, name, path, is_active, created_at, updated_at FROM workspaces WHERE path = ?",
            (path,),
        ).fetchone()

        if row:
            conn.execute(
                "UPDATE workspaces SET is_active = 1, name = ?, updated_at = ? WHERE id = ?",
                (name, now, row["id"]),
            )
            conn.commit()
            return {
                "id": row["id"],
                "name": name,
                "path": row["path"],
                "is_active": 1,
                "created_at": row["created_at"],
                "updated_at": now,
            }

        wid = _new_id()
        conn.execute(
            "INSERT INTO workspaces (id, name, path, is_active, created_at, updated_at) VALUES (?, ?, ?, 1, ?, ?)",
            (wid, name, path, now, now),
        )
        conn.commit()
        return {
            "id": wid,
            "name": name,
            "path": path,
            "is_active": 1,
            "created_at": now,
            "updated_at": now,
        }
    finally:
        conn.close()


def delete_workspace(wid: str) -> bool:
    """删除工作区"""
    conn = _get_conn()
    try:
        cur = conn.execute("DELETE FROM workspaces WHERE id = ?", (wid,))
        conn.commit()
        return cur.rowcount > 0
    finally:
        conn.close()
