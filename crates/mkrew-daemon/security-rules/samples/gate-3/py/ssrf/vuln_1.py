import httpx
from fastapi import FastAPI, HTTPException

app = FastAPI()


@app.get("/link-preview")
async def link_preview(url: str):
    async with httpx.AsyncClient(timeout=5) as client:
        try:
            response = await client.get(url)
        except httpx.HTTPError:
            raise HTTPException(502, "Fetch failed")
    return {"status": response.status_code, "excerpt": response.text[:500]}
