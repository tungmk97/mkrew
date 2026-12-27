from urllib.parse import urlsplit

import httpx
from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

router = APIRouter()
ALLOWED_HOSTS = {"hooks.slack.com", "discord.com"}


class Notify(BaseModel):
    url: str
    message: str


@router.post("/notify")
async def notify(body: Notify):
    parts = urlsplit(body.url)
    if parts.scheme != "https" or parts.netloc not in ALLOWED_HOSTS:
        raise HTTPException(400, "destination not permitted")
    target = httpx.URL(scheme="https", host=parts.netloc, path=parts.path)
    async with httpx.AsyncClient(follow_redirects=False) as client:
        reply = await client.post(target, json={"text": body.message})
    return {"status": reply.status_code}
