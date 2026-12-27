from urllib.parse import urlparse

import httpx
from fastapi import APIRouter, HTTPException
from pydantic import BaseModel, HttpUrl

router = APIRouter()


class MirrorRequest(BaseModel):
    origin: HttpUrl
    mirror: str


@router.post("/mirror/check")
async def check_mirror(body: MirrorRequest):
    if body.origin.host != "downloads.example.org":
        raise HTTPException(400, "Unknown origin")
    if not urlparse(body.mirror).scheme:
        raise HTTPException(400, "Mirror must be absolute")
    async with httpx.AsyncClient() as client:
        head = await client.head(body.mirror)
    return {"status": head.status_code, "length": head.headers.get("content-length")}
