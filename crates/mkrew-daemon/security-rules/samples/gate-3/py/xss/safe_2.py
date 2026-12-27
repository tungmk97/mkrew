from fastapi import APIRouter, Form
from fastapi.responses import HTMLResponse
from jinja2 import Environment

router = APIRouter()
env = Environment(autoescape=True)
THANKS = env.from_string("<h2>Thank you, {{ name }}</h2><blockquote>{{ message }}</blockquote>")


@router.post("/contact")
def contact(name: str = Form(...), message: str = Form(...)):
    return HTMLResponse(THANKS.render(name=name, message=message), status_code=201)
