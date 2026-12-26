import requests
from fastapi import APIRouter
router = APIRouter()

@router.get("/repos/{owner}/{repo}")
def repo(owner: str, repo: str):
    r = requests.get(f"https://api.github.com/repos/{owner}/{repo}", timeout=5)
    return r.json()
