from urllib.parse import urlparse
from fastapi import APIRouter, HTTPException
from fastapi.responses import RedirectResponse
router = APIRouter()
@router.get("/login")
def login(next: str = "/"):
    parsed = urlparse(next)
    if parsed.netloc:
        raise HTTPException(400)
    return RedirectResponse(next)
