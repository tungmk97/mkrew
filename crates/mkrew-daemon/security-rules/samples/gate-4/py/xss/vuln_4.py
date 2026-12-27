import html

from fastapi import APIRouter
from fastapi.responses import HTMLResponse

router = APIRouter()


@router.get("/u/{username}", response_class=HTMLResponse)
def profile(username: str, website: str = ""):
    display_name = username
    title = html.escape(display_name)
    return f"""<html><head><title>{title}</title></head>
<body><h1>{title}</h1>
<p>Website: {website}</p></body></html>"""
