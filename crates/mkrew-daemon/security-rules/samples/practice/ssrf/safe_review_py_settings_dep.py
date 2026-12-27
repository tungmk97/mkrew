from typing import Annotated
import httpx
from fastapi import APIRouter, Depends
from app.core.config import Settings, get_settings
router = APIRouter()
SettingsDep = Annotated[Settings, Depends(get_settings)]

@router.post("/ask")
async def ask(question: str, config: SettingsDep):
    async with httpx.AsyncClient(timeout=60) as client:
        r = await client.post(config.llm_url + "/v1/chat", json={"q": question})
    return r.json()
