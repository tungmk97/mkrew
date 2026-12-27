from urllib.parse import urlparse
import httpx
from fastapi import APIRouter, HTTPException
router = APIRouter()

@router.post("/webhooks/ping")
async def ping(target: str):
    parsed = urlparse(target)
    if parsed.scheme not in ("http", "https") or parsed.hostname in ("localhost", "127.0.0.1"):
        raise HTTPException(400, "invalid target")
    async with httpx.AsyncClient() as client:
        r = await client.post(target, json={"ping": True})
    return {"status": r.status_code}
