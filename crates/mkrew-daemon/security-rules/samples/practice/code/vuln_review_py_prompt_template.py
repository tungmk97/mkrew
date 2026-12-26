from jinja2 import Template
from fastapi import APIRouter
from pydantic import BaseModel
router = APIRouter()

class PromptRequest(BaseModel):
    template: str
    variables: dict = {}

@router.post("/prompts/render")
def render(req: PromptRequest):
    t = Template(req.template)
    return {"prompt": t.render(**req.variables)}
