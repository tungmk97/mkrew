import subprocess
import tempfile
import uuid
from pathlib import Path

from fastapi import FastAPI, File, HTTPException, UploadFile

app = FastAPI()


@app.post("/media/inspect")
async def inspect_media(clip: UploadFile = File(...)):
    if not clip.content_type.startswith("video/"):
        raise HTTPException(415, "Video files only")
    target = Path(tempfile.gettempdir()) / f"{uuid.uuid4().hex}.bin"
    target.write_bytes(await clip.read())
    try:
        output = subprocess.check_output(
            ["ffprobe", "-v", "quiet", "-print_format", "json", "-show_format", str(target)],
            text=True,
        )
    finally:
        target.unlink()
    return {"probe": output}
