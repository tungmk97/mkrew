from fastapi import FastAPI, Request
from fastapi.responses import HTMLResponse
app = FastAPI()

def page(title: str, message: str) -> str:
    return f"<html><head><title>{title}</title></head><body>{message}</body></html>"

@app.get("/auth/callback")
async def callback(request: Request):
    error = request.query_params.get("error_description")
    if error:
        return HTMLResponse(page("Login failed", error), status_code=400)
    return HTMLResponse(page("OK", "You can close this window"))
