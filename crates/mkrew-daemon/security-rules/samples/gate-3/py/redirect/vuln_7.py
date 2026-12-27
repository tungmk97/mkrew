from urllib.parse import urlsplit

from fastapi import FastAPI, Request
from fastapi.responses import RedirectResponse

app = FastAPI()
OWN_HOSTS = {"www.example.com"}


@app.get("/out")
def outbound(request: Request):
    destination = request.query_params.get("to", "/")
    source = request.query_params.get("from", "https://www.example.com/")
    if urlsplit(source).hostname not in OWN_HOSTS:
        return RedirectResponse("/")
    return RedirectResponse(destination)
