from fastapi import APIRouter, Request
router = APIRouter()

@router.get("/rates")
async def rates(request: Request, currency: str = "EUR"):
    client = request.app.state.http_client
    base = request.app.state.rates_url
    r = await client.get(f"{base}/latest", params={"base": currency})
    return r.json()
