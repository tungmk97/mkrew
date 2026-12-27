from fastapi.responses import HTMLResponse
from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
@app.get("/hello", response_class=HTMLResponse)
def hello(name: str):
    return HTMLResponse(f"<h1>Hello {name}</h1>")
