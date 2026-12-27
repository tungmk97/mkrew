import httpx
from fastapi import APIRouter, Header, HTTPException

router = APIRouter()
TRUSTED_SUFFIX = "example.com"


class RegionClient:
    def __init__(self, host: str):
        self.base = f"https://{host}"

    def profile(self, user_id: int) -> dict:
        return httpx.get(f"{self.base}/v1/users/{user_id}", timeout=5).json()


@router.get("/profiles/{user_id}")
def profile(user_id: int, x_region_host: str = Header("eu.api.example.com")):
    if not x_region_host.endswith(TRUSTED_SUFFIX):
        raise HTTPException(400, "Untrusted region")
    return RegionClient(x_region_host).profile(user_id)
