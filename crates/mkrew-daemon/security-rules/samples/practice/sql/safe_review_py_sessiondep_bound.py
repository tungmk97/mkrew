from typing import Annotated
from fastapi import APIRouter, Depends
from sqlalchemy import text
from sqlmodel import Session
from app.db import get_session
SessionDep = Annotated[Session, Depends(get_session)]
router = APIRouter()

@router.get("/items")
def search(session: SessionDep, q: str = ""):
    return session.execute(text("SELECT id FROM item WHERE title LIKE :q"), {"q": f"%{q}%"}).all()
