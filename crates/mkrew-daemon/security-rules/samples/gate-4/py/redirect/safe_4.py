from fastapi import APIRouter, Form
from fastapi.responses import RedirectResponse

router = APIRouter()


@router.post("/tickets/{ticket_id}/reply")
def reply(ticket_id: int, message: str = Form(...)):
    anchor = "latest" if message.strip() else "compose"
    return RedirectResponse(f"/tickets/{ticket_id}#{anchor}", status_code=303)
