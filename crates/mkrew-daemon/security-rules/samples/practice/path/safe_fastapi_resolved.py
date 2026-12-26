from pathlib import Path
from fastapi import HTTPException
from fastapi.responses import FileResponse
from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
ROOT = Path("/data").resolve()
@app.get("/files/{name:path}")
def get_file(name: str):
    target = (ROOT / name).resolve()
    if not target.is_relative_to(ROOT):
        raise HTTPException(404)
    return FileResponse(target)
