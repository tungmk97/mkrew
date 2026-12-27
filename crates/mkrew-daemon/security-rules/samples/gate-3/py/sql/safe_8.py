import asyncpg
from fastapi import FastAPI, Header, HTTPException

app = FastAPI()
TABLES = {"web": "events_web", "mobile": "events_mobile"}


@app.get("/events/count")
async def count_events(kind: str, x_platform: str = Header("web")):
    table = TABLES.get(x_platform)
    if table is None:
        raise HTTPException(400, "Unknown platform")
    conn = await asyncpg.connect("postgresql://app@db/metrics")
    try:
        total = await conn.fetchval(f"SELECT count(*) FROM {table} WHERE kind = $1", kind)
    finally:
        await conn.close()
    return {"total": total}
