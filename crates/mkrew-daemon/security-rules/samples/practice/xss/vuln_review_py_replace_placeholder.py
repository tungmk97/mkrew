from pathlib import Path
from fastapi import APIRouter
from fastapi.responses import HTMLResponse
router = APIRouter()
INDEX = Path("static/index.html").read_text()

@router.get("/app")
def app_page(theme: str = "light"):
    return HTMLResponse(INDEX.replace("__THEME__", theme))
