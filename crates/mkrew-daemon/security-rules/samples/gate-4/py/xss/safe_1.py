from html import escape

from fastapi import APIRouter
from fastapi.responses import HTMLResponse

router = APIRouter()


@router.get("/find", response_class=HTMLResponse)
def find_page(q: str = ""):
    term = escape(q, quote=True)
    return f'<form><input name="q" value="{term}"></form><h2>Results for {term}</h2>'
