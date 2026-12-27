from fastapi import FastAPI
from pydantic import BaseModel
from sqlalchemy import Column, Integer, String, select
from sqlalchemy.ext.asyncio import async_sessionmaker, create_async_engine
from sqlalchemy.orm import declarative_base

app = FastAPI()
Base = declarative_base()
Sessions = async_sessionmaker(create_async_engine("postgresql+asyncpg://app@db/helpdesk"))


class Ticket(Base):
    __tablename__ = "tickets"
    id = Column(Integer, primary_key=True)
    status = Column(String)
    title = Column(String)


class Filters(BaseModel):
    status: str | None = None
    text: str | None = None


@app.post("/tickets/search")
async def search(filters: Filters):
    stmt = select(Ticket)
    if filters.status:
        stmt = stmt.where(Ticket.status == filters.status)
    if filters.text:
        stmt = stmt.where(Ticket.title.contains(filters.text))
    async with Sessions() as session:
        found = (await session.scalars(stmt.limit(50))).all()
    return [{"id": t.id, "title": t.title} for t in found]
