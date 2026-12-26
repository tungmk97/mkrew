import asyncio
import os
import tempfile

from fastapi import APIRouter, File, UploadFile

router = APIRouter()


@router.post("/media/probe")
async def probe_media(clip: UploadFile = File(...)):
    with tempfile.NamedTemporaryFile(suffix=".bin", delete=False) as handle:
        handle.write(await clip.read())
    proc = await asyncio.create_subprocess_exec(
        "ffprobe", "-v", "error", "-protocol_whitelist", "file", "-show_format", "-of", "json", handle.name,
        stdout=asyncio.subprocess.PIPE,
    )
    stdout, _ = await proc.communicate()
    os.unlink(handle.name)
    return {"name": clip.filename, "probe": stdout.decode()}
