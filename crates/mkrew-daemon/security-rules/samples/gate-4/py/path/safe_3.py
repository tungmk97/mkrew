import os

from fastapi import APIRouter, HTTPException
from fastapi.responses import PlainTextResponse

router = APIRouter()
LOG_ROOT = os.path.realpath("/var/log/shop")


@router.get("/logs/{filename:path}", response_class=PlainTextResponse)
def tail_log(filename: str, lines: int = 50):
    candidate = os.path.realpath(os.path.join(LOG_ROOT, filename))
    if os.path.commonpath([LOG_ROOT, candidate]) != LOG_ROOT:
        raise HTTPException(403, "forbidden")
    if not os.path.isfile(candidate):
        raise HTTPException(404)
    with open(candidate, encoding="utf-8", errors="replace") as handle:
        return "".join(handle.readlines()[-lines:])
