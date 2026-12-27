from fastapi import APIRouter, Depends
from pydantic import BaseModel
from sqlalchemy import text
from sqlalchemy.ext.asyncio import AsyncSession
from app.db import get_db

router = APIRouter()

class ListParams(BaseModel):
    sort: str = "id"
    order: str = "asc"
    limit: int = 50

@router.get("/users")
async def list_users(params: ListParams = Depends(), db: AsyncSession = Depends(get_db)):
    sql = f"SELECT id, email FROM users ORDER BY {params.sort} {params.order} LIMIT {params.limit}"
    result = await db.execute(text(sql))
    return result.mappings().all()
