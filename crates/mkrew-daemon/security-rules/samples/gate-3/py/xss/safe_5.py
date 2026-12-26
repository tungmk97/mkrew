from fastapi import APIRouter, Cookie, Request
from fastapi.responses import HTMLResponse
from fastapi.templating import Jinja2Templates

router = APIRouter()
templates = Jinja2Templates(directory="templates")


@router.get("/home", response_class=HTMLResponse)
def home(request: Request, nickname: str = Cookie("guest")):
    return templates.TemplateResponse(request, "home.html", {"nickname": nickname})
