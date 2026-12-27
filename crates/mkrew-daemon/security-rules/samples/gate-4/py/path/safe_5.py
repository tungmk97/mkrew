import json
from pathlib import Path

from fastapi import APIRouter
from pydantic import BaseModel

router = APIRouter()
SETTINGS_DIR = Path("/etc/portal/users")


class Settings(BaseModel):
    locale: str
    compact: bool = False


@router.put("/users/{user_id}/settings")
def save_settings(user_id: int, settings: Settings):
    path = SETTINGS_DIR / f"{user_id}.json"
    path.write_text(json.dumps(settings.model_dump()), encoding="utf-8")
    return {"ok": True}
