import requests
from fastapi import APIRouter, HTTPException

router = APIRouter()
API_ROOT = "https://api.partner.example"


@router.get("/partner/proxy")
def partner_proxy(path: str):
    target = API_ROOT + path
    if not target.startswith(API_ROOT):
        raise HTTPException(400, "bad path")
    upstream = requests.get(target, timeout=8, allow_redirects=False)
    return {"status": upstream.status_code, "data": upstream.text}
