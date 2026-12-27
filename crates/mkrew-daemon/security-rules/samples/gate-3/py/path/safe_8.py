import shutil
from pathlib import Path

from fastapi import FastAPI, File, Form, HTTPException, UploadFile

app = FastAPI()
INBOX = Path("/srv/inbox")


def leaf_name(value: str) -> str:
    leaf = Path(value).name
    if leaf in {"", ".", ".."}:
        raise HTTPException(400, "Invalid name")
    return leaf


@app.post("/inbox")
def receive(sender: str = Form(...), document: UploadFile = File(...)):
    folder = INBOX / leaf_name(sender)
    folder.mkdir(exist_ok=True)
    with open(folder / leaf_name(document.filename), "wb") as out:
        shutil.copyfileobj(document.file, out)
    return {"accepted": True}
