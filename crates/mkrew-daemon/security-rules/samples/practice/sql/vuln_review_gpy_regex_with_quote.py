import re, sqlite3
from fastapi import APIRouter, HTTPException
router = APIRouter()
@router.get("/people")
def people(name: str):
    if not re.match(r"^[A-Za-z' =-]+$", name):
        raise HTTPException(400)
    conn = sqlite3.connect("a.db")
    return conn.execute(f"SELECT * FROM people WHERE name = '{name}'").fetchall()
