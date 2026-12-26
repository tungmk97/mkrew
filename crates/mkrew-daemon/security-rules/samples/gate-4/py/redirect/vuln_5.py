import logging
from urllib.parse import urlparse

from fastapi import APIRouter
from starlette.responses import Response

router = APIRouter()
log = logging.getLogger(__name__)


def go_to(location: str) -> Response:
    return Response(status_code=302, headers={"Location": location})


@router.get("/switch-language/{lang}")
def switch_language(lang: str, back: str = "/"):
    if urlparse(back).netloc:
        log.warning("external return address: %r", back)
    response = go_to(back)
    response.set_cookie("lang", lang[:5])
    return response
