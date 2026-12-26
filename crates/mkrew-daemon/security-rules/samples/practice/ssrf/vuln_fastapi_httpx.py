import httpx
from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
@app.get("/preview")
async def preview(url: str):
    async with httpx.AsyncClient() as client:
        r = await client.get(url)
    return {"text": r.text}
