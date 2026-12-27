from pathlib import Path
from fastapi import APIRouter
router = APIRouter()
cache = {}
@router.get("/p")
def p(name: str):
    if name not in cache:
        text = (Path("/data") / name).read_text()
        cache[name] = text
        return text
    return cache[name]
