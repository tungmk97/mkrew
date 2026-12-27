from fastapi import FastAPI
from fastapi.responses import HTMLResponse

app = FastAPI()


@app.get("/search", response_class=HTMLResponse)
def search(q: str = "", page: int = 1):
    heading = f"<h1>Results for {q}</h1>"
    return f"<html><body>{heading}<p>No matches on page {page}.</p></body></html>"
