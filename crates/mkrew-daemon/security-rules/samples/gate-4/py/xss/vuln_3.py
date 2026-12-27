from fastapi import APIRouter, HTTPException
from fastapi.responses import HTMLResponse

router = APIRouter()


@router.get("/error", response_class=HTMLResponse)
def error_page(message: str = "Something went wrong"):
    if "<script" in message:
        raise HTTPException(400, "invalid message")
    return HTMLResponse("<div class='alert'>" + message + "</div>", status_code=200)
