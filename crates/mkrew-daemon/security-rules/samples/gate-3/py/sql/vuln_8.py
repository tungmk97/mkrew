import psycopg
from fastapi import APIRouter, Cookie, HTTPException
from psycopg import sql

router = APIRouter()


@router.delete("/cart/items")
def remove_items(ids: str, cart_id: str = Cookie(...)):
    if not cart_id.isdigit():
        raise HTTPException(400, "Bad cart")
    statement = sql.SQL("DELETE FROM cart_items WHERE cart_id = {cart} AND id IN ({ids})").format(
        cart=sql.Literal(int(cart_id)),
        ids=sql.SQL(ids),
    )
    with psycopg.connect("dbname=shop") as conn:
        removed = conn.execute(statement).rowcount
    return {"removed": removed}
