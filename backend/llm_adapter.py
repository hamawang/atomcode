"""
LLM 适配器 — OpenAI 兼容异步流式客户端
对接 vLLM 服务 (OpenAI-compatible API)
"""
import openai
from dataclasses import dataclass
from typing import AsyncGenerator


@dataclass
class StreamChunk:
    """流式输出块"""
    content: str = ""
    reasoning: str = ""


async def chat_stream(
    base_url: str,
    api_key: str,
    model: str,
    messages: list[dict],
    temperature: float = 0.7,
    max_tokens: int = 4096,
    enable_thinking: bool = False,
) -> AsyncGenerator[StreamChunk, None]:
    """
    流式聊天补全

    Args:
        base_url: vLLM 服务地址 (如 http://192.168.150.40:9030/v1)
        api_key: API 密钥 (vLLM 通常为 "EMPTY")
        model: 模型名称
        messages: OpenAI 格式消息列表
        temperature: 采样温度
        max_tokens: 最大输出 token
        enable_thinking: 是否启用思考模式 (Thinking 模型)
    """
    client = openai.AsyncOpenAI(
        api_key=api_key or "EMPTY",
        base_url=base_url,
        timeout=120.0,
    )

    extra_body: dict = {}
    if enable_thinking:
        # Qwen3-VL-Thinking 模型参数
        extra_body["chat_template_kwargs"] = {"enable_thinking": True}

    kwargs: dict = {
        "model": model,
        "messages": messages,
        "temperature": temperature,
        "max_tokens": max_tokens,
        "stream": True,
        "stream_options": {"include_usage": True},
    }
    if extra_body:
        kwargs["extra_body"] = extra_body

    stream = await client.chat.completions.create(**kwargs)

    async for chunk in stream:
        if not chunk.choices:
            continue
        delta = chunk.choices[0].delta

        # vLLM --reasoning-parser qwen3 返回 'reasoning' 字段
        # 兼容 'reasoning_content' 和 'reasoning' 两种命名
        reasoning = (
            getattr(delta, "reasoning_content", None)
            or getattr(delta, "reasoning", None)
            or ""
        )
        content = delta.content or ""

        if content or reasoning:
            yield StreamChunk(content=content, reasoning=reasoning)
