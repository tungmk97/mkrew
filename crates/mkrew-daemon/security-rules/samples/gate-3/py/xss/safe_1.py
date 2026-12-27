from html import escape

from fastapi import FastAPI
from fastapi.responses import HTMLResponse

app = FastAPI()


@app.get("/search", response_class=HTMLResponse)
def search(q: str = ""):
    return f"<html><body><h1>Results for {escape(q)}</h1><p>No matches.</p></body></html>"
