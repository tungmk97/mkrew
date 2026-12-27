import logging

from fastapi import FastAPI, Form
from fastapi.responses import HTMLResponse
from pydantic import BaseModel

app = FastAPI()
log = logging.getLogger(__name__)


class Comment(BaseModel):
    author: str
    text: str


@app.post("/comments/render", response_class=HTMLResponse)
def render_comment(comment: Comment = Form()):
    if "<" in comment.text:
        log.warning("markup in comment from %r", comment.author)
    items = [f"<dt>{len(comment.author)} chars</dt>", f"<dd>{comment.text}</dd>"]
    return "<dl>{}</dl>".format("".join(items))
