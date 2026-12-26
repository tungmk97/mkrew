import os, shutil
from fastapi import FastAPI, UploadFile
app = FastAPI()
UPLOAD_DIR = "uploads"

@app.post("/upload")
async def upload(file: UploadFile):
    file_path = os.path.join(UPLOAD_DIR, file.filename)
    with open(file_path, "wb") as buffer:
        shutil.copyfileobj(file.file, buffer)
    return {"filename": file.filename}
