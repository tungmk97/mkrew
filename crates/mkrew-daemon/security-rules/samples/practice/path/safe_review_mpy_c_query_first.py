from fastapi import APIRouter, Depends
from fastapi.responses import FileResponse
from sqlalchemy.orm import Session
from app.deps import get_db
from app.models import Doc
router = APIRouter()
@router.get("/d/{slug}")
def d(slug: str, db: Session = Depends(get_db)):
    doc = db.query(Doc).filter(Doc.slug == slug).first()
    return FileResponse(doc.path)
