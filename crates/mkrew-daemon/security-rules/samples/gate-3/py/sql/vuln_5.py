from fastapi import FastAPI
from sqlalchemy import text
from sqlalchemy.ext.asyncio import async_sessionmaker, create_async_engine

app = FastAPI()
engine = create_async_engine("postgresql+asyncpg://app@db/helpdesk")
Sessions = async_sessionmaker(engine)


class TicketRepository:
    def __init__(self, session):
        self.session = session

    async def by_status(self, status: str):
        clause = "status = '{}'".format(status)
        result = await self.session.execute(text("SELECT id, title FROM tickets WHERE " + clause))
        return result.mappings().all()


@app.get("/tickets/{status}")
async def tickets(status: str):
    async with Sessions() as session:
        rows = await TicketRepository(session).by_status(status)
    return [dict(r) for r in rows]
