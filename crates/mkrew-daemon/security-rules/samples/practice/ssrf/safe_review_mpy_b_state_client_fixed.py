from fastapi import APIRouter, Request
router = APIRouter()
@router.get("/d")
async def d(request: Request, city: str):
    client = request.app.state.http_client
    return (await client.get("https://api.example.com/w", params={"q": city})).json()
