import requests
from fastapi import APIRouter

router = APIRouter()


@router.get("/link-preview")
def link_preview(url: str):
    response = requests.get(url, timeout=5)
    return {"status": response.status_code, "snippet": response.text[:500]}
