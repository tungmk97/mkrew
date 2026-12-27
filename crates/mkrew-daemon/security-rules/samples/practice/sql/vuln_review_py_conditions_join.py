from fastapi import APIRouter, Depends
import asyncpg
from app.db import get_conn
router = APIRouter()

@router.get("/orders")
async def orders(status: str | None = None, city: str | None = None, conn: asyncpg.Connection = Depends(get_conn)):
    conditions = ["deleted_at IS NULL"]
    if status:
        conditions.append(f"status = '{status}'")
    if city:
        conditions.append(f"city = '{city}'")
    where = " AND ".join(conditions)
    return await conn.fetch(f"SELECT * FROM orders WHERE {where}")
