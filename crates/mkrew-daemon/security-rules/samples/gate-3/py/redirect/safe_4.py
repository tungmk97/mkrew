from urllib.parse import urlencode

from fastapi import APIRouter
from fastapi.responses import RedirectResponse

router = APIRouter()
AUTHORIZE_URL = "https://accounts.google.com/o/oauth2/v2/auth"


@router.get("/oauth/start")
def start(state: str, login_hint: str = ""):
    query = urlencode({
        "client_id": "web-app",
        "response_type": "code",
        "scope": "openid email",
        "state": state,
        "login_hint": login_hint,
    })
    return RedirectResponse(f"{AUTHORIZE_URL}?{query}")
