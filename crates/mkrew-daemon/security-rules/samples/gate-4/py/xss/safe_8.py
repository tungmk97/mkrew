from fastapi import APIRouter

router = APIRouter()


class HtmlFragment:
    def __init__(self, html: str):
        self.html = html

    def stats(self) -> dict:
        return {"length": len(self.html), "tags": self.html.count("<")}


@router.get("/markup/inspect")
def inspect_markup(html: str):
    return HtmlFragment(f"<div>{html}</div>").stats()
