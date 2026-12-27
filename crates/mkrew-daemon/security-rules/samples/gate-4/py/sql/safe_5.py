from fastapi import APIRouter, Depends
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from .database import get_async_session
from .models import Ticket

router = APIRouter()


@router.get("/tickets")
async def tickets(
    status: str | None = None,
    term: str | None = None,
    db: AsyncSession = Depends(get_async_session),
):
    stmt = select(Ticket.id, Ticket.title)
    if status:
        stmt = stmt.where(Ticket.status == status)
    if term:
        stmt = stmt.where(Ticket.title.contains(term, autoescape=True))
    result = await db.execute(stmt.limit(50))
    return [{"id": row.id, "title": row.title} for row in result]
