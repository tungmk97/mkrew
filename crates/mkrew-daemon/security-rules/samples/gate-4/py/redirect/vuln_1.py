from fastapi import APIRouter
from fastapi.responses import RedirectResponse

router = APIRouter()


@router.get("/logout")
def logout(next: str = "/"):
    response = RedirectResponse(url=next, status_code=302)
    response.delete_cookie("session")
    return response
