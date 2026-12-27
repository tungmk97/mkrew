import psycopg
from fastapi import APIRouter, HTTPException
from psycopg import sql
from pydantic import BaseModel

router = APIRouter()
EDITABLE = {"display_name", "timezone", "bio"}


class Change(BaseModel):
    field: str
    value: str


@router.patch("/users/{user_id}")
def update_user(user_id: int, change: Change):
    if change.field not in EDITABLE:
        raise HTTPException(400, "Field not editable")
    statement = sql.SQL("UPDATE users SET {} = %s WHERE id = %s").format(
        sql.Identifier(change.field)
    )
    with psycopg.connect("dbname=accounts") as conn:
        conn.execute(statement, (change.value, user_id))
    return {"updated": change.field}
