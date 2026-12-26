import httpx
from fastapi import APIRouter, Cookie

router = APIRouter()


@router.get("/account/usage")
async def usage(api_node: str = Cookie("node1"), month: int = 1):
    url = f"http://{api_node}.internal.local/usage"
    async with httpx.AsyncClient(timeout=5) as client:
        response = await client.get(url, params={"month": month})
    return response.json()
