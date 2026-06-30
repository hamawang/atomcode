"""工作区 API 路由"""
import os

from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

import database as db

router = APIRouter(prefix="/workspaces", tags=["workspaces"])


class WorkspaceCreate(BaseModel):
    path: str
    name: str | None = None


@router.get("")
async def list_workspaces():
    """获取所有工作区列表"""
    return db.list_workspaces()


@router.get("/current")
async def get_current_workspace():
    """获取当前激活的工作区"""
    ws = db.get_active_workspace()
    if not ws:
        return None
    return ws


@router.post("")
async def create_workspace(req: WorkspaceCreate):
    """添加新工作区"""
    if not os.path.isdir(req.path):
        raise HTTPException(status_code=400, detail="路径不是有效目录")
    name = req.name or os.path.basename(req.path.rstrip("/\\"))
    return db.create_workspace(name=name, path=req.path)


@router.patch("/{wid}/activate")
async def activate_workspace(wid: str):
    """激活指定工作区"""
    ws = db.activate_workspace(wid)
    if not ws:
        raise HTTPException(status_code=404, detail="工作区不存在")
    return ws


@router.post("/replace")
async def replace_workspace(req: WorkspaceCreate):
    """清空并替换：取消当前激活工作区，创建新工作区并激活"""
    if not os.path.isdir(req.path):
        raise HTTPException(status_code=400, detail="路径不是有效目录")
    name = req.name or os.path.basename(req.path.rstrip("/\\"))
    return db.replace_workspace(name=name, path=req.path)


@router.delete("/{wid}")
async def delete_workspace(wid: str):
    """删除工作区"""
    ok = db.delete_workspace(wid)
    if not ok:
        raise HTTPException(status_code=404, detail="工作区不存在")
    return {"ok": True}
