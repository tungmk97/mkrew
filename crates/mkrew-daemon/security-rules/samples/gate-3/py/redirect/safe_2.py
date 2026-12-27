from urllib.parse import urlsplit

from fastapi import APIRouter, Form, HTTPException
from fastapi.responses import RedirectResponse

router = APIRouter()


def local_path(value: str) -> str:
    parts = urlsplit(value)
    if parts.scheme or parts.netloc or not value.startswith("/") or value.startswith(("//", "/\\")):
        return "/dashboard"
    return value


@router.post("/login")
def login(username: str = Form(...), return_to: str = Form("/dashboard")):
    if not username:
        raise HTTPException(401, "Missing user")
    return RedirectResponse(local_path(return_to), status_code=303)
