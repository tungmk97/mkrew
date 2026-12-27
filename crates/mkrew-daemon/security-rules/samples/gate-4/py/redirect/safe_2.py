from urllib.parse import urlsplit

from fastapi import APIRouter
from fastapi.responses import RedirectResponse

router = APIRouter()


def local_path(candidate: str) -> str:
    parts = urlsplit(candidate)
    if parts.scheme or parts.netloc or not candidate.startswith("/"):
        return "/"
    if candidate.startswith("//") or "\\" in candidate:
        return "/"
    return candidate


@router.get("/resume")
def resume(next: str = "/"):
    return RedirectResponse(local_path(next), status_code=303)
