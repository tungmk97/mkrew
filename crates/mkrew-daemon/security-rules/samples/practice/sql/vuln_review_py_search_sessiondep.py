from typing import Annotated
from fastapi import APIRouter, Depends
from sqlalchemy import text
from sqlmodel import Session
from app.db import get_session

SessionDep = Annotated[Session, Depends(get_session)]
router = APIRouter(prefix="/items")

@router.get("/")
def search(session: SessionDep, q: str = ""):
    rows = session.exec(text(f"SELECT id, title FROM item WHERE title LIKE '%{q}%'")).all()
    return [dict(r._mapping) for r in rows]
