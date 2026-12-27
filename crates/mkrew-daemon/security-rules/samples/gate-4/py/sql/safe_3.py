import psycopg
from fastapi import APIRouter, Query
from psycopg import sql

router = APIRouter()
TABLES = ("events", "audit_events")


@router.get("/activity")
def activity(actor: str, table: str = Query("events", pattern="^(events|audit_events)$")):
    query = sql.SQL("SELECT at, action FROM {} WHERE actor = %s LIMIT 100").format(
        sql.Identifier(table if table in TABLES else TABLES[0])
    )
    with psycopg.connect("dbname=portal") as conn:
        rows = conn.execute(query, (actor,)).fetchall()
    return [{"at": at, "action": action} for at, action in rows]
