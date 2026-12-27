import os

import aiofiles
from fastapi import APIRouter, Cookie, HTTPException

router = APIRouter()
THEMES = "/srv/web/themes"


async def load_theme(name: str) -> str:
    cleaned = name.replace("../", "")
    async with aiofiles.open(os.path.join(THEMES, cleaned), encoding="utf-8") as fh:
        return await fh.read()


@router.get("/preferences/theme")
async def current_theme(theme: str = Cookie("light.json")):
    try:
        return {"theme": await load_theme(theme)}
    except FileNotFoundError:
        raise HTTPException(404, "unknown theme")
