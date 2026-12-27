import os
from fastapi import APIRouter, HTTPException
from fastapi.responses import FileResponse
from app.core.config import settings
router = APIRouter()

@router.get("/media")
def media(path: str):
    if ".." in path:
        raise HTTPException(status_code=400, detail="Invalid path")
    full = os.path.join(settings.MEDIA_ROOT, path)
    if not os.path.exists(full):
        raise HTTPException(status_code=404)
    return FileResponse(full)
