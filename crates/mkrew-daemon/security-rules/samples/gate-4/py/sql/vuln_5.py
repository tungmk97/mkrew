from fastapi import APIRouter, Depends
from pydantic import BaseModel
from sqlalchemy import select, text
from sqlalchemy.ext.asyncio import AsyncSession

from .database import get_async_session
from .models import Ticket

router = APIRouter()


class TicketFilter(BaseModel):
    status: str
    assignee_expr: str | None = None


@router.post("/tickets/filter")
async def filter_tickets(f: TicketFilter, db: AsyncSession = Depends(get_async_session)):
    stmt = select(Ticket.id, Ticket.title).where(Ticket.status == f.status)
    if f.assignee_expr:
        stmt = stmt.where(text(f"assignee = '{f.assignee_expr}'"))
    result = await db.execute(stmt.limit(50))
    return [{"id": row.id, "title": row.title} for row in result]
