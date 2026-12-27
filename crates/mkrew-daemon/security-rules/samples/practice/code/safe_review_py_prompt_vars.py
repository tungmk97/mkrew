from jinja2 import Template
from fastapi import APIRouter
router = APIRouter()
PROMPT = Template("Summarise the text:\n{{ text }}")

@router.post("/summaries")
def summarise(text: str):
    return {"prompt": PROMPT.render(text=text)}
