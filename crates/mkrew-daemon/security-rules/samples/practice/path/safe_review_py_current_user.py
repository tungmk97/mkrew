from pathlib import Path
from fastapi import APIRouter, UploadFile
from app.api.deps import CurrentUser
router = APIRouter()
AVATARS = Path("/data/avatars")

@router.put("/me/avatar")
async def set_avatar(current_user: CurrentUser, image: UploadFile):
    target = AVATARS / f"{current_user.id}.png"
    target.write_bytes(await image.read())
    return {"ok": True}
