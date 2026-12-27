from fastapi import APIRouter, Form
from fastapi.responses import HTMLResponse
from jinja2 import Environment

router = APIRouter()
env = Environment()
CONFIRMATION = env.from_string(
    "<h1>Thanks, {{ name }}</h1><p>We will write to {{ email }}.</p>"
)


@router.post("/subscribe")
def subscribe(name: str = Form(...), email: str = Form(...)):
    return HTMLResponse(CONFIRMATION.render(name=name, email=email))
