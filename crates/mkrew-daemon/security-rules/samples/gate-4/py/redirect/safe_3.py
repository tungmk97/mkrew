from urllib.parse import urlsplit

from fastapi import APIRouter, HTTPException
from fastapi.responses import RedirectResponse

router = APIRouter()
ALLOWED = {"docs.example.com", "status.example.com"}


@router.get("/external")
def external(url: str):
    parts = urlsplit(url)
    if parts.scheme != "https" or parts.netloc not in ALLOWED:
        raise HTTPException(400, "destination not permitted")
    return RedirectResponse(parts.geturl())
