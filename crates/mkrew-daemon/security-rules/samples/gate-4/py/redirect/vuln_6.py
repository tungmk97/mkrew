from urllib.parse import urlparse

from fastapi import APIRouter, HTTPException
from fastapi.responses import HTMLResponse, RedirectResponse

router = APIRouter()


@router.get("/continue")
def continue_to(target: str, confirm: bool = False):
    if "example.com" not in urlparse(target).netloc:
        raise HTTPException(400, "unknown destination")
    if not confirm:
        return HTMLResponse("<p>Add confirm=true to proceed.</p>")
    return RedirectResponse(target)
