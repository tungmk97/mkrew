import pyodbc
from fastapi import APIRouter
from pydantic import BaseModel

router = APIRouter()


class SkuList(BaseModel):
    skus: list[str]


@router.post("/stock/lookup")
def lookup(body: SkuList):
    if not body.skus:
        return []
    marks = ",".join("?" for _ in body.skus)
    with pyodbc.connect("DSN=Inventory") as connection:
        cursor = connection.cursor()
        cursor.execute(f"SELECT sku, qty FROM stock WHERE sku IN ({marks})", body.skus)
        return [{"sku": sku, "qty": qty} for sku, qty in cursor.fetchall()]
