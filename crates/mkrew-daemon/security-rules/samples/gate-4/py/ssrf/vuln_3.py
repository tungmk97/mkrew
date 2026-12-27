from urllib.parse import urlparse

import aiohttp
from fastapi import APIRouter, Form, HTTPException
from fastapi.responses import Response

router = APIRouter()
BLOCKED_HOSTS = {"localhost", "127.0.0.1", "169.254.169.254"}


@router.post("/avatars/import")
async def import_avatar(source: str = Form(...)):
    if urlparse(source).hostname in BLOCKED_HOSTS:
        raise HTTPException(400, "host not allowed")
    async with aiohttp.ClientSession() as session:
        async with session.get(source) as resp:
            data = await resp.read()
    return Response(data, media_type="application/octet-stream")
