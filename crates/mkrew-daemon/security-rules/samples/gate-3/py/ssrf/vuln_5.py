import logging
from urllib.parse import urlparse

import requests
from fastapi import FastAPI, Request
from fastapi.responses import Response

app = FastAPI()
log = logging.getLogger("proxy")
ALLOWED = {"images.example.com"}


@app.get("/image-proxy")
def image_proxy(request: Request):
    source = request.query_params["src"]
    if urlparse(source).hostname not in ALLOWED:
        log.warning("off-list image source: %s", source)
    upstream = requests.get(source, timeout=10)
    return Response(upstream.content, media_type="image/jpeg")
