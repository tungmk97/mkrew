from fastapi import APIRouter, Depends
from fastapi.responses import FileResponse
from sqlalchemy.orm import Session
from app import crud
from app.deps import get_db
router = APIRouter()
@router.get("/d/{slug}")
def d(slug: str, db: Session = Depends(get_db)):
    doc = crud.get_document(db, slug)
    return FileResponse(doc.path)
