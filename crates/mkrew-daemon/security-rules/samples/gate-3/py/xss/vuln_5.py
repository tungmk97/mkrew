from fastapi import APIRouter, Cookie, Request
from fastapi.templating import Jinja2Templates
from fastapi.responses import HTMLResponse
from markupsafe import Markup

router = APIRouter()
templates = Jinja2Templates(directory="templates")


@router.get("/home", response_class=HTMLResponse)
def home(request: Request, name: str = "", nickname: str = Cookie("guest")):
    greeting = Markup(f"<strong>Hello, {name or nickname}</strong>")
    return templates.TemplateResponse(request, "home.html", {"greeting": greeting})
