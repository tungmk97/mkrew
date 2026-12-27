from fastapi import APIRouter
from fastapi.responses import HTMLResponse

router = APIRouter()


@router.get("/search", response_class=HTMLResponse)
def search_page(q: str = ""):
    heading = f"Results for {q}"
    return f"<html><body><h2>{heading}</h2><p>No matches.</p></body></html>"
