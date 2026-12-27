import os

from fastapi import FastAPI, HTTPException, Query
from fastapi.responses import FileResponse

app = FastAPI()
EXPORT_DIR = "/srv/exports"


@app.get("/exports")
def download_export(name: str = Query(...)):
    full_path = os.path.join(EXPORT_DIR, name)
    if not full_path.startswith(EXPORT_DIR):
        raise HTTPException(403, "Forbidden")
    if not os.path.exists(full_path):
        raise HTTPException(404, "Missing export")
    return FileResponse(full_path, filename="export.csv")
