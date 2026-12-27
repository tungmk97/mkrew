from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
@app.get("/orders")
async def orders(sort: str = Query("id"), conn=Depends(get_conn)):
    return await conn.fetch(f"SELECT * FROM orders ORDER BY {sort}")
