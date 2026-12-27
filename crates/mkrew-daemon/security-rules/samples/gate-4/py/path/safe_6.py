import hashlib
from pathlib import Path

from fastapi import APIRouter, Query
from fastapi.responses import Response

router = APIRouter()
CACHE = Path("/var/cache/thumbs")


def cache_path(url_key: str) -> Path:
    digest = hashlib.sha256(url_key.encode()).hexdigest()
    return CACHE / digest[:2] / digest


@router.get("/thumbs")
def thumbnail(key: str = Query(...)):
    entry = cache_path(key)
    if not entry.exists():
        return Response(status_code=204)
    return Response(entry.read_bytes(), media_type="image/jpeg")
