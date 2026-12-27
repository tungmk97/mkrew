from fastapi import APIRouter, Request
from fastapi.responses import RedirectResponse
router = APIRouter()

@router.get("/theme/{name}")
def set_theme(name: str, request: Request, back: str | None = None):
    target = back or request.headers.get("referer", "/")
    resp = RedirectResponse(target)
    resp.set_cookie("theme", name)
    return resp
