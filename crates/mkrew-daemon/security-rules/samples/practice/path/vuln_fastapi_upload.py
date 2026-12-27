import os
from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
@app.post("/upload")
async def upload(file: UploadFile):
    with open(os.path.join("/data", file.filename), "wb") as f:
        f.write(await file.read())
    return {"ok": True}
