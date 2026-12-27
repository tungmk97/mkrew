from fastapi import APIRouter
from fastapi.responses import RedirectResponse
from app.core.config import settings
from app.auth import google_exchange, create_token
router = APIRouter()

@router.get("/auth/google/callback")
async def callback(code: str):
    user = await google_exchange(code)
    token = create_token(user.id)
    return RedirectResponse(f"{settings.FRONTEND_URL}/auth/complete?token={token}")
