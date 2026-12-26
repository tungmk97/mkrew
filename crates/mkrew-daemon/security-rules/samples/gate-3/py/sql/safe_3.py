import pyodbc
from fastapi import APIRouter, Query

router = APIRouter(prefix="/billing")
DSN = "DSN=billing;Trusted_Connection=yes"


@router.get("/invoices")
def invoices(number: list[str] = Query(..., max_length=50)):
    placeholders = ",".join("?" for _ in number)
    sql = f"SELECT number, total FROM invoices WHERE number IN ({placeholders})"
    connection = pyodbc.connect(DSN)
    try:
        rows = connection.cursor().execute(sql, number).fetchall()
    finally:
        connection.close()
    return [{"number": r.number, "total": float(r.total)} for r in rows]
