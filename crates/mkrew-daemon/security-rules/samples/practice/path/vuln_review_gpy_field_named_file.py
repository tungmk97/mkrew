from pathlib import Path
from fastapi import APIRouter
from pydantic import BaseModel
router = APIRouter()
DOCS = Path("docs")
class Req(BaseModel):
    file: str
@router.post("/read")
def read(body: Req):
    return (DOCS / body.file).read_text()
