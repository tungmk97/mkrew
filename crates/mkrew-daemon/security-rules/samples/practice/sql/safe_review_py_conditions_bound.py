from fastapi import APIRouter, Depends
from sqlalchemy import text
from sqlalchemy.ext.asyncio import AsyncSession
from app.db import get_db
router = APIRouter()

@router.get("/orders")
async def orders(status: str | None = None, city: str | None = None, db: AsyncSession = Depends(get_db)):
    conditions = ["deleted_at IS NULL"]
    params = {}
    if status:
        conditions.append("status = :status")
        params["status"] = status
    if city:
        conditions.append("city = :city")
        params["city"] = city
    query = f"SELECT * FROM orders WHERE {' AND '.join(conditions)}"
    return (await db.execute(text(query), params)).mappings().all()
