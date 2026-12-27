import requests
from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

router = APIRouter()
INTEGRATIONS = {
    "slack": "https://hooks.slack.com/services/T000/B000/XXXX",
    "teams": "https://outlook.office.com/webhook/placeholder",
}


class Notification(BaseModel):
    channel: str
    event: str


@router.post("/webhooks/ping")
def ping(note: Notification):
    target = INTEGRATIONS.get(note.channel)
    if target is None:
        raise HTTPException(400, "Unknown channel")
    reply = requests.post(target, json={"text": note.event}, timeout=10)
    return {"delivered": reply.ok}
