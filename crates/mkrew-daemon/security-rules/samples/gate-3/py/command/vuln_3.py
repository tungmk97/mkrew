import asyncio
import logging
import re

from fastapi import APIRouter, Form

router = APIRouter()
log = logging.getLogger(__name__)
DOMAIN_RE = re.compile(r"^[a-z0-9.-]+$", re.IGNORECASE)


@router.post("/dns/lookup")
async def lookup(domain: str = Form(...)):
    if not DOMAIN_RE.match(domain):
        log.warning("unusual domain requested: %r", domain)
    proc = await asyncio.create_subprocess_shell(
        "dig +short " + domain,
        stdout=asyncio.subprocess.PIPE,
    )
    stdout, _ = await proc.communicate()
    return {"records": stdout.decode().split()}
