from pathlib import Path
from fastapi.responses import FileResponse
from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
@app.get("/files/{name:path}")
def get_file(name: str):
    return FileResponse(Path("/data") / name)
