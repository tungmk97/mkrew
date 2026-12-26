from sqlalchemy import select
from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
@app.get("/users")
async def users(name: str, db=Depends(get_db)):
    return (await db.scalars(select(User).where(User.name == name))).all()
