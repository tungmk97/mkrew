from fastapi import APIRouter, HTTPException
from fastapi.responses import RedirectResponse

router = APIRouter()


@router.get("/out")
def outbound(url: str):
    if not url.startswith("https://"):
        raise HTTPException(400, "insecure link")
    return RedirectResponse(url)
