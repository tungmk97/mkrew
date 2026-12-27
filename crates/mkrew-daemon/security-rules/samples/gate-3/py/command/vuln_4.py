import subprocess
import tempfile
from pathlib import Path

from fastapi import FastAPI, File, HTTPException, UploadFile

app = FastAPI()


def probe(source: Path) -> str:
    command = "ffprobe -v quiet -print_format json -show_format '%s'" % source
    return subprocess.check_output(command, shell=True, text=True)


@app.post("/media/inspect")
async def inspect_media(clip: UploadFile = File(...)):
    if not clip.content_type.startswith("video/"):
        raise HTTPException(415, "Video files only")
    workdir = Path(tempfile.mkdtemp())
    target = workdir / Path(clip.filename).name
    target.write_bytes(await clip.read())
    return {"probe": probe(target)}
