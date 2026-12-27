import asyncpg
from fastapi import APIRouter, Request

router = APIRouter()


@router.get("/orders")
async def list_orders(request: Request, customer_id: int, sort: str = "created_at"):
    pool: asyncpg.Pool = request.app.state.pool
    query = "SELECT id, total, created_at FROM orders WHERE customer_id = $1 ORDER BY " + sort
    async with pool.acquire() as conn:
        records = await conn.fetch(query, customer_id)
    return [dict(record) for record in records]
