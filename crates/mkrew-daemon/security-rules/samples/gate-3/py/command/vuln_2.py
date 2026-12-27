import os

from fastapi import FastAPI, HTTPException
from pydantic import BaseModel

app = FastAPI()
BLOCKED = (";", "&&", "/")


class ArchiveRequest(BaseModel):
    label: str


@app.post("/archives", status_code=202)
def create_archive(body: ArchiveRequest):
    for token in BLOCKED:
        if token in body.label:
            raise HTTPException(400, "Invalid label")
    status = os.system(f"tar -czf /var/backups/{body.label}.tar.gz /srv/app/data")
    if status != 0:
        raise HTTPException(500, "Archive failed")
    return {"label": body.label}
