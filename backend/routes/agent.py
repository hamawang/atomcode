"""
Agent 路由 — Phase 3 实现
"""
from fastapi import APIRouter

router = APIRouter(tags=["agent"])


@router.post("/agent/run")
async def run_agent():
    """
    执行 Agent 任务
    TODO: Phase 3 实现 — ReAct / Function Calling 循环
    """
    return {
        "error": "not_implemented",
        "message": "Agent 功能将在 Phase 3 实现",
    }
