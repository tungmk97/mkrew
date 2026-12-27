import asyncpg
from fastapi import APIRouter, Request

router = APIRouter()
SORT_COLUMNS = {"date": "created_at", "total": "total", "state": "status"}


@router.get("/purchases")
async def list_purchases(request: Request, customer_id: int, sort: str = "date"):
    column = SORT_COLUMNS.get(sort, "created_at")
    query = f"SELECT id, total, status FROM purchases WHERE customer_id = $1 ORDER BY {column}"
    pool: asyncpg.Pool = request.app.state.pool
    async with pool.acquire() as conn:
        records = await conn.fetch(query, customer_id)
    return [dict(record) for record in records]
