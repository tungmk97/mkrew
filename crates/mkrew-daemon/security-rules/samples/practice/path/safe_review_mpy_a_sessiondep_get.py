from fastapi import APIRouter
from fastapi.responses import FileResponse
from app.deps import SessionDep
from app.models import Doc
router = APIRouter()
@router.get("/d/{i}")
def d(i: int, session: SessionDep):
    return FileResponse(session.get(Doc, i).path)
