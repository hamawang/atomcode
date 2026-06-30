"""
对话路由 — SSE 流式聊天 + 会话 CRUD
"""
import asyncio
import json
from typing import Optional

from fastapi import APIRouter, HTTPException
from fastapi.responses import StreamingResponse
from pydantic import BaseModel, Field

import database as db
from config import settings
from llm_adapter import chat_stream

router = APIRouter(tags=["chat"])

HEARTBEAT_INTERVAL = 15  # 秒


# ── Request / Response Models ──


class StreamChatRequest(BaseModel):
    message: str = Field(..., min_length=1, max_length=50000)
    conversation_id: str
    model_id: str = "instruct"
    enable_thinking: bool = False
    system_prompt: Optional[str] = None  # 可选系统提示词（IDE 模式使用）


class CreateConversationRequest(BaseModel):
    title: Optional[str] = None
    workspace_id: Optional[str] = None  # 关联工作目录（None = 普通对话）


class UpdateTitleRequest(BaseModel):
    title: str = Field(..., min_length=1, max_length=200)


# ── SSE 流式对话 ──


@router.post("/chat/stream")
async def stream_chat(req: StreamChatRequest):
    """SSE 流式对话 — 对接 vLLM"""
    model_cfg = settings.get_model_by_id(req.model_id)
    if not model_cfg:
        raise HTTPException(status_code=400, detail=f"Unknown model_id: {req.model_id}")

    # 验证会话存在
    conv = db.get_conversation(req.conversation_id)
    if not conv:
        raise HTTPException(status_code=404, detail="Conversation not found")

    # 加载历史消息构建上下文
    history = db.get_recent_messages(req.conversation_id, limit=20)
    system_prompt = req.system_prompt or "你是 cKunAgentic 的 AI 助手，请用中文回答。"
    messages = [{"role": "system", "content": system_prompt}]
    for m in history:
        messages.append({"role": m["role"], "content": m["content"]})
    messages.append({"role": "user", "content": req.message})

    return StreamingResponse(
        _generate_stream(
            base_url=model_cfg["base_url"],
            api_key=model_cfg["api_key"],
            model=model_cfg["name"],
            messages=messages,
            conversation_id=req.conversation_id,
            user_message=req.message,
            model_id=req.model_id,
            enable_thinking=req.enable_thinking and model_cfg["supports_thinking"],
        ),
        media_type="text/event-stream",
        headers={
            "Cache-Control": "no-cache",
            "Connection": "keep-alive",
            "X-Accel-Buffering": "no",
        },
    )


async def _generate_stream(
    base_url: str,
    api_key: str,
    model: str,
    messages: list[dict],
    conversation_id: str,
    user_message: str,
    model_id: str,
    enable_thinking: bool,
):
    """SSE 流式生成器"""
    full_content = ""
    full_reasoning = ""

    try:
        # 先保存用户消息
        db.add_message(conversation_id, "user", user_message, model_used=model_id)
        db.touch_conversation(conversation_id)
        db.update_conversation_status(conversation_id, "in_progress")

        # 流式调用 LLM
        chunk_iter = chat_stream(
            base_url=base_url,
            api_key=api_key,
            model=model,
            messages=messages,
            enable_thinking=enable_thinking,
        )

        done = False
        while not done:
            try:
                chunk = await asyncio.wait_for(
                    chunk_iter.__anext__(), timeout=HEARTBEAT_INTERVAL
                )
                if chunk.content:
                    full_content += chunk.content
                    yield _sse({"content": chunk.content})
                if chunk.reasoning:
                    full_reasoning += chunk.reasoning
                    yield _sse({"reasoning": chunk.reasoning})
            except StopAsyncIteration:
                done = True
            except asyncio.TimeoutError:
                yield ": heartbeat\n\n"

        # 保存助手消息
        db.add_message(
            conversation_id,
            "assistant",
            full_content,
            reasoning=full_reasoning if full_reasoning else None,
            model_used=model_id,
        )
        db.touch_conversation(conversation_id)
        db.update_conversation_status(conversation_id, "completed")

        yield "data: [DONE]\n\n"

    except Exception as e:
        db.update_conversation_status(conversation_id, "failed")
        yield _sse({"error": str(e)})
        yield "data: [DONE]\n\n"


def _sse(data: dict) -> str:
    """格式化 SSE 事件"""
    return f"data: {json.dumps(data, ensure_ascii=False)}\n\n"


# ── 会话 CRUD ──


@router.get("/chat/conversations")
async def list_conversations(limit: int = 50, offset: int = 0):
    """获取会话列表"""
    return db.list_conversations(limit=limit, offset=offset)


@router.post("/chat/conversations")
async def create_conversation(req: CreateConversationRequest):
    """创建新会话"""
    title = req.title or "New Chat"
    return db.create_conversation(title=title, workspace_id=req.workspace_id)


@router.get("/chat/conversations/{cid}/messages")
async def get_messages(cid: str, limit: int = 50, offset: int = 0):
    """获取会话消息"""
    conv = db.get_conversation(cid)
    if not conv:
        raise HTTPException(status_code=404, detail="Conversation not found")
    return db.get_messages(cid, limit=limit, offset=offset)


@router.delete("/chat/conversations/{cid}")
async def delete_conversation(cid: str):
    """删除会话"""
    deleted = db.delete_conversation(cid)
    if not deleted:
        raise HTTPException(status_code=404, detail="Conversation not found")
    return {"deleted": True}


@router.patch("/chat/conversations/{cid}")
async def update_conversation(cid: str, req: UpdateTitleRequest):
    """更新会话标题"""
    result = db.update_conversation_title(cid, req.title)
    if not result:
        raise HTTPException(status_code=404, detail="Conversation not found")
    return result
