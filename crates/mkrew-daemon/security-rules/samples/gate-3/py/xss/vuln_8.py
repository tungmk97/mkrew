from urllib.parse import urlparse

from fastapi import FastAPI, HTTPException
from fastapi.responses import HTMLResponse

app = FastAPI()


@app.get("/share/{slug}", response_class=HTMLResponse)
def share(slug: int, back: str = "https://example.com/"):
    if urlparse(back).scheme not in ("http", "https"):
        raise HTTPException(400, "Bad link")
    return f'<p>Item {slug}</p><a href="{back}">Go back</a>'
