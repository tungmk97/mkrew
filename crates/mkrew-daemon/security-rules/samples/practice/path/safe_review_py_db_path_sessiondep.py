from typing import Annotated
from fastapi import APIRouter, Depends, HTTPException
from fastapi.responses import FileResponse
from sqlmodel import Session
from app.db import get_session
from app.models import Document
SessionDep = Annotated[Session, Depends(get_session)]
router = APIRouter()

@router.get("/documents/{document_id}/file")
def download(document_id: int, session: SessionDep):
    doc = session.get(Document, document_id)
    if not doc:
        raise HTTPException(404)
    return FileResponse(doc.storage_path, filename=doc.name)
