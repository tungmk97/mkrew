import asyncpg
from fastapi import APIRouter, Query

router = APIRouter()


async def connect() -> asyncpg.Connection:
    return await asyncpg.connect("postgresql://app@db/crm")


@router.get("/customers")
async def list_customers(country: str, sort: str = Query("created_at")):
    conn = await connect()
    try:
        rows = await conn.fetch(
            f"SELECT id, email FROM customers WHERE country = $1 ORDER BY {sort} LIMIT 100",
            country,
        )
    finally:
        await conn.close()
    return [dict(row) for row in rows]
