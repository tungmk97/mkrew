from html import escape

from fastapi import FastAPI
from fastapi.responses import HTMLResponse

app = FastAPI()


def card(title: str, body: str) -> str:
    return f"<section><h3>{title}</h3><div>{body}</div></section>"


@app.get("/cards/preview")
def preview(title: str, body: str):
    heading = escape(title)
    return HTMLResponse(card(heading, body))
