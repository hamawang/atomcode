"""
cKunAgentic Python 后端入口
启动: python main.py --port 8010
"""
import argparse
import uvicorn
from fastapi import FastAPI
from fastapi.middleware.cors import CORSMiddleware

from config import settings
from database import init_db
from routes.chat import router as chat_router
from routes.models import router as models_router
from routes.agent import router as agent_router
from routes.workspace import router as workspace_router

app = FastAPI(
    title="cKunAgentic Backend",
    version="0.1.0",
    docs_url="/api/docs",
    openapi_url="/api/openapi.json",
)

# CORS — 开发模式允许 Electron renderer 访问
app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],
    allow_credentials=True,
    allow_methods=["*"],
    allow_headers=["*"],
)


@app.on_event("startup")
async def startup():
    """初始化数据库"""
    init_db(settings.db_path)
    print(f"[cKunAgentic] Database initialized: {settings.db_path}")


@app.get("/api/health")
async def health():
    """健康检查 — BackendManager 轮询此端点"""
    return {
        "status": "ok",
        "version": app.version,
    }


# 注册路由
app.include_router(chat_router, prefix="/api")
app.include_router(models_router, prefix="/api")
app.include_router(agent_router, prefix="/api")
app.include_router(workspace_router, prefix="/api")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="cKunAgentic Backend")
    parser.add_argument("--port", type=int, default=8010, help="监听端口")
    parser.add_argument("--host", type=str, default="127.0.0.1", help="监听地址")
    args = parser.parse_args()

    print(f"[cKunAgentic] Starting backend on {args.host}:{args.port}")
    uvicorn.run(
        "main:app",
        host=args.host,
        port=args.port,
        reload=settings.dev_mode,
        log_level="info",
    )
