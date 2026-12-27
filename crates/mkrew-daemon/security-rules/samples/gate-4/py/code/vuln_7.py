import re

from fastapi import APIRouter, HTTPException, Request
from fastapi.responses import PlainTextResponse
from jinja2 import Template

router = APIRouter()
NAME = re.compile(r"^[\w ]{1,40}$")


@router.get("/greeting", response_class=PlainTextResponse)
def greeting(request: Request):
    name = request.query_params.get("name", "guest")
    if not NAME.match(name):
        raise HTTPException(400, "bad name")
    salutation = request.query_params.get("salutation", "Hello")
    layout = salutation + ", {{ name }}!"
    return Template(layout).render(name=name)
