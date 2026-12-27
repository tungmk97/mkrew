import os, uuid
from fastapi import FastAPI, UploadFile
app = FastAPI()

@app.post("/upload")
async def upload(file: UploadFile):
    ext = os.path.splitext(file.filename)[1].lower()
    if ext not in (".pdf", ".docx"):
        return {"error": "type"}
    path = os.path.join("uploads", f"{uuid.uuid4()}{ext}")
    with open(path, "wb") as f:
        f.write(await file.read())
    return {"path": path}
