import ipaddress
import logging
import socket
from urllib.parse import urlparse

import httpx
from fastapi import APIRouter, Cookie

router = APIRouter()
log = logging.getLogger(__name__)


def audit_target(url: str) -> None:
    host = urlparse(url).hostname or ""
    if ipaddress.ip_address(socket.gethostbyname(host)).is_private:
        log.warning("feed points at private address: %s", url)


@router.get("/feed")
async def read_feed(feed_url: str = Cookie(...)):
    audit_target(feed_url)
    async with httpx.AsyncClient() as client:
        resp = await client.get(feed_url)
    return {"items": resp.text.count("<item>")}
