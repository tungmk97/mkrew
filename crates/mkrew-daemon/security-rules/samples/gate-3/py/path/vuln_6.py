import os

from fastapi import FastAPI, Form, HTTPException

app = FastAPI()
TRASH_ROOT = "/srv/storage/trash"


@app.post("/trash/purge")
def purge(filename: str = Form(...), folder: str = Form(...)):
    if os.path.basename(filename) != filename:
        raise HTTPException(400, "Bad filename")
    victim = os.path.join(TRASH_ROOT, folder, filename)
    if not os.path.isfile(victim):
        raise HTTPException(404, "Nothing to delete")
    os.remove(victim)
    return {"deleted": filename}
