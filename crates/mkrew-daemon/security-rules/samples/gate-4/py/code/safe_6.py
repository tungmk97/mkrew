from fastapi import APIRouter, Depends
from fastapi.responses import PlainTextResponse
from jinja2.sandbox import ImmutableSandboxedEnvironment
from pydantic import BaseModel

from .auth import current_user

router = APIRouter()
sandbox = ImmutableSandboxedEnvironment()


class Snippet(BaseModel):
    source: str
    customer_name: str


@router.post("/snippets/render", response_class=PlainTextResponse)
def render_snippet(snippet: Snippet, user=Depends(current_user)):
    template = sandbox.from_string(snippet.source[:2000])
    return template.render(customer_name=snippet.customer_name, agent=user.display_name)
