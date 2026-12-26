import httpx
from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

router = APIRouter()


class Webhook(BaseModel):
    callback_url: str
    event: str


@router.post("/webhooks/test")
async def test_webhook(hook: Webhook):
    if not hook.callback_url.startswith(("http://", "https://")):
        raise HTTPException(400, "unsupported scheme")
    async with httpx.AsyncClient(timeout=10) as client:
        reply = await client.post(hook.callback_url, json={"event": hook.event})
    return {"delivered": reply.is_success, "code": reply.status_code}
