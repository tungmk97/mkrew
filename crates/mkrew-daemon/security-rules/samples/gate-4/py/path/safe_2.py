import shutil
import uuid
from pathlib import Path

from fastapi import APIRouter, File, HTTPException, UploadFile

router = APIRouter()
AVATARS = Path("/var/lib/portal/avatars")
EXTENSIONS = {".png", ".jpg", ".jpeg", ".webp"}


@router.post("/avatar")
def upload_avatar(picture: UploadFile = File(...)):
    suffix = Path(picture.filename or "").suffix.lower()
    if suffix not in EXTENSIONS:
        raise HTTPException(415, "unsupported image type")
    stored = AVATARS / f"{uuid.uuid4().hex}{suffix}"
    with stored.open("wb") as sink:
        shutil.copyfileobj(picture.file, sink)
    return {"avatar": stored.name}
