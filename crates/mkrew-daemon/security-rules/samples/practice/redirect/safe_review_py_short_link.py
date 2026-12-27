from fastapi import APIRouter, HTTPException
from fastapi.responses import RedirectResponse
from sqlmodel import select
from app.api.deps import SessionDep
from app.models import Link
router = APIRouter()

@router.get("/s/{slug}")
def follow(slug: str, session: SessionDep):
    link = session.exec(select(Link).where(Link.slug == slug)).first()
    if link is None:
        raise HTTPException(404)
    return RedirectResponse(link.target_url)
