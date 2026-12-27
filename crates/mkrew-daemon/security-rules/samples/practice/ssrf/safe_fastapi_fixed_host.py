import httpx
from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
@app.get("/items/{item_id}")
async def item(item_id: int):
    async with httpx.AsyncClient(base_url="https://api.example.com") as client:
        r = await client.get(f"/items/{item_id}")
    return r.json()
