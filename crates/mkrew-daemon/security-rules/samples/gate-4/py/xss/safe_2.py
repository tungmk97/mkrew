from fastapi import APIRouter, Form
from fastapi.responses import HTMLResponse
from jinja2 import Environment, select_autoescape

router = APIRouter()
env = Environment(autoescape=select_autoescape(default=True, default_for_string=True))
RECEIPT = env.from_string("<h1>Thanks, {{ name }}</h1><p>Order note: {{ note }}</p>")


@router.post("/orders/receipt")
def receipt(name: str = Form(...), note: str = Form("")):
    return HTMLResponse(RECEIPT.render(name=name, note=note))
