from pathlib import Path

from fastapi import FastAPI, HTTPException
from fastapi.responses import FileResponse

app = FastAPI()
DOCS_ROOT = Path("/srv/docs")


@app.get("/documents/{doc_path:path}")
def get_document(doc_path: str):
    target = DOCS_ROOT / doc_path
    if not target.is_file():
        raise HTTPException(404, "Not found")
    return FileResponse(target, filename=target.name)
