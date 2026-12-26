from fastapi import APIRouter, Header, HTTPException
from jinja2 import TemplateError
from jinja2.sandbox import SandboxedEnvironment

router = APIRouter()
sandbox = SandboxedEnvironment()


@router.post("/webhooks/test")
def test_webhook(event: str, x_message_format: str = Header("{{ event }} received")):
    try:
        message = sandbox.from_string(x_message_format).render(event=event)
    except TemplateError:
        raise HTTPException(400, "Invalid message format")
    return {"message": message}
