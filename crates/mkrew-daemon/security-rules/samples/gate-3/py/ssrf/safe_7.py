from urllib.parse import urlsplit

import httpx
from fastapi import APIRouter, HTTPException

router = APIRouter()
CDN_HOSTS = {"cdn.example.com", "static.example.com"}


@router.get("/asset-info")
async def asset_info(url: str):
    parts = urlsplit(url)
    if parts.scheme != "https" or parts.netloc not in CDN_HOSTS:
        raise HTTPException(400, "Only CDN assets can be inspected")
    target = httpx.URL(scheme="https", host=parts.netloc, path=parts.path)
    async with httpx.AsyncClient(follow_redirects=False, timeout=5) as client:
        head = await client.head(target)
    return {"status": head.status_code, "type": head.headers.get("content-type")}
