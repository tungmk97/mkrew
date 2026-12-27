import pyodbc
from fastapi import APIRouter, Header, HTTPException

router = APIRouter(prefix="/billing")
DSN = "DSN=billing;Trusted_Connection=yes"


@router.get("/invoices")
def invoices(x_tenant: str = Header(...)):
    if x_tenant.lower().startswith(("drop", "delete", "update")):
        raise HTTPException(400, "Rejected")
    sql = "SELECT number, total FROM invoices WHERE tenant = '" + x_tenant + "'"
    connection = pyodbc.connect(DSN)
    try:
        rows = connection.cursor().execute(sql).fetchall()
    finally:
        connection.close()
    return [{"number": r.number, "total": float(r.total)} for r in rows]
