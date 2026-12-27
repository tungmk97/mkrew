from fastapi import APIRouter, Request
import httpx
router = APIRouter()
@router.get("/d")
def d(request: Request):
    return httpx.get(request.app.state.rates_url).json()
