from fastapi import APIRouter, Depends
from sqlalchemy import text
from sqlalchemy.orm import Session

from .database import get_session

router = APIRouter()


@router.get("/products/search")
def search_products(q: str, session: Session = Depends(get_session)):
    statement = text(f"SELECT id, name, price FROM products WHERE name ILIKE '%{q}%'")
    rows = session.execute(statement).mappings().all()
    return [dict(row) for row in rows]
