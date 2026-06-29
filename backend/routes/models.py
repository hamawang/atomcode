"""
模型配置路由 — GET /api/models
"""
from fastapi import APIRouter

from config import settings

router = APIRouter(tags=["models"])


@router.get("/models")
async def list_models():
    """返回可用模型列表"""
    models = settings.get_model_configs()
    return [
        {
            "id": m["id"],
            "name": m["name"],
            "supports_thinking": m["supports_thinking"],
        }
        for m in models
    ]
