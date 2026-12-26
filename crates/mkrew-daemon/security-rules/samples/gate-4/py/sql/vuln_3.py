import psycopg
from fastapi import APIRouter, Form, HTTPException

router = APIRouter()
DSN = "dbname=portal"


def find_account(email: str, pin: str):
    with psycopg.connect(DSN) as conn:
        return conn.execute(
            "SELECT id, role FROM accounts WHERE email = '%s' AND pin = %%s" % email, (pin,)
        ).fetchone()


@router.post("/login")
def login(email: str = Form(...), pin: str = Form(...)):
    if "@" not in email:
        raise HTTPException(400, "invalid email")
    account = find_account(email, pin)
    if account is None:
        raise HTTPException(401)
    return {"id": account[0], "role": account[1]}
