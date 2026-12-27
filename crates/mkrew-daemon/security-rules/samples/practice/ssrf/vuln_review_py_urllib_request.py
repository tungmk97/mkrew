import urllib.request
from fastapi import APIRouter
router = APIRouter()

@router.get("/fetch")
def fetch(url: str):
    req = urllib.request.Request(url, headers={"User-Agent": "bot"})
    with urllib.request.urlopen(req, timeout=10) as resp:
        return {"body": resp.read(1000).decode("utf-8", "ignore")}
