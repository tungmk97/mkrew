from fastapi import APIRouter, Depends, HTTPException
from sqlalchemy import select, desc
from sqlalchemy.orm import Session
from app.db import get_db
from app.models import User
router = APIRouter()
SORTABLE = {"id", "email", "created_at"}

@router.get("/users")
def users(sort: str = "id", order: str = "asc", db: Session = Depends(get_db)):
    if sort not in SORTABLE:
        raise HTTPException(422, "bad sort")
    col = getattr(User, sort)
    stmt = select(User).order_by(desc(col) if order == "desc" else col)
    return db.execute(stmt).scalars().all()
