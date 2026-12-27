from urllib.parse import urlparse
from fastapi import APIRouter, HTTPException
from fastapi.responses import RedirectResponse
router = APIRouter()

@router.get("/go")
def go(url: str):
    host = urlparse(url).netloc
    if not host.endswith("mycompany.com"):
        raise HTTPException(400, "unknown host")
    return RedirectResponse(url)
