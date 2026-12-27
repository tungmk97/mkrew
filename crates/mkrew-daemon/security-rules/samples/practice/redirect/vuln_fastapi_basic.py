from fastapi.responses import RedirectResponse
from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
@app.get("/login/done")
def done(next: str = "/"):
    return RedirectResponse(next)
