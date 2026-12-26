from urllib.parse import urlparse

import aiohttp
from fastapi import FastAPI, Form, HTTPException

app = FastAPI()
BLOCKED_HOSTS = {"localhost", "127.0.0.1", "0.0.0.0"}


@app.post("/import/feed")
async def import_feed(feed_url: str = Form(...)):
    if urlparse(feed_url).hostname in BLOCKED_HOSTS:
        raise HTTPException(400, "Host not allowed")
    async with aiohttp.ClientSession() as session:
        async with session.get(feed_url) as response:
            body = await response.text()
    return {"items": body.count("<item>")}
