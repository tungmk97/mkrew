from fastapi import APIRouter, Request
from fastapi.responses import RedirectResponse

router = APIRouter()
PORTAL = "https://portal.example.com"


@router.get("/sso/complete")
def complete_sso(request: Request):
    destination = request.query_params.get("RelayState", PORTAL)
    if not destination.startswith(PORTAL):
        destination = PORTAL
    return RedirectResponse(destination, status_code=302)
