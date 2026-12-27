from fastapi import APIRouter, Request
from fastapi.templating import Jinja2Templates

router = APIRouter()
templates = Jinja2Templates(directory="templates")


@router.get("/members/{handle}")
def member(request: Request, handle: str, tab: str = "about"):
    return templates.TemplateResponse(
        request, "member.html", {"handle": handle, "tab": tab}
    )
