import requests
from fastapi import APIRouter, Form, HTTPException

router = APIRouter()
VERIFY_URL = "https://captcha.example.com/siteverify"


@router.post("/contact")
def contact(message: str = Form(...), captcha: str = Form(...)):
    check = requests.post(VERIFY_URL, data={"response": captcha}, timeout=5).json()
    if not check.get("success"):
        raise HTTPException(400, "captcha failed")
    return {"received": len(message)}
