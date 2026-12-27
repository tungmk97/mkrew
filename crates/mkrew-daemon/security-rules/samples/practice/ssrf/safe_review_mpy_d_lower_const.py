import httpx
from fastapi import APIRouter
router = APIRouter()
ollama_url = "http://ollama:11434"
@router.get("/d/{model}")
def d(model: str):
    return httpx.get(f"{ollama_url}/api/show/{model}").json()
