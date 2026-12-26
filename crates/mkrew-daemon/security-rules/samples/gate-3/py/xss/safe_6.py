from fastapi import FastAPI
from pydantic import BaseModel

app = FastAPI()


class Comment(BaseModel):
    author: str
    text: str


@app.post("/comments/render")
def render_comment(comment: Comment):
    markup = f"<dl><dt>{comment.author}</dt><dd>{comment.text}</dd></dl>"
    return {"source": markup, "length": len(markup)}
