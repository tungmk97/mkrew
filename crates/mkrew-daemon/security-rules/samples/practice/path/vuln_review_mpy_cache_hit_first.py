from pathlib import Path
from fastapi import APIRouter
router = APIRouter()
cache = {}
@router.get("/p")
def p(name: str):
    if name in cache:
        return cache[name]
    cache[name] = (Path("/data") / name).read_text()
    return cache[name]
