from fastapi import APIRouter
from fastapi.responses import PlainTextResponse
from jinja2 import Environment
from pydantic import BaseModel

router = APIRouter()
env = Environment()
REMINDER = env.from_string("Dear {{ recipient }},\n{{ note }}\nRegards, Billing")


class Reminder(BaseModel):
    recipient: str
    note: str


@router.post("/mail/reminder", response_class=PlainTextResponse)
def reminder(data: Reminder):
    return REMINDER.render(recipient=data.recipient, note=data.note)
