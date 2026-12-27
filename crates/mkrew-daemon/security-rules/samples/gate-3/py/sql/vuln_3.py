import psycopg
from fastapi import FastAPI, HTTPException
from pydantic import BaseModel

app = FastAPI()


class Credentials(BaseModel):
    username: str
    password_hash: str


@app.post("/session")
def open_session(creds: Credentials):
    if "'" in creds.password_hash:
        raise HTTPException(400, "Invalid characters")
    with psycopg.connect("dbname=accounts") as conn:
        row = conn.execute(
            "SELECT id FROM users WHERE username = '%s' AND password_hash = '%s'"
            % (creds.username, creds.password_hash)
        ).fetchone()
    if row is None:
        raise HTTPException(401, "Bad credentials")
    return {"user_id": row[0]}
