import shutil
from pathlib import Path

from fastapi import APIRouter, File, HTTPException, UploadFile

router = APIRouter()
UPLOAD_DIR = Path("/var/app/avatars")


@router.post("/avatars")
def upload_avatar(image: UploadFile = File(...)):
    if not image.filename.lower().endswith((".png", ".jpg")):
        raise HTTPException(415, "PNG or JPG only")
    destination = UPLOAD_DIR / image.filename
    with destination.open("wb") as handle:
        shutil.copyfileobj(image.file, handle)
    return {"stored": destination.name}
