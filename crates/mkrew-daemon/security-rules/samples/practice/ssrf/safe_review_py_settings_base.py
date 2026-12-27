import httpx
from fastapi import APIRouter
from app.core.config import settings
router = APIRouter()

@router.get("/proxy/users/{user_id}")
async def get_user(user_id: str):
    async with httpx.AsyncClient() as client:
        r = await client.get(f"{settings.USER_SERVICE_URL}/users/{user_id}")
    return r.json()
