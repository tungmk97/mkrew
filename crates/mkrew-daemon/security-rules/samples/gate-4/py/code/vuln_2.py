from fastapi import APIRouter
from fastapi.responses import PlainTextResponse
from jinja2 import Environment
from pydantic import BaseModel

router = APIRouter()
env = Environment(trim_blocks=True)


class MailPreview(BaseModel):
    subject: str
    body: str
    recipient: str


@router.post("/mail/preview", response_class=PlainTextResponse)
def preview_mail(mail: MailPreview):
    template = env.from_string(mail.body)
    return template.render(recipient=mail.recipient, subject=mail.subject)
