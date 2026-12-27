from urllib.parse import urlencode

from fastapi import APIRouter
from fastapi.responses import RedirectResponse

router = APIRouter()
AUTHORIZE = "https://id.example.com/oauth/authorize"


@router.get("/connect")
def connect(state: str, login_hint: str = ""):
    query = urlencode(
        {"client_id": "portal", "response_type": "code", "state": state, "login_hint": login_hint}
    )
    return RedirectResponse(f"{AUTHORIZE}?{query}")
