from fastapi import APIRouter, Depends
from fastapi.responses import FileResponse
from sqlalchemy.orm import Session
from app.deps import get_db
from app.models import Doc
router = APIRouter()
@router.get("/d/{i}")
def d(i: int, db: Session = Depends(get_db)):
    return FileResponse(db.get(Doc, i).path)
