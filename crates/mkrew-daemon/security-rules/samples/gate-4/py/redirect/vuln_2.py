from fastapi import APIRouter, Form, HTTPException
from fastapi.responses import RedirectResponse

from .auth import verify_password

router = APIRouter()


@router.post("/login")
def login(username: str = Form(...), password: str = Form(...), return_to: str = Form("/home")):
    token = verify_password(username, password)
    if token is None:
        raise HTTPException(401, "wrong credentials")
    if not return_to.startswith("/"):
        return_to = "/home"
    response = RedirectResponse(return_to, status_code=303)
    response.set_cookie("session", token, httponly=True, secure=True)
    return response
