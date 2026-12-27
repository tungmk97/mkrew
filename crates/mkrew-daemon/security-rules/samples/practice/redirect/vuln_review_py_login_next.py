from fastapi import APIRouter, Form
from fastapi.responses import RedirectResponse
router = APIRouter()

@router.post("/login")
async def login(username: str = Form(), password: str = Form(), next: str = Form("/")):
    resp = RedirectResponse(url=next or "/", status_code=303)
    resp.set_cookie("sid", username)
    return resp
