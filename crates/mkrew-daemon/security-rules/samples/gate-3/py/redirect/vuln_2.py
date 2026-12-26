from fastapi import APIRouter, Form, HTTPException
from fastapi.responses import RedirectResponse

router = APIRouter()


@router.post("/login")
def login(username: str = Form(...), return_to: str = Form("/dashboard")):
    if not username:
        raise HTTPException(401, "Missing user")
    if not return_to.startswith("/"):
        return_to = "/dashboard"
    return RedirectResponse(return_to, status_code=303)
