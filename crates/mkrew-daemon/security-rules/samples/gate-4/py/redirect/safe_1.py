from fastapi import APIRouter
from fastapi.responses import RedirectResponse

router = APIRouter()
DESTINATIONS = {"home": "/", "orders": "/account/orders", "billing": "/account/billing"}


@router.get("/signout")
def signout(next: str = "home"):
    response = RedirectResponse(DESTINATIONS.get(next, "/"), status_code=302)
    response.delete_cookie("session")
    return response
