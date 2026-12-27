from fastapi import APIRouter, Depends
from sqlalchemy import text
from sqlalchemy.ext.asyncio import AsyncSession
from app.db import get_db
router = APIRouter()

class ReportRepository:
    def __init__(self, db: AsyncSession):
        self.db = db

    async def by_department(self, department: str):
        query = text(f"SELECT * FROM reports WHERE department = '{department}'")
        return (await self.db.execute(query)).mappings().all()

@router.get("/reports")
async def reports(department: str, db: AsyncSession = Depends(get_db)):
    repo = ReportRepository(db)
    return await repo.by_department(department)
