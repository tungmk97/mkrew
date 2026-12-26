from pathlib import Path

from fastapi import FastAPI, HTTPException
from fastapi.responses import FileResponse
from sqlalchemy import create_engine, text

app = FastAPI()
engine = create_engine("sqlite:///./files.db")
STORE = Path("/srv/blobstore")


@app.get("/attachments/{attachment_id}")
def attachment(attachment_id: int):
    query = text("SELECT digest, title FROM attachments WHERE id = :id")
    with engine.connect() as conn:
        row = conn.execute(query, {"id": attachment_id}).first()
    if row is None:
        raise HTTPException(404, "Unknown attachment")
    return FileResponse(
        STORE / row.digest,
        filename=row.title,
        media_type="application/octet-stream",
    )
