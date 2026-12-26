import asyncpg
from fastapi import APIRouter, Query

router = APIRouter()
SORT_COLUMNS = {"newest": "created_at DESC", "email": "email ASC"}


@router.get("/customers")
async def list_customers(country: str, sort: str = Query("newest")):
    order_by = SORT_COLUMNS.get(sort, "created_at DESC")
    conn = await asyncpg.connect("postgresql://app@db/crm")
    try:
        rows = await conn.fetch(
            f"SELECT id, email FROM customers WHERE country = $1 ORDER BY {order_by} LIMIT 100",
            country,
        )
    finally:
        await conn.close()
    return [dict(row) for row in rows]
