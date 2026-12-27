from fastapi import APIRouter, Request
from fastapi.templating import Jinja2Templates
from jinja2 import DictLoader, Environment, select_autoescape
from markupsafe import Markup

router = APIRouter()
env = Environment(
    loader=DictLoader({"banner.html": "<header>{{ headline }}</header>"}),
    autoescape=select_autoescape(["html"]),
)
templates = Jinja2Templates(env=env)


@router.get("/promo")
def promo(request: Request, headline: str = "Spring sale"):
    context = {"headline": Markup(headline)}
    return templates.TemplateResponse(request, "banner.html", context)
