from fastapi import APIRouter, Form
from fastapi.responses import HTMLResponse

router = APIRouter()


@router.post("/contact")
def contact(name: str = Form(...), message: str = Form(...)):
    cleaned = message.replace("<script>", "").replace("</script>", "")
    page = "<h2>Thank you</h2><blockquote>" + cleaned + "</blockquote>"
    return HTMLResponse(page, status_code=201)
