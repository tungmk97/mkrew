import logging
from urllib.parse import urlparse

from fastapi import APIRouter, Form
from fastapi.responses import RedirectResponse

router = APIRouter()
log = logging.getLogger("sso")


@router.post("/sso/complete")
def complete(relay_state: str = Form("/", alias="RelayState")):
    if urlparse(relay_state).netloc:
        log.info("leaving site after sign-in: %s", relay_state)
    return RedirectResponse(relay_state, status_code=302)
