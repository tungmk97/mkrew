import pyodbc
from fastapi import APIRouter, Header, HTTPException

router = APIRouter()
CONN_STR = "DSN=Inventory"
BLOCKED = ("drop", "delete", "update", "insert")


@router.get("/stock")
def stock_levels(x_warehouse: str = Header(...)):
    if any(word in x_warehouse.lower() for word in BLOCKED):
        raise HTTPException(400, "rejected")
    with pyodbc.connect(CONN_STR) as connection:
        cursor = connection.cursor()
        cursor.execute("SELECT sku, qty FROM stock WHERE warehouse = '" + x_warehouse + "'")
        return [{"sku": sku, "qty": qty} for sku, qty in cursor.fetchall()]
