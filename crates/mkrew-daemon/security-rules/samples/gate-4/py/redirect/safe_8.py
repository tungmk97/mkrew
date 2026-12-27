from urllib.parse import quote

from fastapi import APIRouter
from fastapi.responses import RedirectResponse

router = APIRouter()


@router.get("/wiki/go")
def wiki_go(title: str):
    slug = quote(title.strip().replace(" ", "_"), safe="")
    return RedirectResponse(f"https://wiki.example.com/page/{slug}")
