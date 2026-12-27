from fastapi import FastAPI
from fastapi.responses import HTMLResponse
from markupsafe import Markup

app = FastAPI()


def card(title: str, body: str) -> Markup:
    return Markup("<section><h3>{}</h3><div>{}</div></section>").format(title, body)


@app.get("/cards/preview")
def preview(title: str, body: str):
    return HTMLResponse(str(card(title, body)))
