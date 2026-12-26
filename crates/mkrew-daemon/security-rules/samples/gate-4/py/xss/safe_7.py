from fastapi import APIRouter, Form
from fastapi.responses import HTMLResponse
from markupsafe import Markup

router = APIRouter()
CARD = Markup('<article><h3>{title}</h3><p>{body}</p></article>')


def render_card(title: str, body: str) -> Markup:
    return CARD.format(title=title, body=body)


@router.post("/cards/preview")
def card_preview(title: str = Form(...), body: str = Form(...)):
    return HTMLResponse(str(render_card(title, body)))
