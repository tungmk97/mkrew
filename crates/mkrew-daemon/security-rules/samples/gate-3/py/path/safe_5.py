import re
from pathlib import Path

from fastapi import APIRouter, Cookie, HTTPException

router = APIRouter()
PREFS_DIR = Path("/var/lib/app/prefs")
PROFILE_RE = re.compile(r"[A-Za-z0-9_-]{1,32}")


@router.get("/preferences")
def preferences(profile: str = Cookie("default")):
    if PROFILE_RE.fullmatch(profile) is None:
        raise HTTPException(400, "Invalid profile")
    source = PREFS_DIR / f"{profile}.json"
    if not source.exists():
        raise HTTPException(404, "No preferences")
    return {"raw": source.read_text(encoding="utf-8")}
