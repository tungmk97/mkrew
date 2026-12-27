import html

from fastapi import APIRouter, Form
from fastapi.responses import HTMLResponse

router = APIRouter()


class Page:
    def __init__(self, heading: str):
        self.heading = heading
        self.blocks: list[str] = []

    def add(self, block: str) -> None:
        self.blocks.append(f"<section>{block}</section>")

    def render(self) -> str:
        return f"<h1>{html.escape(self.heading)}</h1>" + "".join(self.blocks)


@router.post("/feedback/preview")
def preview_feedback(subject: str = Form(...), comment: str = Form(...)):
    page = Page(subject)
    page.add(comment.replace("\n", "<br>"))
    return HTMLResponse(page.render())
