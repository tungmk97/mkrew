from fastapi import APIRouter, Depends, Form
from fastapi.responses import RedirectResponse
from sqlalchemy.orm import Session

from .database import get_session
from .models import Comment

router = APIRouter()


@router.post("/posts/{post_id}/comments")
def add_comment(
    post_id: int,
    text: str = Form(...),
    redirect_url: str = Form(""),
    session: Session = Depends(get_session),
):
    session.add(Comment(post_id=post_id, text=text))
    session.commit()
    target = redirect_url or f"/posts/{post_id}"
    return RedirectResponse(target, status_code=303)
