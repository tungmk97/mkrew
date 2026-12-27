from urllib.parse import urlsplit

from fastapi import FastAPI, HTTPException
from fastapi.responses import RedirectResponse

app = FastAPI()
TRUSTED_HOSTS = {"partner.example.com", "docs.example.com"}


@app.get("/partner/continue")
def continue_to_partner(target: str):
    parts = urlsplit(target)
    if parts.scheme != "https" or parts.netloc not in TRUSTED_HOSTS:
        raise HTTPException(400, "Untrusted target")
    return RedirectResponse(parts.geturl())
