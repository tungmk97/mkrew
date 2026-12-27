import sqlite3

from fastapi import APIRouter, Cookie

router = APIRouter()
_cache: dict[str, dict] = {}


def select_prefs(visitor: str) -> dict:
    if visitor not in _cache:
        with sqlite3.connect("prefs.db") as db:
            rows = db.execute("SELECT key, value FROM prefs WHERE visitor = ?", (visitor,))
            _cache[visitor] = dict(rows.fetchall())
    return _cache[visitor]


@router.get("/settings")
def settings(visitor_id: str = Cookie(...)):
    return select_prefs(visitor_id)
