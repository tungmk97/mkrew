from fastapi import APIRouter
from fastapi.responses import HTMLResponse
from app.auth import exchange
router = APIRouter()

@router.get("/oauth/done")
async def done(code: str, state: str):
    await exchange(code, state)
    return HTMLResponse("<script>window.close()</script>")
