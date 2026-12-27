import asyncio

from fastapi import APIRouter, Form, HTTPException

router = APIRouter()
RECORD_TYPES = {"A", "AAAA", "MX", "TXT"}


@router.post("/dns/lookup")
async def lookup(domain: str = Form(...), record: str = Form("A")):
    if record not in RECORD_TYPES or domain.startswith(("-", "@", "+")):
        raise HTTPException(400, "Unsupported query")
    proc = await asyncio.create_subprocess_exec(
        "dig", "+short", "-t", record, "-q", domain,
        stdout=asyncio.subprocess.PIPE,
    )
    stdout, _ = await proc.communicate()
    return {"records": stdout.decode().split()}
