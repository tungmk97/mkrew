import requests
from fastapi import APIRouter
router = APIRouter()
@router.get("/p")
def p(url: str, q: str = ""):
    return requests.get(url, {"q": q}).json()
