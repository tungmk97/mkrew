from fastapi import APIRouter
from app.deps import CurrentUser, ConfigDep
import httpx
router = APIRouter()
@router.get("/d")
async def d(user: CurrentUser, cfg: ConfigDep):
    return httpx.get(f"{cfg.crm_url}/contacts/{user.id}").json()
