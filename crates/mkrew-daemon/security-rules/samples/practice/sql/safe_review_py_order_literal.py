from fastapi import APIRouter, Depends
import asyncpg
from app.db import get_conn
router = APIRouter()

@router.get("/events")
async def events(desc: str = "yes", conn: asyncpg.Connection = Depends(get_conn)):
    direction = "DESC" if desc == "yes" else "ASC"
    return await conn.fetch(f"SELECT * FROM events ORDER BY created_at {direction}")
