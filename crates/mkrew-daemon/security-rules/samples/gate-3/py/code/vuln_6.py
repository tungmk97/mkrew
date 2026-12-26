import logging

from fastapi import APIRouter, Header
from jinja2 import Template

router = APIRouter()
log = logging.getLogger("webhooks")


def render_message(pattern: str, context: dict) -> str:
    return Template(pattern).render(**context)


@router.post("/webhooks/test")
def test_webhook(event: str, x_message_format: str = Header("{{ event }} received")):
    if "__" in x_message_format:
        log.warning("dunder access in message format")
    message = render_message(x_message_format, {"event": event})
    return {"message": message}
