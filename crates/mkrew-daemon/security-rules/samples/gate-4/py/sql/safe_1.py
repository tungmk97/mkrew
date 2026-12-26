from fastapi import APIRouter, Depends
from sqlalchemy import text
from sqlalchemy.orm import Session

from .database import get_session

router = APIRouter()


@router.get("/catalog/search")
def search_catalog(q: str, session: Session = Depends(get_session)):
    statement = text("SELECT id, name, price FROM products WHERE name ILIKE :pattern")
    rows = session.execute(statement, {"pattern": f"%{q}%"}).mappings().all()
    return [dict(row) for row in rows]
