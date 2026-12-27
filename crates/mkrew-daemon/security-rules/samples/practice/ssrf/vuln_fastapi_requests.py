import requests
from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
@app.get("/preview")
def preview(url: str):
    return {"text": requests.get(url, timeout=5).text}
