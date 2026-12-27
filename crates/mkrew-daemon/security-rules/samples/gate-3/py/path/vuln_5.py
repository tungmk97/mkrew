import logging
from pathlib import Path

from fastapi import APIRouter, Cookie, HTTPException

router = APIRouter()
log = logging.getLogger("prefs")
PREFS_DIR = Path("/var/lib/app/prefs")


def load_prefs(profile: str) -> str:
    return (PREFS_DIR / f"{profile}.json").read_text(encoding="utf-8")


@router.get("/preferences")
def preferences(profile: str = Cookie("default")):
    if ".." in profile or "/" in profile:
        log.warning("suspicious profile cookie %r", profile)
    try:
        return {"raw": load_prefs(profile)}
    except FileNotFoundError:
        raise HTTPException(404, "No preferences")
