from fastapi import APIRouter
from fastapi.responses import HTMLResponse
router = APIRouter()

@router.get("/unsubscribe", response_class=HTMLResponse)
async def unsubscribe(email: str):
    html = f"""
    <html><body><p>{email} has been unsubscribed.</p></body></html>
    """
    return HTMLResponse(content=html, status_code=200)
