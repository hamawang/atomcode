"""
配置管理 — 从环境变量 / .env 读取
"""
from dataclasses import dataclass, field
import os


@dataclass
class Settings:
    """应用配置"""

    # 运行模式
    dev_mode: bool = field(default_factory=lambda: os.getenv("DEV_MODE", "true").lower() == "true")

    # AI 模型配置
    default_model: str = field(default_factory=lambda: os.getenv("DEFAULT_MODEL", "Qwen3-VL"))
    vllm_base_url: str = field(default_factory=lambda: os.getenv("VLLM_BASE_URL", "http://192.168.150.40:9030/v1"))
    vllm_api_key: str = field(default_factory=lambda: os.getenv("VLLM_API_KEY", "EMPTY"))

    # Thinking 模型配置
    thinking_model: str = field(default_factory=lambda: os.getenv("THINKING_MODEL", "Qwen3-VL-Thinking"))
    vllm_thinking_url: str = field(default_factory=lambda: os.getenv("VLLM_THINKING_URL", "http://192.168.150.40:9031/v1"))

    # 数据库
    db_path: str = field(default_factory=lambda: os.getenv("DB_PATH", "./ckunagentic.db"))

    # 向量存储 (Phase 4 启用)
    chroma_persist_dir: str = field(default_factory=lambda: os.getenv("CHROMA_PERSIST_DIR", "./chroma_data"))

    def get_model_configs(self) -> list[dict]:
        """返回可用模型配置列表"""
        return [
            {
                "id": "instruct",
                "name": "Qwen3-VL",
                "full_id": "Qwen/Qwen3-VL-8B-Instruct",
                "provider": "qwen",
                "base_url": self.vllm_base_url,
                "api_key": self.vllm_api_key,
                "supports_thinking": False,
            },
            {
                "id": "thinking",
                "name": "Qwen3-VL-Thinking",
                "full_id": "Qwen/Qwen3-VL-8B-Thinking",
                "provider": "qwen",
                "base_url": self.vllm_thinking_url,
                "api_key": self.vllm_api_key,
                "supports_thinking": True,
            },
        ]

    def get_model_by_id(self, model_id: str) -> dict | None:
        """根据 model_id 查找模型配置"""
        for m in self.get_model_configs():
            if m["id"] == model_id:
                return m
        return None


settings = Settings()
