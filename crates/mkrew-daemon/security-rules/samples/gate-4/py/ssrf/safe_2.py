import requests
from fastapi import APIRouter, HTTPException

router = APIRouter()


@router.get("/github/users/{user_id}")
def github_user(user_id: int):
    reply = requests.get(f"https://api.github.com/user/{user_id}", timeout=5)
    if reply.status_code != 200:
        raise HTTPException(reply.status_code, "lookup failed")
    body = reply.json()
    return {"login": body["login"], "name": body.get("name")}
