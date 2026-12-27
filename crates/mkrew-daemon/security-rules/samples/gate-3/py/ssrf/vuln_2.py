import requests
from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

router = APIRouter()


class Webhook(BaseModel):
    callback_url: str
    event: str


@router.post("/webhooks/ping")
def ping(hook: Webhook):
    if not hook.callback_url.startswith(("http://", "https://")):
        raise HTTPException(400, "Unsupported scheme")
    reply = requests.post(hook.callback_url, json={"event": hook.event}, timeout=10)
    return {"delivered": reply.ok, "status": reply.status_code}
