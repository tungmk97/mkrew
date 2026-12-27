import shutil
import uuid
from pathlib import Path

from fastapi import APIRouter, File, HTTPException, UploadFile

router = APIRouter()
UPLOAD_DIR = Path("/var/app/avatars")
EXTENSIONS = {"image/png": ".png", "image/jpeg": ".jpg"}


@router.post("/avatars")
def upload_avatar(image: UploadFile = File(...)):
    extension = EXTENSIONS.get(image.content_type)
    if extension is None:
        raise HTTPException(415, "PNG or JPG only")
    destination = UPLOAD_DIR / f"{uuid.uuid4().hex}{extension}"
    with destination.open("wb") as handle:
        shutil.copyfileobj(image.file, handle)
    return {"stored": destination.name}
