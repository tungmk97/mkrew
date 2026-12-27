from sqlalchemy import text
from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
@app.get("/users")
async def users(name: str, db=Depends(get_db)):
    rows = await db.execute(text("SELECT * FROM users WHERE name = :name"), {"name": name})
    return rows.all()
