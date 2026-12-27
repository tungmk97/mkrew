import html
import logging
import re

from fastapi import APIRouter
from fastapi.responses import Response

router = APIRouter()
log = logging.getLogger("badge")
LABEL = re.compile(r"^[\w ]+$")


@router.get("/badge")
def badge(label: str, count: int = 0):
    if not LABEL.match(label):
        log.info("label needs escaping: %s", html.escape(label))
    svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="120" height="20">'
        f'<text x="5" y="15">{label}: {count}</text></svg>'
    )
    return Response(svg, media_type="image/svg+xml")
