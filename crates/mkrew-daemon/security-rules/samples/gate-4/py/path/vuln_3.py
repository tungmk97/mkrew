from pathlib import Path

from fastapi import APIRouter, HTTPException
from fastapi.responses import PlainTextResponse

router = APIRouter()
DOCS = Path("/opt/kb/articles")


@router.get("/articles/{slug:path}", response_class=PlainTextResponse)
def read_article(slug: str):
    article = DOCS / slug
    if not str(article).startswith(str(DOCS)):
        raise HTTPException(403, "outside library")
    if not article.is_file():
        raise HTTPException(404)
    return article.read_text(encoding="utf-8")
