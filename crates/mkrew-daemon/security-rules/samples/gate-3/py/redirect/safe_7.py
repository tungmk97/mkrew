import httpx
from fastapi import FastAPI, HTTPException
from fastapi.responses import RedirectResponse

app = FastAPI()
billing = httpx.AsyncClient(base_url="https://billing.example.com", timeout=5)


@app.get("/billing/portal/{customer_id}")
async def portal(customer_id: int):
    response = await billing.post("/portal-sessions", json={"customer": customer_id})
    if response.is_error:
        raise HTTPException(502, "Billing unavailable")
    return RedirectResponse(response.json()["url"], status_code=303)
