from html import escape
from urllib.parse import urlparse

from fastapi import FastAPI, HTTPException
from fastapi.responses import HTMLResponse

app = FastAPI()


@app.get("/share/{slug}", response_class=HTMLResponse)
def share(slug: int, back: str = "https://example.com/"):
    parts = urlparse(back)
    if parts.scheme != "https" or parts.netloc != "example.com":
        raise HTTPException(400, "Bad link")
    return f'<p>Item {slug}</p><a href="{escape(back, quote=True)}">Go back</a>'
